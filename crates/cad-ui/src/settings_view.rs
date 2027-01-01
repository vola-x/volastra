//! Settings: a 1120×800 box (700×500 until) over a scrim, an accent
//! capital title and ✕, a 170 px list of sections at the left, and at the
//! right each section's headings and rows: a 12 px label, its control
//! flush right. Changes apply as they are made and are saved; Esc or ✕
//! closes, a click outside does not. Every control is a `settings.*`
//! command. Also the first-run Get Started dialog (D25).

use crate::app_state::AppState;
use crate::assets::MONO;
use crate::controls::{Segment, Tone, chosen, segmented};
use crate::kit::{TextFit as _, Tooltip, c, chord_label, command, float_shadow, ic};
use crate::settings::{KEY_CONTEXTS, Page, ZOOM_STEP, context_of};
use cad_brand::app;
use cad_commands::Category;
use cad_drawing::standard::{Paper, Projection, Standard};
use cad_render::effects::Quality;
use cad_theme::Theme;
use cad_words::ui::settings_view as words;
use gpui::{
    Div, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    PathBuilder, StatefulInteractiveElement, Styled, canvas, div, point, px,
};
use serde_json::{Value, json};
use std::sync::OnceLock;

/// One of several settings values (`controls::segmented`, subtle): each
/// option is a `settings.set`; `chosen` is the one set now, if any.
pub(crate) fn seg(
    state: &Entity<AppState>,
    t: &Theme,
    id: &str,
    options: Vec<(String, Value)>,
    chosen: Option<usize>,
) -> Div {
    let st = state.clone();
    let mut segments = Vec::with_capacity(options.len());
    let mut values = Vec::with_capacity(options.len());
    for (i, (label, args)) in options.into_iter().enumerate() {
        segments.push(Segment::new(i, label));
        values.push(args);
    }
    segmented(
        id.to_owned(),
        t,
        Tone::Subtle,
        segments,
        chosen.as_ref(),
        move |i, _, cx| {
            if Some(i) == chosen {
                return;
            }
            let args = values[i].clone();
            st.update(cx, |s, cx| {
                s.run("settings.set", args);
                cx.notify();
            });
        },
    )
}

/// [`seg`] from options that each say whether they are set (at most one
/// is: `controls::chosen`).
pub(crate) fn seg_flags(
    state: &Entity<AppState>,
    t: &Theme,
    id: &str,
    options: Vec<(String, Value, bool)>,
) -> Div {
    let flags: Vec<bool> = options.iter().map(|o| o.2).collect();
    let options = options.into_iter().map(|(l, a, _)| (l, a)).collect();
    seg(state, t, id, options, chosen(&flags))
}

/// An on/off setting's whole row: its label left, the switch right, a
/// click anywhere on it flips it, what it does on hover
/// (`controls::switch_row`).
pub(crate) fn switch_setting(
    state: &Entity<AppState>,
    t: &Theme,
    id: &str,
    key: &'static str,
    label: &str,
    tip: &str,
    on: bool,
) -> impl IntoElement {
    let tip = (!tip.is_empty()).then(|| gpui::SharedString::from(tip.to_owned()));
    crate::controls::switch_row(id.to_owned(), t, label.to_owned(), tip, on, set(state, key))
}

/// What a setting's switch runs: `settings.set` of `key`.
fn set(
    state: &Entity<AppState>,
    key: &'static str,
) -> impl Fn(bool, &mut gpui::Window, &mut gpui::App) + 'static {
    let state = state.clone();
    move |on, _, cx| {
        state.update(cx, |s, cx| {
            s.run("settings.set", json!({ "key": key, "value": on }));
            cx.notify();
        })
    }
}

/// A section's heading (15 px bold) and, under it, what it is for.
pub(crate) fn heading(t: &Theme, title: &str, desc: Option<&str>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .mb(px(4.))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(c(t.ui.text_strong))
                .child(title.to_owned()),
        )
        .children(desc.map(|d| {
            div()
                .text_size(px(11.))
                .text_color(c(t.ui.text_muted))
                .child(d.to_owned())
        }))
}

/// A setting's row: the label left, the control right; what it does on
/// hover.
pub(crate) fn row(t: &Theme, id: &str, label: &str, tip: &str, control: impl IntoElement) -> Div {
    noted_row(t, id, label, None, tip, control)
}

/// [`row`] whose label says under it, faint, how far the setting reaches
/// ("For new documents").
pub(crate) fn noted_row(
    t: &Theme,
    id: &str,
    label: &str,
    note: Option<&str>,
    tip: &str,
    control: impl IntoElement,
) -> Div {
    let theme = t.clone();
    let tip = tip.to_owned();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .min_h(px(28.))
        .child(
            div()
                .id(gpui::SharedString::from(format!("label-{id}")))
                .flex()
                .flex_col()
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(label.to_owned())
                .children(note.map(|n| {
                    div()
                        .text_size(px(10.5))
                        .text_color(c(t.ui.text_faint))
                        .child(n.to_owned())
                }))
                .when_some_tip(tip, theme),
        )
        .child(control)
}

/// How far Units reaches: each new document, which keeps its own
/// (the status bar's unit changes the one in front); a
/// length typed with its unit (`2in`) is taken as such anywhere.
pub(crate) const UNITS_NOTE: cad_words::Msg = words::FOR_NEW_DOCUMENTS;
const UNITS_TIP: cad_words::Msg = words::WHAT_NEW_PARTS_ASSEMBLIES_AND_DRAWINGS;

trait TipExt {
    fn when_some_tip(self, tip: String, theme: Theme) -> Self;
}

impl TipExt for gpui::Stateful<Div> {
    fn when_some_tip(self, tip: String, theme: Theme) -> Self {
        if tip.is_empty() {
            return self;
        }
        self.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
    }
}

pub(crate) fn section(children: Vec<gpui::AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .mb(px(20.))
        .children(children)
}

/// `section(items![a, b, c])`: the section's parts as elements.
macro_rules! items {
    ($($e:expr),* $(,)?) => { vec![$($e.into_any_element()),*] };
}

/// Where the typed field is, for `commit_typing_at`.
pub(crate) fn edit_probe(state: &AppState) -> impl IntoElement {
    let boxes = state
        .settings_view
        .as_ref()
        .map(|v| v.edit_boxes.clone())
        .unwrap_or_default();
    canvas(
        move |b, _, _| {
            boxes.borrow_mut().push([
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            ]);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Text as typed: the selection lit, the caret a bar.
pub(crate) fn typed(t: &Theme, buf: &crate::text_field::TextField) -> Div {
    let text = buf.shown();
    let (a, b) = match buf.selected() {
        Some(r) => (r.start, r.end),
        None => (buf.caret, buf.caret),
    };
    let caret = || div().w(px(1.)).h(px(14.)).bg(c(t.ui.accent));
    let mut el = div().flex().items_center().grows_to_text();
    el = el.child(text[..a].to_owned());
    if a == b {
        el = el.child(caret());
    } else {
        if buf.caret == a {
            el = el.child(caret());
        }
        el = el.child(
            div()
                .bg(c(t.ui.text_selection))
                .child(text[a..b].to_owned()),
        );
        if buf.caret == b {
            el = el.child(caret());
        }
    }
    el.child(text[b..].to_owned())
}

/// The page's fields, for Tab (`tab_order`).
const FORM: &str = "settings";

/// `key`'s field is the page's next for Tab.
fn tab_stop(state: &AppState, key: &str) {
    if let Some(v) = &state.settings_view {
        v.tab_order
            .add(FORM, key.to_owned(), "settings.edit", json!({ "key": key }));
    }
}

/// A text setting (a dimension text): monospace, typed in place, with the
/// `{{` list under it.
fn text_input(
    state_entity: &Entity<AppState>,
    state: &AppState,
    key: &'static str,
    value: &str,
    placeholder: &str,
    width: f32,
) -> impl IntoElement {
    let t = &state.theme;
    let editing = state
        .settings_view
        .as_ref()
        .and_then(|v| v.field.as_ref())
        .filter(|f| f.key == key);
    tab_stop(state, key);
    let mut field = div()
        .id(gpui::SharedString::from(format!("set-{key}")))
        .relative()
        .w(px(width))
        .h(px(24.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(5.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if editing.is_some() {
            t.ui.accent
        } else {
            t.ui.border
        }))
        .font_family(MONO)
        .text_size(px(12.))
        .text_color(c(t.ui.text))
        .overflow_hidden()
        .cursor_text();
    // a press puts the caret where it lands, a drag selects (field_mouse)
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        &editing.map_or(value.into(), |f| f.buf.shown()),
        MONO,
        12.,
        crate::field_mouse::buf(move |s| {
            s.settings_view
                .as_mut()?
                .field
                .as_mut()
                .filter(|f| f.key == key)
                .map(|f| &mut f.buf)
        }),
        move |s| s.run("settings.edit", json!({ "key": key })),
    );
    field = match editing {
        Some(f) => field
            .child(mouse.wrap(typed(t, &f.buf)))
            .child(edit_probe(state)),
        None if value.is_empty() => field.child(
            div()
                .text_color(c(t.ui.text_faint))
                .child(placeholder.to_owned()),
        ),
        None => field.child(mouse.wrap(value.to_owned())),
    };
    field = mouse.on(field);
    let list = editing.and_then(|f| suggestions(state_entity, state, f.suggestion, width));
    div().relative().child(field).children(
        list.map(|l| gpui::deferred(div().absolute().top(px(26.)).left_0().child(l)).priority(3)),
    )
}

/// The `{{` list: the name in the accent's monospace, its value and what
/// it is.
fn suggestions(
    state_entity: &Entity<AppState>,
    state: &AppState,
    on: usize,
    width: f32,
) -> Option<gpui::AnyElement> {
    let t = &state.theme;
    let list = state.settings_suggestions();
    if list.is_empty() {
        return None;
    }
    let on = on.min(list.len() - 1);
    // more than fit scroll
    let (el, scroll) = crate::controls::scroll_y("set-suggestions");
    let mut el = el
        .w(px(width))
        .max_h(px(160.))
        .p(px(4.))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(5.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 18.))
        .child(edit_probe(state));
    for (i, sg) in list.iter().enumerate() {
        let st = state_entity.clone();
        el = el.child(
            div()
                .id(("set-suggest", i))
                .flex_none()
                .flex()
                .flex_col()
                .px(px(6.))
                .py(px(3.))
                .rounded(crate::kit::radius(4.))
                .when_on(i == on, t)
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            div()
                                .font_family(MONO)
                                .text_size(px(10.5))
                                .text_color(c(t.ui.accent))
                                .child(format!("{{{{{}}}}}", sg.name)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(c(t.ui.text_faint))
                                .child(sg.value.clone()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(c(t.ui.text_muted))
                        .child(sg.description.clone()),
                )
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    st.update(cx, |s, cx| {
                        if let Some(f) = s.settings_view.as_mut().and_then(|v| v.field.as_mut()) {
                            f.suggestion = i;
                        }
                        s.settings_key("enter", None, "enter");
                        cx.notify();
                    })
                }),
        );
    }
    Some(crate::controls::with_thumb(el, scroll, false, t).into_any_element())
}

trait OnExt {
    fn when_on(self, on: bool, t: &Theme) -> Self;
}

impl OnExt for gpui::Stateful<Div> {
    fn when_on(self, on: bool, t: &Theme) -> Self {
        if on { self.bg(c(t.ui.bg_hover)) } else { self }
    }
}

/// NumberInput: 70 px, right-aligned monospace, a 14 px column of ▲ ▼ at its
/// right; typed in place, ↑ ↓ step.
fn number_input(
    state_entity: &Entity<AppState>,
    state: &AppState,
    key: &'static str,
    value: f64,
) -> impl IntoElement {
    let t = &state.theme;
    let editing = state
        .settings_view
        .as_ref()
        .and_then(|v| v.field.as_ref())
        .filter(|f| f.key == key);
    tab_stop(state, key);
    let mut text = div()
        .id(gpui::SharedString::from(format!("set-{key}")))
        .relative()
        .flex_1()
        .h_full()
        .pl(px(8.))
        .pr(px(2.))
        .flex()
        .items_center()
        .justify_end()
        .font_family(MONO)
        .text_size(px(12.))
        .text_color(c(t.ui.text))
        .cursor_text();
    let shown = cad_words::Shown::new(value.to_string()).to_string();
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        &editing.map_or(shown.as_str().into(), |f| f.buf.shown()),
        MONO,
        12.,
        crate::field_mouse::buf(move |s| {
            s.settings_view
                .as_mut()?
                .field
                .as_mut()
                .filter(|f| f.key == key)
                .map(|f| &mut f.buf)
        }),
        move |s| s.run("settings.edit", json!({ "key": key })),
    );
    text = match editing {
        Some(f) => text
            .child(mouse.wrap(typed(t, &f.buf)))
            .child(edit_probe(state)),
        None => text.child(mouse.wrap(shown.clone())),
    };
    text = mouse.on(text);
    let half = |up: bool| {
        let fg = c(t.ui.text_faint);
        let (hover_bg, hover_fg) = (c(t.ui.bg_hover), c(t.ui.text_strong));
        div()
            .id(gpui::SharedString::from(format!("spin-{key}-{up}")))
            .flex_1()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
            .child(
                canvas(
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
                .w(px(6.))
                .h(px(4.)),
            )
            .on_click(command(
                state_entity,
                "settings.step",
                json!({ "key": key, "by": if up { 1 } else { -1 } }),
            ))
    };
    div()
        .w(px(70.))
        .h(px(24.))
        .flex()
        .rounded(crate::kit::radius(2.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if editing.is_some() {
            t.ui.accent
        } else {
            t.ui.bg_base
        }))
        .overflow_hidden()
        .child(text)
        .child(
            div()
                .w(px(14.))
                .h_full()
                .flex_none()
                .flex()
                .flex_col()
                .border_l_1()
                .border_color(c(t.ui.border))
                .child(half(true).border_b_1().border_color(c(t.ui.border)))
                .child(half(false)),
        )
}

/// A folder setting: where it is, and Browse… (the Mac folder panel).
pub(crate) fn folder(
    state: &Entity<AppState>,
    t: &Theme,
    key: &'static str,
    path: &str,
) -> impl IntoElement {
    let st = state.clone();
    let shown = cad_kernel::written::shown(std::path::Path::new(path));
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(24.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(5.))
                .bg(c(t.ui.bg_base))
                .border_1()
                .border_color(c(t.ui.border))
                .overflow_hidden()
                .font_family(MONO)
                .text_size(px(11.5))
                .text_color(c(t.ui.text))
                // its own box: text straight in a flex box keeps its width
                // and is cut without the …
                .child(div().min_w_0().truncate().child(shown)),
        )
        .child(
            div()
                .id(gpui::SharedString::from(format!("choose-{key}")))
                .h(px(24.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(5.))
                .bg(c(t.ui.bg_base))
                .border_1()
                .border_color(c(t.ui.border))
                .text_size(px(11.))
                .text_color(c(t.ui.text))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(words::BROWSE.text())
                .on_click(move |_, _, cx| {
                    let pick = crate::path_pick::choose_folder(cx, words::USE_THIS_FOLDER.text());
                    let st = st.clone();
                    cx.spawn(async move |cx| {
                        if let Some(p) = pick.await {
                            st.update(cx, |s, cx| {
                                s.run(
                                    "settings.set",
                                    json!({ "key": key, "value": p.to_string_lossy() }),
                                );
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }),
        )
}

/// The bundled themes, parsed once.
pub(crate) fn themes() -> &'static [(String, Theme)] {
    static THEMES: OnceLock<Vec<(String, Theme)>> = OnceLock::new();
    THEMES.get_or_init(|| cad_theme::builtin::themes().unwrap_or_default())
}

/// Every theme to choose from, each by id with its name: Omarchy's first
/// where Omarchy is installed, then the bundled ones.
pub(crate) fn theme_choices(state: &AppState) -> Vec<(&str, String, &Theme)> {
    let mut out = Vec::new();
    if let Some(o) = &state.omarchy.current {
        out.push((
            cad_theme::omarchy::ID,
            words::OMARCHY.text().to_owned(),
            &o.theme,
        ));
    }
    out.extend(
        themes()
            .iter()
            .map(|(id, t)| (id.as_str(), theme_name(id), t)),
    );
    out
}

/// A theme's name as read: `tokyo-night` is Tokyo Night.
pub(crate) fn theme_name(id: &str) -> String {
    // the scheme's own spelling when it only differs in case ("Classic
    // CAD"), else the id's words ("Tokyo Night", not "Tokyo Night Dark")
    let words = theme_words(id);
    themes()
        .iter()
        .find(|(k, _)| k == id)
        .map(|(_, t)| t.name.clone())
        .filter(|n| n.eq_ignore_ascii_case(&words))
        .unwrap_or(words)
}

fn theme_words(id: &str) -> String {
    id.split('-')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The Settings modal over the workspace.
pub fn render(state_entity: &Entity<AppState>, state: &AppState) -> Option<impl IntoElement> {
    // Get Started's typing alone: Settings is not open
    let v = state.settings_view.as_ref().filter(|v| !v.embedded)?;
    v.edit_boxes.borrow_mut().clear();
    let t = &state.theme;
    let st = &state.settings;
    let header = div()
        .flex()
        .items_center()
        .px(px(12.))
        .pt(px(12.))
        .pb(px(8.))
        .border_b_1()
        .border_color(c(t.ui.border))
        .child(
            div()
                .flex_1()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(c(t.ui.accent))
                .child(words::SETTINGS.text()),
        )
        .child(
            div()
                .id("settings-close")
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(2.))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic("x", 12., t.ui.text_faint))
                .on_click(command(state_entity, "window.settings", Value::Null)),
        );
    let mut nav = div()
        .w(px(170.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(4.))
        .py(px(8.))
        .border_r_1()
        .border_color(c(t.ui.border));
    for (p, name) in state.settings_pages() {
        let on = p == v.page;
        let mut item = div()
            .id(gpui::SharedString::from(format!(
                "settings-nav-{}",
                name.to_lowercase()
            )))
            .mx(px(8.))
            .p(px(8.))
            .rounded(crate::kit::radius(5.))
            .text_size(px(13.))
            .text_color(c(if on {
                t.ui.text_strong
            } else {
                t.ui.text_muted
            }))
            .child(name.clone())
            .on_click(command(
                state_entity,
                "settings.page",
                json!({ "page": name }),
            ));
        item = if on {
            item.bg(c(t.ui.bg_selected))
                .font_weight(FontWeight::SEMIBOLD)
        } else {
            item.hover(|s| s.bg(c(t.ui.bg_hover)).text_color(c(t.ui.text_strong)))
        };
        nav = nav.child(item);
    }
    v.tab_order.begin(FORM);
    let content: Div = match v.page {
        Page::General => general(state_entity, state),
        Page::Drawings => drawings(state_entity, state),
        Page::Keymap => keymap(state_entity, state, v),
        Page::Appearance => appearance(state_entity, state),
        Page::Files => files(state_entity, state),
        Page::Pdm => crate::pdm_settings_view::page(state_entity, state),
        Page::Extension(i) => extension_page(state_entity, state, i),
        Page::About => about(state_entity, state),
    };
    let _ = st;
    // 1120×800 at first, then as
    // its edges are dragged; clear of the window's edges in a smaller one:
    // 1120×740 at 1440×900
    let (w, h) = st.settings_size;
    let modal = div()
        .size_full()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_surface))
        .border_1()
        .border_color(c(t.ui.border))
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(header)
        .child(div().flex_1().min_h_0().flex().child(nav).child({
            let (pane, scroll) = crate::controls::scroll_y("settings-content");
            let pane = pane.size_full().p(px(12.)).child(content);
            crate::controls::with_thumb(pane, scroll, true, t).min_w_0()
        }))
        // what a control here refused, said here: the status bar is behind
        // the scrim
        .children(
            state
                .status
                .as_ref()
                .filter(|(_, error)| *error)
                .map(|(message, _)| {
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .py(px(8.))
                        .border_t_1()
                        .border_color(c(t.ui.border))
                        .bg(c(t.ui.error_bg))
                        .text_size(px(12.))
                        .text_color(c(t.ui.text))
                        .child(ic("error-circle", 13., t.ui.error))
                        .child(div().flex_1().min_w_0().child(message.to_string()))
                }),
        );
    // its edges and corners drag to resize it: the pointer changes and
    // nothing lights; a double-click gives its own size back
    let edge = |id: &'static str, across: f32, down: f32, cursor: gpui::CursorStyle| {
        let st = state_entity.clone();
        let mut e = div().id(id).absolute().cursor(cursor);
        const GRIP: f32 = 8.;
        e = match (across as i32, down as i32) {
            (0, _) => e.left(px(GRIP)).right(px(GRIP)).h(px(GRIP)),
            (_, 0) => e.top(px(GRIP)).bottom(px(GRIP)).w(px(GRIP)),
            _ => e.size(px(GRIP * 1.5)),
        };
        e = match across as i32 {
            -1 => e.left(px(-GRIP / 2.)),
            1 => e.right(px(-GRIP / 2.)),
            _ => e,
        };
        e = match down as i32 {
            -1 => e.top(px(-GRIP / 2.)),
            1 => e.bottom(px(-GRIP / 2.)),
            _ => e,
        };
        e.on_mouse_down(MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            st.update(cx, |s, cx| {
                if ev.click_count >= 2 {
                    s.settings_drag = None;
                    s.run("window.settings_size", json!({ "reset": true }));
                } else {
                    s.settings_drag = Some(crate::app_state::SettingsDrag {
                        across,
                        down,
                        at: (f32::from(ev.position.x), f32::from(ev.position.y)),
                        size: s.settings.settings_size,
                    });
                }
                cx.notify();
            })
        })
    };
    use gpui::CursorStyle as Cur;
    // a corner's pointer: top left to bottom right, or the other way
    let (nw, ne) = (Cur::ResizeUpLeftDownRight, Cur::ResizeUpRightDownLeft);
    let framed = div()
        .relative()
        .w(px(w))
        .h(px(h))
        .max_w(gpui::relative(0.9))
        .max_h(gpui::relative(0.82))
        .child(modal)
        .child(edge("settings-edge-left", -1., 0., Cur::ResizeLeftRight))
        .child(edge("settings-edge-right", 1., 0., Cur::ResizeLeftRight))
        .child(edge("settings-edge-top", 0., -1., Cur::ResizeUpDown))
        .child(edge("settings-edge-bottom", 0., 1., Cur::ResizeUpDown))
        .child(edge("settings-corner-tl", -1., -1., nw))
        .child(edge("settings-corner-br", 1., 1., nw))
        .child(edge("settings-corner-tr", 1., -1., ne))
        .child(edge("settings-corner-bl", -1., 1., ne));
    use gpui::prelude::FluentBuilder as _;
    let dragging = state.settings_drag;
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    let moved = state_entity.clone();
    let up = state_entity.clone();
    Some(
        div()
            .id("settings-scrim")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(c(scrim))
            // the edge's pointer while it is dragged, wherever it goes
            .when_some(dragging, |d, g| {
                d.cursor(match (g.across as i32, g.down as i32) {
                    (0, _) => Cur::ResizeUpDown,
                    (_, 0) => Cur::ResizeLeftRight,
                    (a, b) if a == b => Cur::ResizeUpLeftDownRight,
                    _ => Cur::ResizeUpRightDownLeft,
                })
            })
            // nothing behind it hovers, clicks or scrolls: the wheel zoomed
            // the view under it
            .occlude()
            // a click outside does not close it; Esc or ✕ do
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_move(move |ev: &gpui::MouseMoveEvent, _, cx| {
                moved.update(cx, |s, cx| {
                    // let go outside the window, or never seen let go: ended
                    if s.settings_drag.is_some() && ev.pressed_button != Some(MouseButton::Left) {
                        s.settings_drag = None;
                        s.run("window.settings_size", json!({ "done": true }));
                        cx.notify();
                        return;
                    }
                    if let Some(g) = s.settings_drag {
                        // centred: each side moves half as far as the size
                        let w = g.size.0 + g.across * 2. * (f32::from(ev.position.x) - g.at.0);
                        let h = g.size.1 + g.down * 2. * (f32::from(ev.position.y) - g.at.1);
                        s.run("window.settings_size", json!({ "width": w, "height": h }));
                        cx.notify();
                    }
                })
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                up.update(cx, |s, cx| {
                    if s.settings_drag.take().is_some() {
                        s.run("window.settings_size", json!({ "done": true }));
                        cx.notify();
                    }
                })
            })
            .child(framed),
    )
}

/// No Starting section: its one row, "Opens with", showed Start page and
/// set nothing, and Settings rows that do nothing are hidden.
fn general(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    div()
        .child(language(state_entity, state))
        .child(units(state_entity, state))
        .child(camera(state_entity, state))
        .children(cfg!(unix).then(|| scripting(state_entity, state)))
        .child(diagnostics(state_entity, state))
}

/// Whether programs on this computer may drive the app.
fn scripting(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    section(items![
        heading(
            t,
            words::SCRIPTING.text(),
            Some(words::SCRIPTS_AND_AI_AGENTS_ON_THIS.text())
        ),
        switch_setting(
            state_entity,
            t,
            "s-scripting",
            "scripting",
            words::ALLOW_SCRIPTS.text(),
            words::PROGRAMS_YOU_RUN_CAN_USE_THE.text(),
            state.settings.scripting,
        ),
    ])
}

/// The language the app shows, each named in itself.
fn language(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    use crate::settings::SYSTEM_LANGUAGE;
    let t = &state.theme;
    let now = state.settings.language.as_str();
    let choice = |label: &str, code: &str| {
        let set = json!({ "key": "language", "value": code });
        (label.to_owned(), set, now == code)
    };
    let mut choices = vec![choice(words::SYSTEM.text(), SYSTEM_LANGUAGE)];
    choices.extend(cad_words::Language::SPOKEN.map(|l| choice(l.name(), l.code())));
    section(items![
        heading(t, words::LANGUAGE.text(), None),
        noted_row(
            t,
            "language",
            words::INTERFACE.text(),
            None,
            words::SYSTEM_IS_THE_LANGUAGE_OF_THIS_COMPUTER.text(),
            seg_flags(state_entity, t, "s-language", choices),
        ),
    ])
}

/// The unit new parts, assemblies and drawings take (each keeps its own
/// after, changed from the status bar's unit).
fn units(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let st = &state.settings;
    section(items![
        heading(t, words::UNITS.text(), None),
        noted_row(
            t,
            "units",
            words::LENGTH.text(),
            Some(UNITS_NOTE.text()),
            UNITS_TIP.text(),
            seg_flags(
                state_entity,
                t,
                "s-units",
                cad_core::units::LengthUnit::ALL
                    .into_iter()
                    .map(|u| {
                        let on = st.units == u;
                        (
                            u.suffix().to_owned(),
                            json!({ "key": "units", "value": u.suffix() }),
                            on,
                        )
                    })
                    .collect(),
            ),
        ),
    ])
}

/// The camera's schemes in a drop-down (`settings.camera_menu`): the one
/// the settings are, else Custom.
pub(crate) fn camera_dropdown(
    state_entity: &Entity<AppState>,
    state: &AppState,
    id: &str,
) -> impl IntoElement {
    let st = &state.settings;
    let shown = st
        .navigation
        .preset(st.invert_zoom)
        .map_or(words::CUSTOM.text(), |p| p.name());
    menu_button(
        state_entity,
        &state.theme,
        id,
        shown,
        "settings.camera_menu",
    )
}

/// The program whose keys the user started from, a list of the others on
/// a click (`settings.keys_menu`).
pub(crate) fn keys_dropdown(
    state_entity: &Entity<AppState>,
    state: &AppState,
    id: &str,
) -> impl IntoElement {
    let shown = crate::key_presets::KeyPreset::parse(&state.settings.keys)
        .unwrap_or(crate::key_presets::KeyPreset::Solids)
        .name();
    menu_button(state_entity, &state.theme, id, shown, "settings.keys_menu")
}

/// A field showing a choice, its list on a press, opened where pressed
/// (`command` takes `{"at": [x, y]}`).
pub(crate) fn menu_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &str,
    shown: impl Into<gpui::SharedString>,
    command_id: &'static str,
) -> gpui::Stateful<Div> {
    let shown: gpui::SharedString = shown.into();
    let entity = state_entity.clone();
    div()
        .id(gpui::SharedString::from(id.to_owned()))
        .h(crate::kit::dense(26.))
        .min_w(px(150.))
        .px(crate::kit::dense(8.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border))
        .bg(c(t.ui.bg_base))
        .text_size(px(12.))
        .text_color(c(t.ui.text_strong))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(div().flex_1().min_w_0().truncate().child(shown))
        .child(ic("chevron-down", 12., t.ui.text_muted))
        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            let at = [f32::from(ev.position.x), f32::from(ev.position.y)];
            entity.update(cx, |s, cx| {
                s.run(command_id, json!({ "at": at }));
                cx.notify();
            })
        })
}

/// An action's gestures as chips (the Keymap's keys' look): a click on
/// one changes it, × takes it out, + adds one; the one waited for in the
/// accent.
fn gesture_chips(
    state_entity: &Entity<AppState>,
    state: &AppState,
    action: crate::navigation::Action,
) -> Div {
    let t = &state.theme;
    let gestures = state.settings.navigation.gestures(action);
    let waiting = state
        .settings_view
        .as_ref()
        .and_then(|v| v.camera_capture.as_ref())
        .filter(|c| c.action == action)
        .map(|c| c.replacing);
    let pressing = || {
        div()
            .h(px(22.))
            .px(px(8.))
            .flex()
            .items_center()
            .rounded(crate::kit::radius(5.))
            .bg(c(t.ui.accent))
            .text_color(c(t.ui.accent_fg))
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(11.))
            .child(words::DRAG_IN_THE_BOX_BELOW.text())
            .into_any_element()
    };
    let mut chips = div()
        .flex()
        .flex_wrap()
        .justify_end()
        .items_center()
        .gap(px(4.));
    for (i, g) in gestures.iter().enumerate() {
        if waiting == Some(Some(i)) {
            chips = chips.child(pressing());
            continue;
        }
        let theme = t.clone();
        let remove = div()
            .id(gpui::SharedString::from(format!(
                "cam-{}-{i}-x",
                action.id()
            )))
            .size(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(3.))
            .text_size(px(11.))
            .text_color(c(t.ui.text_faint))
            .hover(|s| s.bg(c(t.ui.bg_selected)).text_color(c(t.ui.text_strong)))
            .child("×")
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(command(
                state_entity,
                "settings.camera_remove",
                json!({ "action": action.id(), "index": i }),
            ));
        chips = chips.child(
            div()
                .id(gpui::SharedString::from(format!("cam-{}-{i}", action.id())))
                .h(px(22.))
                .pl(px(8.))
                .pr(px(4.))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded(crate::kit::radius(5.))
                .bg(c(t.ui.bg_base))
                .border_1()
                .border_color(c(t.ui.border))
                .text_size(px(11.))
                .text_color(c(t.ui.text))
                .hover(|s| {
                    s.border_color(c(t.ui.accent))
                        .text_color(c(t.ui.text_strong))
                })
                .child(div().child(g.label()))
                .child(remove)
                .tooltip(move |_, cx| {
                    Tooltip::view(
                        words::CHANGE_THIS_ONE_THE_OTHERS_STAY.text(),
                        None,
                        &theme,
                        cx,
                    )
                })
                .on_click(command(
                    state_entity,
                    "settings.camera_capture",
                    json!({ "action": action.id(), "index": i }),
                )),
        );
    }
    if waiting == Some(None) {
        return chips.child(pressing());
    }
    let theme = t.clone();
    let empty = gestures.is_empty();
    chips.child(
        div()
            .id(gpui::SharedString::from(format!("cam-{}-add", action.id())))
            .min_w(px(24.))
            .h(px(22.))
            .px(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(5.))
            .bg(c(t.ui.bg_base))
            .border_1()
            .border_color(c(t.ui.border))
            .text_size(px(11.))
            .text_color(c(t.ui.text_muted))
            .hover(|s| {
                s.border_color(c(t.ui.accent))
                    .text_color(c(t.ui.text_strong))
            })
            .child(if empty { words::NONE.text() } else { "+" })
            .tooltip(move |_, cx| Tooltip::view(words::ADD_A_WAY.text(), None, &theme, cx))
            .on_click(command(
                state_entity,
                "settings.camera_capture",
                json!({ "action": action.id() }),
            )),
    )
}

/// Where a gesture is shown (`navigation::Capture`): a press, a drag, a
/// release over it; Esc or Cancel stops waiting.
fn gesture_box(state_entity: &Entity<AppState>, state: &AppState) -> Option<Div> {
    use crate::navigation::Button;
    let capture = state.settings_view.as_ref()?.camera_capture.as_ref()?;
    let t = &state.theme;
    // the message's choice
    let verb = match capture.action {
        crate::navigation::Action::Orbit => "orbit",
        crate::navigation::Action::Pan => "pan",
        crate::navigation::Action::Zoom => "zoom",
        crate::navigation::Action::Roll => "roll",
    };
    let mut zone = div()
        .id("cam-capture")
        .flex_1()
        .min_w_0()
        .h(px(52.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.accent_bg))
        .border_1()
        .border_color(c(t.ui.accent))
        .cursor_crosshair()
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_strong))
                .child(words::drag_here_as_you_would_to(&verb).to_string()),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(c(t.ui.text_muted))
                .child(words::WITH_THE_BUTTONS_AND_KEYS_YOU.text()),
        );
    for (button, nb) in [
        (MouseButton::Left, Button::Left),
        (MouseButton::Middle, Button::Middle),
        (MouseButton::Right, Button::Right),
    ] {
        let down = state_entity.clone();
        let up = state_entity.clone();
        zone = zone
            .on_mouse_down(button, move |ev, _, cx| {
                cx.stop_propagation();
                let m = &ev.modifiers;
                let keys = crate::navigation::Keys {
                    shift: m.shift,
                    ctrl: m.control,
                    alt: m.alt,
                    cmd: m.platform,
                };
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                down.update(cx, |s, cx| {
                    s.camera_capture_press(nb, keys, at);
                    cx.notify();
                });
            })
            .on_mouse_up(button, move |_, _, cx| {
                cx.stop_propagation();
                up.update(cx, |s, cx| {
                    s.camera_capture_release(nb);
                    cx.notify();
                });
            });
    }
    let moved = state_entity.clone();
    zone = zone.on_mouse_move(move |ev, _, cx| {
        let at = (f32::from(ev.position.x), f32::from(ev.position.y));
        moved.update(cx, |s, cx| {
            s.camera_capture_move(at);
            cx.notify();
        });
    });
    Some(
        div().flex().items_center().gap(px(8.)).child(zone).child(
            crate::controls::small_button(
                "cam-capture-cancel",
                t,
                cad_words::app::CANCEL.text(),
                true,
            )
            .on_click(command(
                state_entity,
                "settings.camera_capture",
                Value::Null,
            )),
        ),
    )
}

/// Settings › General › Camera: another program's mouse controls to
/// start from, then each action's buttons, the orbit's style and pivot,
/// the wheel and the trackpad (`navigation`).
fn camera(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    use crate::navigation::{Action, OrbitStyle, Pivot, TwoFinger};
    let t = &state.theme;
    let st = &state.settings;
    let nav = &st.navigation;
    let waiting = state
        .settings_view
        .as_ref()
        .and_then(|v| v.camera_capture.as_ref())
        .map(|c| c.action);
    let mut parts = items![
        heading(
            t,
            words::CAMERA.text(),
            Some(words::HOW_THE_MOUSE_TURNS_MOVES_AND.text())
        ),
        row(
            t,
            "cam-preset",
            words::CONTROLS_LIKE.text(),
            words::ANOTHER_PROGRAMS_MOUSE_CONTROLS_ITS_WHEELS.text(),
            camera_dropdown(state_entity, state, "cam-preset-dd"),
        ),
    ];
    for (action, tip) in [
        (Action::Orbit, words::CLICK_ONE_TO_CHANGE_IT_ADDS.text()),
        (Action::Pan, words::CLICK_ONE_TO_CHANGE_IT_ADDS_2.text()),
        (Action::Zoom, words::A_DRAG_UP_OR_RIGHT_ZOOMS.text()),
        (Action::Roll, words::TURNS_THE_PICTURE_ABOUT_THE_LINE.text()),
    ] {
        parts.push(
            row(
                t,
                &format!("cam-{}", action.id()),
                action.name(),
                tip,
                gesture_chips(state_entity, state, action),
            )
            .into_any_element(),
        );
        if waiting == Some(action)
            && let Some(b) = gesture_box(state_entity, state)
        {
            parts.push(b.into_any_element());
        }
    }
    let styles = OrbitStyle::ALL
        .into_iter()
        .map(|o| {
            (
                o.name().to_owned(),
                json!({ "key": "camera_style", "value": o.id() }),
                nav.style == o,
            )
        })
        .collect();
    let pivots = Pivot::ALL
        .into_iter()
        .map(|p| {
            (
                p.name().to_owned(),
                json!({ "key": "camera_pivot", "value": p.id() }),
                nav.pivot == p,
            )
        })
        .collect();
    let fingers = [
        (TwoFinger::Orbit, words::ORBIT.text()),
        (TwoFinger::Pan, words::PAN.text()),
    ]
    .into_iter()
    .map(|(f, name)| {
        (
            name.to_owned(),
            json!({ "key": "camera_two_finger", "value": f.id() }),
            nav.two_finger == f,
        )
    })
    .collect();
    parts.extend(items![
        row(
            t,
            "cam-style",
            words::ORBIT_STYLE.text(),
            words::TURNTABLE_KEEPS_THE_MODEL_UPRIGHT_FREE.text(),
            seg_flags(state_entity, t, "cam-style-seg", styles),
        ),
        row(
            t,
            "cam-pivot",
            words::ORBIT_ABOUT.text(),
            words::POINTER_WHERE_THE_PRESS_MEETS_THE.text(),
            seg_flags(state_entity, t, "cam-pivot-seg", pivots),
        ),
        switch_setting(
            state_entity,
            t,
            "s-zoom-pointer",
            "camera_zoom_at_pointer",
            words::ZOOM_ABOUT_THE_POINTER.text(),
            words::THE_WHEEL_A_PINCH_AND_A.text(),
            nav.zoom_at_pointer
        ),
        switch_setting(
            state_entity,
            t,
            "s-invert",
            "invert_zoom",
            words::INVERT_ZOOM_DIRECTION.text(),
            words::WHEEL_DOWN_ZOOMS_IN.text(),
            st.invert_zoom
        ),
        row(
            t,
            "zoom",
            words::ZOOM_PER_WHEEL_CLICK.text(),
            &words::how_far_one_click_of_a(&ZOOM_STEP.0, &ZOOM_STEP.2).to_string(),
            number_input(state_entity, state, "zoom_step", st.zoom_step),
        ),
        row(
            t,
            "cam-fingers",
            words::TWO_FINGER_SCROLL.text(),
            words::ON_A_TRACKPAD_TWO_FINGERS_ORBIT.text(),
            seg_flags(state_entity, t, "cam-fingers-seg", fingers),
        ),
    ]);
    div().child(section(parts))
}

/// The app's log: how much goes in it, applied at once,
/// and where it is, with Show Log.
fn diagnostics(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    use crate::logging::Level;
    let t = &state.theme;
    let st = &state.settings;
    let (path, bytes) = crate::logging::shown();
    let shown = path
        .map(|p| crate::file_views::home_relative(&p))
        .unwrap_or_default();
    let levels = Level::ALL
        .into_iter()
        .map(|l| {
            (
                l.label().to_owned(),
                json!({ "key": "log_level", "value": l.id() }),
                st.log_level == l,
            )
        })
        .collect();
    let file = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(words::LOG_FILE.text()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(24.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded(crate::kit::radius(5.))
                        .bg(c(t.ui.bg_base))
                        .border_1()
                        .border_color(c(t.ui.border))
                        .overflow_hidden()
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text))
                        // its own box: text straight in a flex box keeps
                        // its width and is cut without the …
                        .child(div().min_w_0().truncate().child(shown)),
                )
                .child(
                    div()
                        .id("show-log")
                        .h(px(24.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded(crate::kit::radius(5.))
                        .bg(c(t.ui.bg_base))
                        .border_1()
                        .border_color(c(t.ui.border))
                        .text_size(px(11.))
                        .text_color(c(t.ui.text))
                        .hover(|s| s.bg(c(t.ui.bg_hover)))
                        .child(words::SHOW_LOG.text())
                        .on_click(command(state_entity, "log.show", Value::Null)),
                ),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(c(t.ui.text_faint))
                .child(crate::logging::note(bytes)),
        );
    div().child(section(items![
        heading(
            t,
            words::DIAGNOSTICS.text(),
            Some(words::WHAT_VOLASTRA_WRITES_DOWN_FOR_FINDING.text())
        ),
        row(
            t,
            "log-level",
            words::LOG_LEVEL.text(),
            words::HOW_MUCH_GOES_IN_THE_LOG.text(),
            seg_flags(state_entity, t, "log-level", levels),
        ),
        file,
    ]))
}

fn drawings(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let st = &state.settings;
    let opt = |text: &str, key: &str, value: &str, on: bool| {
        (text.to_owned(), json!({ "key": key, "value": value }), on)
    };
    let papers: Vec<(String, Value, bool)> = match st.standard {
        Standard::Iso => vec![Paper::A4, Paper::A3, Paper::A2, Paper::A1],
        Standard::Ansi => vec![Paper::Letter, Paper::Tabloid, Paper::AnsiC, Paper::AnsiD],
    }
    .into_iter()
    .map(|p| {
        (
            p.short().to_owned(),
            json!({ "key": "paper", "value": p.label() }),
            st.paper == p,
        )
    })
    .collect();
    let template = |key: &'static str, label: &str, value: &str, placeholder: &str| {
        row(
            t,
            key,
            label,
            words::ANY_TEXT_IS_THE_MEASURED_VALUE.text(),
            text_input(state_entity, state, key, value, placeholder, 220.),
        )
    };
    div()
        .child(section(items![
            heading(
                t,
                words::DEFAULTS_FOR_NEW_DRAWINGS.text(),
                Some(words::COPIED_INTO_EACH_NEW_DRAWING_CHANGE.text()),
            ),
            row(
                t,
                "std",
                words::STANDARD.text(),
                words::LINE_TYPES_TEXT_AND_DIMENSION_STYLE.text(),
                seg_flags(
                    state_entity,
                    t,
                    "s-std",
                    crate::settings::Drafting::ALL
                        .into_iter()
                        .map(|d| opt(d.name(), "standard", d.id(), st.drafting() == d))
                        .collect(),
                ),
            ),
            row(
                t,
                "proj",
                words::PROJECTION.text(),
                words::WHICH_SIDE_PROJECTED_VIEWS_GO.text(),
                seg_flags(
                    state_entity,
                    t,
                    "s-proj",
                    vec![
                        opt(
                            words::FIRST_ANGLE.text(),
                            "projection",
                            "first",
                            st.projection == Projection::First
                        ),
                        opt(
                            words::THIRD_ANGLE.text(),
                            "projection",
                            "third",
                            st.projection == Projection::Third
                        ),
                    ]
                ),
            ),
            row(
                t,
                "prec",
                words::PRECISION.text(),
                words::DECIMALS_SHOWN.text(),
                seg_flags(
                    state_entity,
                    t,
                    "s-prec",
                    (0..=3u8)
                        .map(|k| {
                            (
                                format!("{:.*}", k as usize, 0.0),
                                json!({ "key": "precision", "value": k.to_string() }),
                                st.precision == k,
                            )
                        })
                        .collect(),
                ),
            ),
            row(
                t,
                "paper",
                words::SHEET.text(),
                words::THE_FIRST_SHEETS_SIZE.text(),
                seg_flags(state_entity, t, "s-paper", papers)
            ),
            row(
                t,
                "views",
                words::FIRST_VIEWS.text(),
                words::PLACED_WHEN_A_DRAWING_IS_MADE.text(),
                seg_flags(
                    state_entity,
                    t,
                    "s-views",
                    vec![
                        opt(
                            words::STANDARD_3_VIEW.text(),
                            "first_views",
                            "standard3",
                            st.first_views == "standard3"
                        ),
                        opt(
                            words::BY_HAND.text(),
                            "first_views",
                            "model_view",
                            st.first_views == "model_view"
                        ),
                        opt(
                            words::NONE.text(),
                            "first_views",
                            "empty",
                            st.first_views == "empty"
                        ),
                    ]
                ),
            ),
        ]))
        .child(section(items![
            heading(
                t,
                words::DIMENSION_TEXT.text(),
                Some(words::TYPE_FOR_WHAT_A_DIMENSION_CAN.text()),
            ),
            template(
                "linear_text",
                words::LINEAR.text(),
                &st.linear_text,
                "{{dim}}"
            ),
            template(
                "radius_text",
                words::RADIUS.text(),
                &st.radius_text,
                "R{{dim}}"
            ),
            template(
                "diameter_text",
                words::DIAMETER.text(),
                &st.diameter_text,
                "Ø{{dim}}"
            ),
            template(
                "angle_text",
                words::ANGULAR.text(),
                &st.angle_text,
                "{{dim}}°"
            ),
        ]))
        .child(section(items![
            heading(t, words::WHILE_DRAWING.text(), None),
            switch_setting(
                state_entity,
                t,
                "s-snap",
                "snap_views",
                words::SNAP_VIEWS_INTO_ALIGNMENT.text(),
                words::ALT_HOLDS_IT_OFF_WHILE_DRAGGING.text(),
                st.snap_views
            ),
            switch_setting(
                state_entity,
                t,
                "s-quick",
                "quick_views",
                words::QUICK_VIEWS.text(),
                words::LINES_FROM_THE_PARTS_MESH_AT.text(),
                st.quick_views
            ),
        ]))
        .child(section(
            items![heading(t, words::QUALITY.text(), None)]
                .into_iter()
                .chain(quality_rows(state_entity, state, false))
                .collect(),
        ))
}

/// A quality's rows, the 3D view's meshes or drawings'
/// curves: Simple or Advanced, then a level's slider or the numbers.
fn quality_rows(
    state_entity: &Entity<AppState>,
    state: &AppState,
    view: bool,
) -> Vec<gpui::AnyElement> {
    let t = &state.theme;
    let st = &state.settings;
    let whole = if view { "view_mesh" } else { "drawing_curves" };
    let (advanced, level) = if view {
        (st.view_mesh.advanced, st.view_mesh.level())
    } else {
        (st.drawing_curves.advanced, st.drawing_curves.level())
    };
    let mode = |text: &str, on: bool| {
        (
            text.to_owned(),
            json!({ "key": format!("{whole}.advanced"), "value": on }),
            advanced == on,
        )
    };
    let (label, tip) = if view {
        (
            words::MESH_QUALITY.text(),
            words::HOW_FINELY_PARTS_ARE_MESHED_TO.text(),
        )
    } else {
        (
            words::CURVE_QUALITY.text(),
            words::HOW_CLOSELY_DRAWN_CURVES_FOLLOW_THE.text(),
        )
    };
    let mut rows = items![row(
        t,
        &format!("{whole}-mode"),
        label,
        tip,
        seg_flags(
            state_entity,
            t,
            &format!("s-{whole}-mode"),
            vec![
                mode(words::SIMPLE.text(), false),
                mode(words::ADVANCED.text(), true),
            ]
        ),
    )];
    if !advanced {
        let st_e = state_entity.clone();
        let at = match level {
            Quality::Low => 0.0,
            Quality::Medium => 0.5,
            Quality::High => 1.0,
        };
        let slider = crate::controls::slider(
            format!("s-{whole}-level"),
            t,
            at,
            (words::FASTER.text(), words::FINER.text()),
            move |v, _, _, cx| {
                let to = Quality::ALL[((v * 2.0).round() as usize).min(2)];
                if to == level {
                    return;
                }
                st_e.update(cx, |s, cx| {
                    s.run(
                        "settings.set",
                        json!({ "key": format!("{whole}.level"), "value": to.id() }),
                    );
                    cx.notify();
                });
            },
        );
        let control = div()
            .flex()
            .items_start()
            .gap(px(10.))
            .child(div().w(px(180.)).child(slider))
            .child(
                div()
                    .w(px(52.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .child(level.label().text()),
            );
        let tip = if view {
            words::LOW_MESHES_COARSER_AND_FASTER_HIGH.text()
        } else {
            words::LOW_DRAWS_CURVES_COARSER_AND_FASTER.text()
        };
        rows.push(
            row(
                t,
                &format!("{whole}-level"),
                words::DETAIL.text(),
                tip,
                control,
            )
            .into_any_element(),
        );
        return rows;
    }
    let number = |key: &'static str, label: &str, tip: &str, value: f64| {
        row(
            t,
            key,
            label,
            tip,
            number_input(state_entity, state, key, value),
        )
        .into_any_element()
    };
    if view {
        let n = st.view_mesh.numbers;
        rows.push(number(
            "view_mesh.deviation",
            words::DEVIATION_MM.text(),
            words::HOW_FAR_A_FACET_MAY_LIE.text(),
            n.deviation,
        ));
        rows.push(number(
            "view_mesh.angle",
            words::ANGLE.text(),
            words::HOW_FAR_A_FACET_MAY_TURN.text(),
            n.angle,
        ));
        rows.push(number(
            "view_mesh.per_size",
            words::SIZE_RATIO.text(),
            words::A_BIG_BODY_IS_MESHED_COARSER.text(),
            n.per_size,
        ));
    } else {
        let n = st.drawing_curves.numbers;
        rows.push(number(
            "drawing_curves.deviation",
            words::DEVIATION_MM.text(),
            words::HOW_FAR_A_DRAWN_CURVE_MAY.text(),
            n.deviation,
        ));
        rows.push(number(
            "drawing_curves.per_size",
            words::SIZE_RATIO.text(),
            words::A_BIG_MODELS_CURVES_ARE_DRAWN.text(),
            n.per_size,
        ));
    }
    rows
}

fn appearance(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let mut list = div().flex().flex_col().gap(px(4.));
    for (id, name, theme) in theme_choices(state) {
        let on = state.theme_id == id;
        // Omarchy's names the theme it shows now
        let now = (id == cad_theme::omarchy::ID)
            .then(|| state.omarchy.current.as_ref().map(|o| o.name.clone()))
            .flatten();
        let swatch = |rgba: cad_theme::Rgba| {
            div()
                .size(px(16.))
                .rounded_full()
                .border_1()
                .border_color(c(t.ui.border_strong))
                .bg(c(rgba))
        };
        let mut card = div()
            .id(gpui::SharedString::from(format!("theme-{id}")))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .rounded(crate::kit::radius(5.))
            .bg(c(t.ui.bg_base))
            .border_1()
            .border_color(c(if on { t.ui.accent } else { t.ui.border }))
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .child(swatch(theme.ui.bg_window))
                    .child(swatch(theme.ui.accent))
                    .child(swatch(theme.ui.text))
                    .child(swatch(theme.drawing.canvas)),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(c(t.ui.text_strong))
                    .child(name),
            )
            .children(now.map(|now| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(words::omarchys_theme_now_now(&now).to_string())
            }))
            .on_click(command(
                state_entity,
                "settings.set",
                json!({ "key": "theme", "value": id }),
            ));
        // the chosen one: an accent border and a ring round it
        card = if on {
            card.shadow(vec![
                gpui::BoxShadow::new(px(0.), px(0.), c(t.ui.accent)).spread_radius(px(1.)),
            ])
        } else {
            card.hover(|s| s.border_color(c(t.ui.border_focus)))
        };
        list = list.child(card);
    }
    let st = &state.settings;
    let opt = |key: &str, now: &str, text: &str, value: &str| {
        (
            text.to_owned(),
            json!({ "key": key, "value": value }),
            now == value,
        )
    };
    div()
        .child(section(items![
            heading(t, words::LAYOUT.text(), None),
            row(
                t,
                "corners",
                words::CORNER_RADIUS.text(),
                words::SQUARE_SQUARE_CORNERS_AS_CLASSIC_CAD.text(),
                seg_flags(
                    state_entity,
                    t,
                    "s-corners",
                    vec![
                        opt("corners", &st.corners, words::SQUARE.text(), "square"),
                        opt("corners", &st.corners, words::TIGHT.text(), "tight"),
                        opt("corners", &st.corners, words::RELAXED.text(), "relaxed"),
                    ],
                ),
            ),
            row(
                t,
                "density",
                words::DENSITY.text(),
                words::HOW_LARGE_ICONS_ARE_AND_HOW.text(),
                seg_flags(
                    state_entity,
                    t,
                    "s-density",
                    vec![
                        opt("density", &st.density, words::COMPACT.text(), "compact"),
                        opt("density", &st.density, words::REGULAR.text(), "regular"),
                        opt(
                            "density",
                            &st.density,
                            words::COMFORTABLE.text(),
                            "comfortable"
                        ),
                    ],
                ),
            ),
        ]))
        // coloured icons and their size
        .child(section(items![
            heading(t, words::ICONS.text(), None),
            switch_setting(
                state_entity,
                t,
                "s-coloured-icons",
                "coloured_icons",
                words::COLOURED_ICONS.text(),
                words::EACH_TOOLS_ICON_IN_ITS_FAMILYS.text(),
                st.coloured_icons,
            ),
            row(
                t,
                "icon_size",
                words::ICON_SIZE.text(),
                words::HOW_LARGE_ICONS_ARE_IN_THEIR.text(),
                seg_flags(
                    state_entity,
                    t,
                    "s-icon-size",
                    crate::icon_look::IconSize::ALL
                        .map(|s| opt("icon_size", &st.icon_size, s.label(), s.id()))
                        .to_vec(),
                ),
            ),
        ]))
        // the view's Shadows and Ambient Occlusion switches, how finely: this computer's, whatever part is open
        .child(section(
            items![heading(t, words::_3D_VIEW.text(), None)]
                .into_iter()
                .chain(quality_rows(state_entity, state, true))
                .chain(items![
                    row(
                        t,
                        "shadow_quality",
                        words::SHADOW_QUALITY.text(),
                        words::HOW_SHARP_SHADOWS_ARE_WITH_SHADOWS.text(),
                        seg_flags(
                            state_entity,
                            t,
                            "s-shadow-quality",
                            Quality::ALL
                                .map(|q| opt(
                                    "shadow_quality",
                                    &st.shadow_quality,
                                    q.label().text(),
                                    q.id()
                                ))
                                .to_vec(),
                        ),
                    ),
                    row(
                        t,
                        "occlusion_quality",
                        words::AMBIENT_OCCLUSION_QUALITY.text(),
                        words::HOW_FINE_THE_SHADING_IN_CORNERS.text(),
                        seg_flags(
                            state_entity,
                            t,
                            "s-occlusion-quality",
                            Quality::ALL
                                .map(|q| {
                                    opt(
                                        "occlusion_quality",
                                        &st.occlusion_quality,
                                        q.label().text(),
                                        q.id(),
                                    )
                                })
                                .to_vec(),
                        ),
                    ),
                    // the model's edges dark or light whatever the theme
                    row(
                        t,
                        "edge_colour",
                        words::EDGE_COLOUR.text(),
                        words::THE_MODELS_EDGES_IN_THE_3D.text(),
                        seg_flags(
                            state_entity,
                            t,
                            "s-edge-colour",
                            cad_theme::EdgeTone::ALL
                                .map(|e| opt(
                                    "edge_colour",
                                    &st.edge_colour,
                                    e.label().text(),
                                    e.id()
                                ))
                                .to_vec(),
                        ),
                    ),
                    // a trial
                    switch_setting(
                        state_entity,
                        t,
                        "s-refine-still",
                        "refine_still",
                        words::SMOOTH_EDGES_WHEN_STILL.text(),
                        words::ONCE_THE_VIEW_STOPS_MOVING_ITS.text(),
                        st.refine_still,
                    ),
                ])
                .collect(),
        ))
        // how a sketch is drawn and how near a point picks: this computer's, every sketch alike
        .child(sketch_look(state_entity, state))
        .child(section(items![heading(t, words::THEME.text(), None), list]))
}

/// Appearance › Sketch: its curves' width, its points' size, and how near
/// the pointer must be to a point for it to be picked over a curve beside
/// it (`SketchLook`), each typed or stepped.
fn sketch_look(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    use crate::sketch_edit::SketchLook;
    let t = &state.theme;
    let look = &state.settings.sketch_look;
    let range = |(lo, hi): (f64, f64)| format!("{lo}–{hi} px");
    div().child(section(items![
        heading(t, words::SKETCH.text(), None),
        row(
            t,
            "sketch_line",
            words::LINE_WIDTH_PX.text(),
            &words::how_thick_a_sketchs_curves_are(&range(SketchLook::LINE)).to_string(),
            number_input(state_entity, state, "sketch_look.line", look.line),
        ),
        row(
            t,
            "sketch_point",
            words::POINT_SIZE_PX.text(),
            &words::how_big_a_sketchs_ends_centres(&range(SketchLook::POINT)).to_string(),
            number_input(state_entity, state, "sketch_look.point", look.point),
        ),
        row(
            t,
            "sketch_point_reach",
            words::POINT_PICK_DISTANCE_PX.text(),
            &words::how_near_the_pointer_must_be(
                &range(SketchLook::POINT_REACH),
                &(crate::sketch_edit::PICK_PX)
            )
            .to_string(),
            number_input(
                state_entity,
                state,
                "sketch_look.point_reach",
                look.point_reach
            ),
        ),
        sketch_colours(state_entity, state),
    ]))
}

/// The Settings key of a sketch colour's hex field (`settings.edit` keeps
/// keys as static text).
pub(crate) fn sketch_colour_key(which: cad_theme::SketchColour) -> &'static str {
    use cad_theme::SketchColour::*;
    match which {
        UnderDefined => "sketch_colour.under_defined",
        FullyDefined => "sketch_colour.fully_defined",
        OverDefined => "sketch_colour.over_defined",
        Construction => "sketch_colour.construction",
        Dimensions => "sketch_colour.dimensions",
    }
}

/// Appearance › Sketch's Custom colours: a switch, and on,
/// each colour's swatch (a click opens the colour picker under it, the
/// sketch following the drag) and its hex typed; the theme's colours again
/// at Use Theme's Colours.
fn sketch_colours(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    use cad_theme::SketchColour;
    let t = &state.theme;
    let st = &state.settings;
    let mut col = div().flex().flex_col().gap(px(6.)).child(switch_setting(
        state_entity,
        t,
        "s-custom-sketch-colours",
        "custom_sketch_colours",
        words::CUSTOM_COLOURS.text(),
        words::SKETCHES_IN_COLOURS_OF_YOUR_OWN.text(),
        st.custom_sketch_colours,
    ));
    if !st.custom_sketch_colours {
        return col;
    }
    for which in SketchColour::ALL {
        let key = sketch_colour_key(which);
        // the colour showing: the user's, else the theme's
        let now = which.of(t);
        let rgb = [now.r, now.g, now.b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        let picker = format!("sketch-colour-{}", which.id());
        let open = crate::controls::picker_open(&picker);
        let theme = t.clone();
        let toggle = picker.clone();
        let swatch = div()
            .id(gpui::SharedString::from(format!("swatch-{}", which.id())))
            .size(px(24.))
            .flex_none()
            .rounded(crate::kit::radius(5.))
            .bg(c(now))
            .border_1()
            .border_color(c(if open {
                t.ui.accent
            } else {
                t.ui.border_strong
            }))
            .cursor_pointer()
            .hover(|s| s.border_color(c(t.ui.text_strong)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, _| {
                crate::controls::toggle_picker(toggle.clone(), rgb);
                window.refresh();
            })
            .tooltip(move |_, cx| {
                Tooltip::view(
                    if open {
                        words::CLOSE_THE_COLOUR_PICKER.text()
                    } else {
                        words::PICK_A_COLOUR.text()
                    },
                    None,
                    &theme,
                    cx,
                )
            });
        col = col.child(row(
            t,
            which.id(),
            which.label().text(),
            "",
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(swatch)
                .child(text_input(
                    state_entity,
                    state,
                    key,
                    &now.to_hex(),
                    "#3d7bff",
                    90.,
                )),
        ));
        if open {
            let st = state_entity.clone();
            // under its swatch, as narrow as the material editor's
            let colour = crate::controls::colour_picker(picker, t, rgb, move |rgb, done, _, cx| {
                let hex = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
                st.update(cx, |s, cx| {
                    s.run(
                        "settings.set",
                        json!({ "key": key, "value": hex, "preview": !done }),
                    );
                    cx.notify();
                })
            });
            col = col.child(
                div()
                    .flex()
                    .justify_end()
                    .child(div().w(px(260.)).child(colour)),
            );
        }
    }
    let theme = t.clone();
    col.child(
        div().flex().justify_end().child(
            crate::controls::small_button(
                "sketch-colours-reset",
                t,
                words::USE_THEMES_COLOURS.text(),
                true,
            )
            .tooltip(move |_, cx| {
                Tooltip::view(
                    words::EACH_COLOUR_AS_THE_THEME_SHOWING.text(),
                    None,
                    &theme,
                    cx,
                )
            })
            .on_click(command(
                state_entity,
                "settings.set",
                json!({ "key": "sketch_colours_reset" }),
            )),
        ),
    )
}

fn files(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let st = &state.settings;
    let place = |label: &str, key: &'static str, path: &str, note: &str| {
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_muted))
                    .child(label.to_owned()),
            )
            .child(folder(state_entity, t, key, path))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(c(t.ui.text_faint))
                    .child(note.to_owned()),
            )
    };
    // only the folders something reads (decision 3):
    // the materials, and the sheet templates; style
    // libraries' come back with what reads them
    let lib = &state.templates.library;
    let mine: Vec<&cad_drawing::library::TemplateEntry> = lib
        .templates
        .iter()
        .filter(|e| matches!(e.source, cad_drawing::library::Source::File { .. }))
        .collect();
    let line = |name: String, meta: String, color: cad_theme::Rgba, warn: bool| {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(26.))
            .px(px(8.))
            .children(warn.then(|| crate::kit::ic("alert", 13., color)))
            .child(
                div()
                    .w(px(230.))
                    .flex_none()
                    .truncate()
                    .text_color(c(if warn { color } else { t.ui.text_strong }))
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(c(if warn { color } else { t.ui.text_muted }))
                    .child(meta),
            )
    };
    let mut found = div().flex().flex_col().gap(px(1.));
    for e in &mine {
        let name = match &e.source {
            cad_drawing::library::Source::File { name, .. } => name.clone(),
            _ => e.title.clone(),
        };
        let meta = e.papers_said();
        found = found.child(match e.problems.first() {
            Some(p) => line(
                name,
                cad_words::app::clauses(&meta, &p).to_string(),
                t.ui.warning,
                true,
            ),
            None => line(name, meta, t.ui.text_muted, false),
        });
    }
    for p in &lib.problems {
        let name = p
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        found = found.child(line(
            name,
            words::message_not_listed_until_mended(&p.message).to_string(),
            t.ui.error,
            true,
        ));
    }
    if mine.is_empty() && lib.problems.is_empty() {
        found = found.child(
            div()
                .px(px(8.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(words::NONE_YET.text()),
        );
    }
    let count = |n: usize| words::n_sheet_templates(&n).to_string();
    let small =
        |id: &'static str, text: &str, cmd: &'static str| {
            crate::controls::small_button(id, t, text.to_owned(), true).on_click(
                crate::kit::command(state_entity, cmd, serde_json::json!({})),
            )
        };
    div()
        .child(section(items![
            heading(t, words::FILES.text(), None),
            place(
                words::MATERIALS.text(),
                "materials_dir",
                &st.materials_dir,
                words::THE_MATERIALS_AND_FINISHES_EVERY_PART.text(),
            ),
            place(
                words::SHEET_TEMPLATES.text(),
                "templates_dir",
                &st.templates_dir,
                &words::your_ext_files_subfolders_are_groups(&cad_brand::template_ext!())
                    .to_string(),
            ),
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .mt(px(6.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_muted))
                        .child(if state.templates.reading > 0 {
                            words::READING_THE_FOLDER.text().to_owned()
                        } else {
                            words::found_count_read(
                                &(count(mine.len())),
                                &(match lib.problems.len() {
                                    0 => String::new(),
                                    n => words::n_not_read(&n).to_string(),
                                }),
                            )
                            .to_string()
                        }),
                )
                .child(div().flex_1())
                .child(small(
                    "s-templates-read",
                    words::READ_AGAIN.text(),
                    "templates.read"
                ))
                .child(small(
                    "s-templates-show",
                    words::SHOW_IN_FINDER.text(),
                    "templates.show_folder"
                )),
            found,
        ]))
        // saving
        .child(section(items![
            heading(t, words::SAVING.text(), None),
            switch_setting(
                state_entity,
                t,
                "s-autosave",
                "autosave",
                words::AUTOSAVE.text(),
                &words::every_as_secs_minutes_unsaved_work(
                    &(crate::recovery::AUTOSAVE_EVERY.as_secs() / 60)
                )
                .to_string(),
                st.autosave
            ),
            switch_setting(
                state_entity,
                t,
                "s-next-to-part",
                "keep_next_to_part",
                words::DRAWINGS_NEXT_TO_THEIR_PART.text(),
                words::A_NEW_DRAWINGS_SAVE_AS_STARTS.text(),
                st.keep_next_to_part
            ),
        ]))
}

/// An extension's page (Settings › Flow): where it finds
/// each program it drives (its manifest's `settings`), picked with
/// Browse…, cleared back to where the program is usually installed. It
/// gets them when it starts, so it starts again for a new one.
fn extension_page(state_entity: &Entity<AppState>, state: &AppState, index: usize) -> Div {
    let t = &state.theme;
    let Some(m) = state.extensions.host.manifests().nth(index) else {
        return div();
    };
    let mine = state.settings.extensions.get(&m.id);
    let mut rows: Vec<gpui::AnyElement> = vec![
        heading(
            t,
            &m.name,
            Some(&words::where_name_finds_the_programs_it(&m.name).to_string()),
        )
        .into_any_element(),
    ];
    for d in &m.settings {
        let key = format!("ext.{}.{}", m.id, d.id);
        let path = mine.and_then(|s| s.get(&d.id)).cloned().unwrap_or_default();
        rows.push(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_muted))
                        .child(d.label.clone()),
                )
                .child(program(state_entity, t, key, &path))
                .children((!d.tip.is_empty()).then(|| {
                    div()
                        .text_size(px(10.5))
                        .text_color(c(t.ui.text_faint))
                        .child(d.tip.clone())
                }))
                .into_any_element(),
        );
    }
    div().child(section(rows))
}

/// A program setting: where it is (faint "Where it is usually installed"
/// when none is set), Browse… (the system's file panel: a program or an
/// app) and, when set, × to clear it.
fn program(state: &Entity<AppState>, t: &Theme, key: String, path: &str) -> impl IntoElement {
    let shown = if path.is_empty() {
        words::WHERE_IT_IS_USUALLY_INSTALLED.text().to_owned()
    } else {
        cad_kernel::written::shown(std::path::Path::new(path))
    };
    let browse_key = key.clone();
    let st = state.clone();
    let small = |id: String| {
        div()
            .id(gpui::SharedString::from(id))
            .h(px(24.))
            .px(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .rounded(crate::kit::radius(5.))
            .bg(c(t.ui.bg_base))
            .border_1()
            .border_color(c(t.ui.border))
            .text_size(px(11.))
            .text_color(c(t.ui.text))
            .cursor_pointer()
            .hover(|s| s.bg(c(t.ui.bg_hover)))
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(24.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(5.))
                .bg(c(t.ui.bg_base))
                .border_1()
                .border_color(c(t.ui.border))
                .overflow_hidden()
                .font_family(if path.is_empty() {
                    crate::assets::SANS
                } else {
                    MONO
                })
                .text_size(px(11.5))
                .text_color(c(if path.is_empty() {
                    t.ui.text_faint
                } else {
                    t.ui.text
                }))
                // its own box: text straight in a flex box keeps its width
                // and is cut without the …
                .child(div().min_w_0().truncate().child(shown)),
        )
        .children((!path.is_empty()).then(|| {
            let theme = t.clone();
            small(format!("clear-{key}"))
                .child(ic("x", 11., t.ui.text_muted))
                .tooltip(move |_, cx| {
                    Tooltip::view(
                        words::LOOK_WHERE_IT_IS_USUALLY_INSTALLED.text(),
                        None,
                        &theme,
                        cx,
                    )
                })
                .on_click(command(
                    state,
                    "settings.set",
                    json!({ "key": key, "value": "" }),
                ))
        }))
        .child(
            small(format!("choose-{browse_key}"))
                .child(words::BROWSE.text())
                .on_click(move |_, _, cx| {
                    let pick = crate::path_pick::choose_files(cx, words::USE_THIS.text(), false);
                    let (st, key) = (st.clone(), browse_key.clone());
                    cx.spawn(async move |cx| {
                        if let Some(p) = pick.await.and_then(|p| p.into_iter().next()) {
                            st.update(cx, |s, cx| {
                                s.run(
                                    "settings.set",
                                    json!({ "key": key, "value": p.to_string_lossy() }),
                                );
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }),
        )
}

fn about(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let line = |label: &str, text: String| {
        div()
            .flex()
            .gap(px(12.))
            .child(
                div()
                    .w(px(110.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(label.to_owned()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .child(text),
            )
    };
    div()
        .child(section(items![
            heading(
                t,
                app!(),
                Some(&words::version_cad_brand(&(cad_brand::VERSION)).to_string())
            ),
            // the three virtues it holds a design to (cad-brand)
            div()
                .text_size(px(12.))
                .italic()
                .text_color(c(t.ui.text_faint))
                .child(cad_brand::MOTTO),
            line(words::ENGINE.text(), state.engine_label()),
            line("", state.kernel_description.render().into_owned()),
            // the engine kernel.hello named, not a guess from what it can do
            line(
                words::DRAWINGS.text(),
                if state.files.mock_kernel {
                    words::REPLAYED_BY_THE_MOCK_KERNEL.text().into()
                } else {
                    words::projected_by_kernel_label(&state.kernel_label.render()).to_string()
                },
            ),
            line(
                words::SETTINGS_FILE.text(),
                crate::settings::Settings::path()
                    .map(|p| cad_kernel::written::shown(&p))
                    .unwrap_or_default(),
            ),
        ]))
        .children(crate::app_update_views::about(state_entity, state))
        .child(licences(state_entity, state))
}

/// The app's own licence, with its copyright and that it comes
/// with no warranty, as the GPL asks of a program with windows (section 5 d).
/// Then the principal pieces of open-source software it carries, as their licences ask it to say: each with its licence and
/// copyright, the LGPL's terms for the engine's library and the app's
/// sketch solver, and Show Licences, every piece with its licence's text
/// (scripts/release/notices.py). The app's engine ports what
/// it does from FreeCAD's source, and the solver (cad-gcs) is
/// the app's, its equations FreeCAD's planegcs's, ported: their authors'
/// copyright is shown with them, as the LGPL asks of a program showing
/// copyrights. FreeCAD itself is no longer carried.
const PIECES: [(cad_words::Msg, cad_words::Msg, cad_words::Msg); 5] = [
    (
        words::FREECAD_PORTED,
        words::LGPL_2_1_OR_LATER,
        words::JUERGEN_RIEGEL_WERNER_MAYER_YORIK_VAN,
    ),
    (
        words::OPEN_CASCADE_TECHNOLOGY,
        words::LGPL_2_1_WITH_EXCEPTION,
        words::OPEN_CASCADE_SAS,
    ),
    (
        words::SKETCH_SOLVER,
        words::LGPL_2_1_OR_LATER,
        words::KONSTANTINOS_POULIOS_VICTOR_TITOV_FREECADS,
    ),
    (
        words::GPUI_GPUI_CE,
        words::APACHE_2_0,
        words::ZED_INDUSTRIES_INC_AND_THE_GPUI,
    ),
    (
        words::IBM_PLEX,
        words::SIL_OPEN_FONT_LICENSE_1_1,
        words::IBM_CORP,
    ),
];

/// What the LGPL lets whoever has the app do with the engine's library
/// and the app's sketch solver (LGPL 2.1 section 6), and where their
/// source is.
const LGPL_TERMS: cad_words::Msg = words::OPEN_CASCADE_TECHNOLOGY_IS_A_SET;

fn licences(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let note = |text: &str| {
        div()
            .text_size(px(11.))
            .text_color(c(t.ui.text_muted))
            .child(text.to_owned())
    };
    let mut items = vec![
        heading(
            t,
            words::LICENCE.text(),
            Some(words::VOLASTRA_AUTHORS.text()),
        )
        .into_any_element(),
        note(words::VOLASTRA_IS_OPEN_SOURCE.text())
            .mb(px(8.))
            .into_any_element(),
        heading(
            t,
            words::OPEN_SOURCE_SOFTWARE.text(),
            Some(words::WHAT_VOLASTRA_IS_BUILT_ON_EACH.text()),
        )
        .into_any_element(),
    ];
    for (name, licence, by) in PIECES {
        items.push(
            div()
                .flex()
                .gap(px(12.))
                .text_size(px(12.))
                .child(
                    div()
                        .w(px(150.))
                        .flex_none()
                        .text_color(c(t.ui.text))
                        .child(name.text()),
                )
                .child(
                    div()
                        .w(px(150.))
                        .flex_none()
                        .text_color(c(t.ui.text_muted))
                        .child(licence.text()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(c(t.ui.text_muted))
                        .child(by.text()),
                )
                .into_any_element(),
        );
    }
    items.push(note(words::AND_THE_OTHER_PIECES_SHOW_LICENCES.text()).into_any_element());
    items.push(note(LGPL_TERMS.text()).mt(px(4.)).into_any_element());
    items.push(
        div()
            .flex()
            .mt(px(4.))
            .child(
                div()
                    .id("show-licences")
                    .h(px(24.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded(crate::kit::radius(5.))
                    .bg(c(t.ui.bg_base))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .text_size(px(11.))
                    .text_color(c(t.ui.text))
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .child(words::SHOW_LICENCES.text())
                    .on_click(command(state_entity, "window.licences", Value::Null)),
            )
            .into_any_element(),
    );
    div().child(section(items))
}

fn keymap(
    state_entity: &Entity<AppState>,
    state: &AppState,
    v: &crate::settings::SettingsView,
) -> Div {
    let t = &state.theme;
    let (_, want) = KEY_CONTEXTS[v.key_context];
    // the search (the command's name, any case)
    let mut search = div()
        .id("keys-search")
        .relative()
        .h(px(26.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(crate::kit::radius(5.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if v.searching {
            t.ui.border_focus
        } else {
            t.ui.border
        }))
        .text_size(px(13.))
        .text_color(c(t.ui.text))
        .cursor_text()
        .child(ic("search", 12., t.ui.text_faint));
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        &v.search.text,
        crate::assets::SANS,
        13.,
        crate::field_mouse::buf(|s| {
            s.settings_view
                .as_mut()
                .filter(|v| v.searching)
                .map(|v| &mut v.search)
        }),
        |s| s.run("settings.search", Value::Null),
    );
    search = if v.searching {
        search
            .child(mouse.wrap(typed(t, &v.search)))
            .child(edit_probe(state))
    } else if v.search.text.is_empty() {
        search.child(
            div()
                .text_color(c(t.ui.text_faint))
                .child(words::SEARCH_COMMANDS.text()),
        )
    } else {
        search.child(mouse.wrap(v.search.text.clone()))
    };
    search = mouse.on(search);
    let mut tabs = div()
        .flex()
        .gap(px(2.))
        .p(px(2.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base));
    for (i, (name, _)) in KEY_CONTEXTS.iter().enumerate() {
        let on = i == v.key_context;
        tabs = tabs.child(
            div()
                .id(("key-ctx", i))
                .h(px(20.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(4.))
                .text_size(px(11.5))
                .bg(c(if on {
                    t.ui.bg_selected
                } else {
                    cad_theme::Rgba::default()
                }))
                .text_color(c(if on {
                    t.ui.text_strong
                } else {
                    t.ui.text_muted
                }))
                .child(name.text())
                .on_click(command(
                    state_entity,
                    "settings.key_context",
                    json!({ "index": i }),
                )),
        );
    }
    let query = v.search.text.trim().to_lowercase();
    // changed from the preset's (the app's own when none): what Reset
    // brings back
    let defaults = state.preset_keymap();
    let mut list = div().flex().flex_col().gap(px(1.));
    let mut rows = 0;
    for spec in state.commands.iter() {
        if matches!(spec.category, Category::Internal | Category::Debug) {
            continue;
        }
        if !query.is_empty() && !spec.has(&query) {
            continue;
        }
        let ctx = context_of(spec);
        let shown = match want {
            None => true,
            Some(w) => ctx.is_some_and(|c| c == w || c.starts_with(&format!("{w}."))),
        };
        if !shown {
            continue;
        }
        let keys = crate::settings::shown_keys(&state.keymap, spec);
        let default_keys = crate::settings::shown_keys(&defaults, spec);
        let changed = keys != default_keys;
        rows += 1;
        if rows > 200 {
            break;
        }
        let capture = v.capture.as_ref().filter(|c| c.command == spec.id.0);
        let capturing = capture.is_some();
        // each key its own badge, changed alone; a new
        // one in the accent; + adds one, the others kept
        let pressing = || {
            div()
                .h(px(20.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(5.))
                .bg(c(t.ui.accent))
                .text_color(c(t.ui.accent_fg))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(10.5))
                .child(words::PRESS_A_KEY.text())
                .into_any_element()
        };
        let badge = |id: String, label: String, new: bool, tip: &'static str, args: Value| {
            let theme = t.clone();
            let accent = if new { t.ui.accent } else { t.ui.border };
            div()
                .id(gpui::SharedString::from(id))
                .min_w(px(28.))
                .h(px(20.))
                .px(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(5.))
                .bg(c(t.ui.bg_base))
                .border_1()
                .border_color(c(accent))
                .font_family(MONO)
                .text_size(px(10.5))
                .text_color(c(if new { t.ui.accent } else { t.ui.text_muted }))
                .hover(|s| {
                    s.border_color(c(t.ui.accent))
                        .text_color(c(t.ui.text_strong))
                })
                .child(label)
                .tooltip(move |_, cx| Tooltip::view(tip, None, &theme, cx))
                .on_click(command(state_entity, "settings.capture", args))
                .into_any_element()
        };
        let mut badges = div().flex().flex_none().items_center().gap(px(4.));
        for k in &keys {
            if capture.is_some_and(|c| c.replacing.as_deref() == Some(k.as_str())) {
                badges = badges.child(pressing());
                continue;
            }
            badges = badges.child(badge(
                format!("key-{}-{k}", spec.id.0),
                chord_label(k),
                !default_keys.contains(k),
                words::CHANGE_THIS_KEY_THE_OTHERS_STAY.text(),
                json!({ "command": spec.id.0, "context": ctx, "key": k }),
            ));
        }
        let add = json!({ "command": spec.id.0, "context": ctx });
        badges = if capture.is_some_and(|c| c.replacing.is_none()) {
            badges.child(pressing())
        } else if keys.is_empty() {
            badges.child(badge(
                format!("key-{}", spec.id.0),
                words::NONE.text().into(),
                false,
                words::ADD_A_KEY.text(),
                add,
            ))
        } else {
            badges.child(badge(
                format!("key-add-{}", spec.id.0),
                "+".into(),
                false,
                words::ADD_A_KEY.text(),
                add,
            ))
        };
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(4.))
            .py(px(5.))
            .rounded(crate::kit::radius(2.))
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .child(spec.title()),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(c(t.ui.text_faint))
                    .child(crate::settings::where_label(spec)),
            )
            .child(badges);
        if capturing {
            row = row.bg(c(t.ui.bg_hover)).child(
                div()
                    .id("key-capture-cancel")
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(crate::kit::radius(5.))
                    .text_size(px(10.5))
                    .text_color(c(t.ui.text_muted))
                    .hover(|s| s.bg(c(t.ui.bg_selected)))
                    .child(cad_words::app::CANCEL.text())
                    .on_click(command(state_entity, "settings.capture", Value::Null)),
            );
        } else if changed {
            let theme = t.clone();
            let was = if default_keys.is_empty() {
                words::NONE.text().into()
            } else {
                default_keys
                    .iter()
                    .map(|k| chord_label(k))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            row = row.child(
                div()
                    .id(gpui::SharedString::from(format!("key-reset-{}", spec.id.0)))
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(crate::kit::radius(5.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .text_size(px(10.5))
                    .text_color(c(t.ui.text_faint))
                    .hover(|s| s.border_color(c(t.ui.border)).bg(c(t.ui.bg_hover)))
                    .child(words::RESET.text())
                    .tooltip(move |_, cx| {
                        Tooltip::view(
                            words::reset_to_default_was(&was).to_string(),
                            None,
                            &theme,
                            cx,
                        )
                    })
                    .on_click(command(
                        state_entity,
                        "settings.reset_key",
                        json!({ "command": spec.id.0 }),
                    )),
            );
        }
        list = list.child(row);
        if capturing && let Some((chord, clash)) = &v.clash {
            let other = clash.command.as_str();
            let other_title = state
                .commands
                .get(other)
                .map(|s| s.title())
                .unwrap_or(other);
            // where it meets the other: its own context, the other loses
            // it; a nested one, the other keeps it there
            let place = crate::settings::context_label(clash.context.as_deref());
            let (said, act) = if clash.shadows {
                (
                    words::in_place_chord_stays_other_title(
                        &chord_label(chord),
                        &other_title,
                        &place,
                    )
                    .to_string(),
                    words::BIND_ANYWAY.text(),
                )
            } else {
                (
                    words::chord_is_other_title_place(&chord_label(chord), &other_title, &place)
                        .to_string(),
                    words::REASSIGN.text(),
                )
            };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(4.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .child(div().flex_1().text_color(c(t.ui.error)).child(said))
                    .child(
                        div()
                            .id("key-reassign")
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(crate::kit::radius(5.))
                            .bg(c(t.ui.accent))
                            .text_size(px(10.5))
                            .text_color(c(t.ui.accent_fg))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(act)
                            .on_click(command(state_entity, "settings.reassign", Value::Null)),
                    )
                    .child(
                        div()
                            .id("key-cancel")
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(crate::kit::radius(5.))
                            .border_1()
                            .border_color(c(t.ui.border))
                            .text_size(px(10.5))
                            .child(cad_words::app::CANCEL.text())
                            .on_click(command(state_entity, "settings.capture", Value::Null)),
                    ),
            );
        }
    }
    if rows == 0 {
        list = list.child(
            div()
                .py(px(12.))
                .text_size(px(12.))
                .italic()
                .text_color(c(t.ui.text_faint))
                .child(words::NO_COMMAND_MATCHES.text()),
        );
    }
    // Reset All at the top, where its question shows:
    // it asks first, and waits, saying why, while no key is changed
    let changes = state.settings.command_keys.len();
    let reset_all = (!v.confirm_reset).then(|| {
        let theme = t.clone();
        let el =
            crate::controls::small_button("keys-reset", t, words::RESET_ALL.text(), changes > 0);
        if changes > 0 {
            el.tooltip(move |_, cx| {
                Tooltip::view(
                    words::EVERY_KEY_BACK_TO_ITS_DEFAULT.text(),
                    None,
                    &theme,
                    cx,
                )
            })
            .on_click(command(state_entity, "settings.reset_keys", Value::Null))
        } else {
            el.tooltip(move |_, cx| {
                Tooltip::why(
                    words::EVERY_KEY_BACK_TO_ITS_DEFAULT.text(),
                    None,
                    Some(crate::settings::KEYS_ARE_DEFAULTS.text().into()),
                    &theme,
                    cx,
                )
            })
        }
    });
    let question = v.confirm_reset.then(|| {
        // one line: the rows' own Reset say what changed
        let said = words::RESET_EVERY_KEY_TO_ITS_DEFAULT.text();
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(6.))
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.bg_base))
            .border_1()
            .border_color(c(t.ui.border))
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(c(t.ui.text))
                    .child(said),
            )
            .child(
                crate::controls::small_button(
                    "keys-reset-cancel",
                    t,
                    cad_words::app::CANCEL.text(),
                    true,
                )
                .on_click(command(
                    state_entity,
                    "settings.reset_keys",
                    json!({ "cancel": true }),
                )),
            )
            .child(
                div()
                    .id("keys-reset-go")
                    .flex_none()
                    .h(crate::kit::dense(24.))
                    .px(crate::kit::dense(9.))
                    .flex()
                    .items_center()
                    .rounded(crate::kit::radius(6.))
                    .bg(c(t.ui.accent))
                    .text_size(px(11.5))
                    .text_color(c(t.ui.accent_fg))
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|s| s.opacity(0.92))
                    .child(words::RESET_ALL_2.text())
                    .on_click(command(
                        state_entity,
                        "settings.reset_keys",
                        json!({ "confirm": true }),
                    )),
            )
    });
    let mut parts = items![
        div()
            .flex()
            .items_start()
            .gap(px(12.))
            .child(div().flex_1().min_w_0().child(heading(
                t,
                words::KEYMAP.text(),
                Some(words::CLICK_A_KEY_TO_CHANGE_IT.text())
            )))
            .children(reset_all)
    ];
    parts.push(
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(c(t.ui.text))
                            .child(words::SHORTCUTS_AS_IN.text()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_muted))
                            .child(words::ANOTHER_PROGRAMS_KEYS_TO_START_FROM.text()),
                    ),
            )
            .child(keys_dropdown(state_entity, state, "s-keys-preset"))
            .into_any_element(),
    );
    parts.extend(question.map(IntoElement::into_any_element));
    parts.extend(items![search, tabs, list]);
    div().child(section(parts))
}
