//! Get Started: the first run's dialog in pages, each a step along its top.
//!
//! 1. Look and feel: the themes as small windows of the app, the column in
//!    their view, dark ones over light, Rome's first in each row; the
//!    camera's preset, a mouse lit where its buttons move the view; the
//!    keys' preset, a few of its keys.
//! 2. Standards: ISO, ANSI or AS 1100 by their countries' flags in
//!    outline; the default sheet; first or third angle as two small
//!    sheets; the units.
//! 3. Storage: files and folders, the way to just get started, or Imbrex.
//! 4. Imbrex, while it is chosen: join the organisation's server, or set
//!    one up on this computer, Settings › Imbrex's own fields and commands.
//!
//! Every control is a command (`settings.set`, `settings.*_menu`,
//! `settings.get_started_step`, `pdm.*`); the view only draws. The
//! line art is `scripts/welcome-art.py`'s, the column `start-art.py`'s.

use crate::app_state::AppState;
use crate::kit::{Tooltip, c, chord_label, command, float_shadow, ic};
use crate::navigation::{Action, Button, Navigation, Pivot, Second};
use crate::settings::{Drafting, GetStartedStep};
use cad_brand::pdm;
use cad_core::units::LengthUnit;
use cad_drawing::standard::Projection;
use cad_theme::{Rgba, Theme, Variant};
use cad_words::ui::get_started_view as words;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, div, linear_color_stop,
    linear_gradient, px, svg,
};
use serde_json::{Value, json};
use std::sync::OnceLock;

/// The themes the first page offers, dark over light, Rome's first in
/// each; the others are in Settings › Appearance. Where Omarchy is installed
/// its theme comes before them in the row it belongs to, in place of the last.
const DARK: [&str; 3] = ["rome-dark", "tokyo-night", "everforest"];
const LIGHT: [&str; 3] = ["rome", "studio-light", "classic-cad"];

/// The dialog's width; its pages lay out inside it.
const WIDTH: f32 = 1000.;

/// The pages' least height, the tallest's (Look and feel), so the dialog
/// keeps its size and its steps their place from page to page.
const PAGE_HEIGHT: f32 = 615.;

/// The six themes, read once: a theme's file parsed per frame for its
/// card would be needless work.
fn themes() -> &'static Vec<(&'static str, Theme)> {
    static THEMES: OnceLock<Vec<(&'static str, Theme)>> = OnceLock::new();
    THEMES.get_or_init(|| {
        DARK.iter()
            .chain(LIGHT.iter())
            .filter_map(|id| cad_theme::builtin::theme(id).map(|t| (*id, t)))
            .collect()
    })
}

/// The dialog over the window, or nothing while it is not asked for.
pub fn render(state_entity: &Entity<AppState>, state: &AppState) -> Option<impl IntoElement> {
    if !state.get_started {
        return None;
    }
    // Settings' typing held for the Imbrex page: its boxes are this view's
    if let Some(v) = state.settings_view.as_ref().filter(|v| v.embedded) {
        v.edit_boxes.borrow_mut().clear();
    }
    let t = &state.theme;
    let step = state.get_started_step;
    let page = match step {
        GetStartedStep::Look => look(state_entity, state),
        GetStartedStep::Standards => standards(state_entity, state),
        GetStartedStep::Storage => storage(state_entity, state),
        GetStartedStep::Imbrex => imbrex(state_entity, state),
    };
    let mut shade = t.ui.bg_window;
    shade.a = 0.72;
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(c(shade))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(WIDTH))
                    .flex()
                    .flex_col()
                    .rounded(crate::kit::radius(14.))
                    .bg(c(t.ui.bg_elevated))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(float_shadow(t, 16., 48.))
                    .child(header(state_entity, state))
                    .child(
                        div()
                            .min_h(px(PAGE_HEIGHT))
                            .px(px(32.))
                            .pt(px(6.))
                            .pb(px(22.))
                            .child(page),
                    )
                    .child(footer(state_entity, state)),
            ),
    )
}

// ---------------------------------------------------------------- frame

/// The mark and the welcome; the steps along the right.
fn header(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let steps = state.get_started_steps();
    let at = steps
        .iter()
        .position(|s| *s == state.get_started_step)
        .unwrap_or(0);
    let mut row = div().flex().flex_none().items_center().gap(px(8.));
    for (i, s) in steps.iter().enumerate() {
        let (now, done) = (i == at, i < at);
        let number = div()
            .size(px(22.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD);
        let number = if now {
            number
                .bg(c(t.ui.accent))
                .border_color(c(t.ui.accent))
                .text_color(c(t.ui.accent_fg))
                .child(format!("{}", i + 1))
        } else if done {
            number
                .bg(c(t.ui.accent_bg))
                .border_color(c(t.ui.accent.with_alpha(0.4)))
                .child(ic("check", 11., t.ui.text_strong))
        } else {
            number
                .border_color(c(t.ui.border_strong))
                .text_color(c(t.ui.text_muted))
                .child(format!("{}", i + 1))
        };
        if i > 0 {
            row = row.child(div().w(px(18.)).h(px(1.)).bg(c(t.ui.border_strong)));
        }
        row = row.child(
            div()
                .id(SharedString::from(format!("gs-step-{}", s.id())))
                .flex()
                .items_center()
                .gap(px(7.))
                .h(px(28.))
                .cursor_pointer()
                .child(number)
                .child(
                    div()
                        .text_size(px(12.))
                        .when_some_weight(now)
                        .text_color(c(if now {
                            t.ui.text_strong
                        } else if done {
                            t.ui.text
                        } else {
                            t.ui.text_muted
                        }))
                        .child(s.name()),
                )
                .on_click(command(
                    state_entity,
                    "settings.get_started_step",
                    json!({ "step": s.id() }),
                )),
        );
    }
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(32.))
        .pt(px(24.))
        .pb(px(18.))
        .child(mark(t, "cad-mark", 38., t.ui.text_strong))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(words::WELCOME_TO_VOLASTRA.text()),
                ),
        )
        .child(row)
}

/// A weight for the step showing.
trait Weight {
    fn when_some_weight(self, now: bool) -> Self;
}

impl Weight for Div {
    fn when_some_weight(self, now: bool) -> Self {
        if now {
            self.font_weight(FontWeight::SEMIBOLD)
        } else {
            self
        }
    }
}

/// Where Settings is, Back, and Next or Start; on Imbrex's page, Not now.
fn footer(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let step = state.get_started_step;
    let last = state.get_started_last();
    let ready = state.get_started_ready();
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(32.))
        .py(px(16.))
        .border_t_1()
        .border_color(c(t.ui.border))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(match state.key_label_in("window.settings", None) {
                    Some(k) => words::all_of_these_can_be_changed(&k).to_string(),
                    None => words::ALL_OF_THESE_CAN_BE_CHANGED_2.text().into(),
                }),
        );
    if step == GetStartedStep::Imbrex {
        let entity = state_entity.clone();
        row = row.child(
            div()
                .id("gs-not-now")
                .px(px(6.))
                .h(px(32.))
                .flex()
                .items_center()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(t.ui.accent))
                .cursor_pointer()
                .hover(|s| s.opacity(0.8))
                .child(words::NOT_NOW_USE_FILES_AND_FOLDERS.text())
                .on_click(move |_, _, cx| {
                    entity.update(cx, |s, cx| {
                        s.run(
                            "settings.get_started_step",
                            json!({ "imbrex": false, "step": "storage" }),
                        );
                        cx.notify();
                    })
                }),
        );
    }
    if step != GetStartedStep::Look {
        row = row.child(
            plain_button(t, "gs-back", words::BACK.text()).on_click(command(
                state_entity,
                "settings.get_started_step",
                json!({ "step": "back" }),
            )),
        );
    }
    // Imbrex's page: a way in, or Not now, is the way past it
    if step == GetStartedStep::Imbrex && !ready {
        return row;
    }
    let (label, run): (&str, (&'static str, Value)) = if last {
        (
            words::START.text(),
            ("settings.get_started_done", Value::Null),
        )
    } else {
        (
            words::NEXT.text(),
            ("settings.get_started_step", json!({ "step": "next" })),
        )
    };
    let primary = div()
        .id("gs-start")
        .h(px(32.))
        .px(px(20.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.accent))
        .text_color(c(t.ui.accent_fg))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label);
    let primary = if ready {
        primary
            .cursor_pointer()
            .hover(|s| s.opacity(0.92))
            .on_click(command(state_entity, run.0, run.1))
    } else {
        // Imbrex waits for its sign-in; Not now is the way past it
        let theme = t.clone();
        primary.opacity(0.45).tooltip(move |_, cx| {
            Tooltip::why(
                words::START.text(),
                None,
                Some(words::JOIN_OR_SET_UP_IMBREX_FIRST.text().into()),
                &theme,
                cx,
            )
        })
    };
    row.child(primary)
}

/// A quiet button: Back, Check, Browse.
fn plain_button(t: &Theme, id: &str, text: &str) -> gpui::Stateful<Div> {
    div()
        .id(SharedString::from(id.to_owned()))
        .h(px(32.))
        .px(px(16.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_surface))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .text_color(c(t.ui.text_strong))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(text.to_owned())
}

/// A page's section heading and what it is for beside it.
fn heading(t: &Theme, title: &str, note: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .mb(px(12.))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(title.to_owned()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(note.to_owned()),
        )
}

/// What a card not chosen shows under the pointer: a thin ring, faintly in
/// the accent, and nothing moves.
fn hover_ring(t: &Theme) -> Rgba {
    t.ui.accent.with_alpha(0.55)
}

/// A card that is one of several choices: ringed in the accent when it
/// is the one set.
fn choice(t: &Theme, id: String, chosen: bool) -> gpui::Stateful<Div> {
    let card = div()
        .id(SharedString::from(id))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_surface))
        .cursor_pointer();
    if chosen {
        card.border_2().border_color(c(t.ui.accent))
    } else {
        card.border_1()
            .border_color(c(t.ui.border))
            .hover(|s| s.border_color(c(hover_ring(t))))
    }
}

/// A drawing's layers, bottom to top, each tinted (an SVG paints as one
/// colour from its alpha, `assets::WELCOME`).
fn figure(layers: &[(&str, Rgba)], w: f32, h: f32) -> Div {
    let mut el = div().relative().w(px(w)).h(px(h)).flex_none();
    for (path, colour) in layers {
        el = el.child(
            svg()
                .path(SharedString::from((*path).to_owned()))
                .absolute()
                .top_0()
                .left_0()
                .w(px(w))
                .h(px(h))
                .text_color(c(*colour)),
        );
    }
    el
}

/// A brand's mark: its lines and its warm dot (the start page's).
pub(crate) fn mark(t: &Theme, name: &str, size: f32, line: Rgba) -> Div {
    let (lines, dot) = (
        format!("start/{name}.line.svg"),
        format!("start/{name}.dot.svg"),
    );
    figure(
        &[(lines.as_str(), line), (dot.as_str(), t.ornament.dot)],
        size,
        size,
    )
}

// ------------------------------------------------------- page 1: look

fn look(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let mut rows = div().flex().flex_col().gap(px(14.));
    for (variant, label, ids) in [
        (Variant::Dark, words::DARK.text(), DARK),
        (Variant::Light, words::LIGHT.text(), LIGHT),
    ] {
        let mut cards = div().flex_1().flex().gap(px(16.));
        let omarchy = state.omarchy.current.as_ref();
        let omarchy = omarchy.filter(|o| o.theme.variant == variant);
        let bundled = ids
            .iter()
            .filter_map(|id| themes().iter().find(|(i, _)| i == id));
        for (id, theme) in omarchy
            .map(|o| (cad_theme::omarchy::ID, &o.theme))
            .into_iter()
            .chain(bundled.map(|(id, theme)| (*id, theme)))
            .take(ids.len())
        {
            cards = cards.child(theme_card(state_entity, state, id, theme));
        }
        rows = rows.child(
            div()
                .flex()
                .items_start()
                .gap(px(16.))
                .child(
                    div()
                        .w(px(52.))
                        .flex_none()
                        .pt(px(60.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(t.ui.text_muted))
                        .child(label),
                )
                .child(cards),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(px(22.))
        .child(
            div()
                .child(heading(
                    t,
                    words::THEME.text(),
                    words::ZENBURN_MONOKAI_AND_CUSTOM_THEMES_ARE.text(),
                ))
                .child(rows),
        )
        .child(
            div()
                .flex()
                .gap(px(24.))
                .child(div().flex_1().min_w_0().child(camera(state_entity, state)))
                .child(div().flex_1().min_w_0().child(keys(state_entity, state))),
        )
        .into_any_element()
}

/// A theme as a small window of the app in it: the tab strip, the tree
/// with a row picked, the view with the start page's column as the part.
fn theme_card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    id: &'static str,
    k: &Theme,
) -> AnyElement {
    let t = &state.theme;
    let chosen = state.theme_id == id;
    let bar = |w: f32, colour: Rgba| {
        div()
            .h(px(4.))
            .w(gpui::relative(w))
            .rounded(px(2.))
            .bg(c(colour))
    };
    let tree = div()
        .absolute()
        .left(px(6.))
        .top(px(20.))
        .w(px(70.))
        .bottom(px(6.))
        .rounded(px(5.))
        .bg(c(k.ui.bg_surface))
        .px(px(7.))
        .py(px(9.))
        .flex()
        .flex_col()
        .gap(px(7.))
        .child(bar(0.78, k.ui.text_faint))
        .child(bar(0.6, k.ui.text_faint))
        .child(
            div()
                .h(px(10.))
                .rounded(px(3.))
                .bg(c(k.ui.accent.with_alpha(0.22)))
                .flex()
                .items_center()
                .pl(px(4.))
                .child(bar(0.62, k.ui.accent)),
        )
        .child(bar(0.7, k.ui.text_faint))
        .child(bar(0.5, k.ui.text_faint))
        .child(
            div()
                .mt(px(2.))
                .h(px(3.))
                .rounded(px(2.))
                .bg(c(k.ui.rollback_bar)),
        );
    let column = figure(
        &[
            ("start/column-plate.fill.svg", k.cad.face),
            ("start/column-plate.hatch.svg", k.cad.edge.with_alpha(0.5)),
            ("start/column-plate.line.svg", k.cad.edge),
        ],
        92.,
        101.,
    );
    let view = div()
        .absolute()
        .left(px(82.))
        .top(px(20.))
        .right(px(6.))
        .bottom(px(6.))
        .rounded(px(5.))
        .overflow_hidden()
        .bg(linear_gradient(
            180.,
            linear_color_stop(c(k.cad.viewport_bg_top), 0.),
            linear_color_stop(c(k.cad.viewport_bg_bottom), 1.),
        ))
        .flex()
        .justify_center()
        .pt(px(6.))
        .child(column);
    let mut preview = div()
        .relative()
        .w_full()
        .h(px(140.))
        .rounded(px(9.))
        .overflow_hidden()
        .bg(c(k.ui.bg_window))
        .child(
            div()
                .absolute()
                .left(px(8.))
                .top(px(5.))
                .w(px(54.))
                .h(px(10.))
                .rounded(px(3.))
                .bg(c(k.ui.bg_surface)),
        )
        .child(
            div()
                .absolute()
                .left(px(66.))
                .top(px(5.))
                .w(px(40.))
                .h(px(10.))
                .rounded(px(3.))
                .bg(c(k.ui.bg_base)),
        )
        .child(tree)
        .child(view);
    preview = if chosen {
        preview.border_2().border_color(c(t.ui.accent)).child(
            div()
                .absolute()
                .right(px(8.))
                .top(px(26.))
                .size(px(20.))
                .rounded_full()
                .bg(c(t.ui.accent))
                .flex()
                .items_center()
                .justify_center()
                .child(ic("check", 12., t.ui.accent_fg)),
        )
    } else {
        let group = SharedString::from(format!("gs-theme-{id}"));
        preview
            .border_1()
            .border_color(c(t.ui.border))
            .group_hover(group, |s| s.border_color(c(hover_ring(t))))
    };
    let mut name = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(13.))
        .text_color(c(if chosen { t.ui.text_strong } else { t.ui.text }))
        .child(crate::settings_view::theme_name(id));
    if chosen {
        name = name.font_weight(FontWeight::SEMIBOLD);
    }
    if id == "rome-dark" {
        name = name.child(
            div()
                .px(px(7.))
                .rounded(px(7.))
                .border_1()
                .border_color(c(t.ui.accent.with_alpha(0.4)))
                .bg(c(t.ui.accent_bg))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::NEW.text()),
        );
    }
    div()
        .id(SharedString::from(format!("gs-theme-{id}")))
        .group(SharedString::from(format!("gs-theme-{id}")))
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.))
        .cursor_pointer()
        .child(preview)
        .child(name)
        .on_click(command(
            state_entity,
            "settings.set",
            json!({ "key": "theme", "value": id }),
        ))
        .into_any_element()
}

/// A label, a preset's list, and a box under them.
fn preset_section(
    t: &Theme,
    title: &str,
    note: &str,
    dropdown: impl IntoElement,
    body: Div,
) -> Div {
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .mb(px(10.))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(note.to_owned()),
                )
                .child(dropdown),
        )
        .child(
            body.h(px(152.))
                .px(px(16.))
                .py(px(14.))
                .rounded(crate::kit::radius(10.))
                .bg(c(t.ui.bg_surface))
                .border_1()
                .border_color(c(t.ui.border)),
        )
}

/// The camera's preset and a mouse lit where its buttons move the view,
/// each button's ways said beside it (from the settings, so a change made
/// in Settings shows here too).
fn camera(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let st = &state.settings;
    let (rows, lit) = mouse_rows(&st.navigation, st.invert_zoom);
    let on = t.ui.accent.with_alpha(0.42);
    let mut layers: Vec<(&str, Rgba)> = Vec::new();
    for (b, path) in [
        (0, "welcome/mouse.left.svg"),
        (1, "welcome/mouse.middle.svg"),
        (2, "welcome/mouse.right.svg"),
    ] {
        if lit[b] {
            layers.push((path, on));
        }
    }
    layers.push(("welcome/mouse.line.svg", t.ui.text_muted));
    let mut list = div().flex_1().min_w_0().flex().flex_col().gap(px(5.));
    for (button, what) in rows {
        list = list.child(
            div()
                .flex()
                .gap(px(10.))
                .text_size(px(12.))
                .child(
                    div()
                        .w(px(50.))
                        .flex_none()
                        .text_color(c(t.ui.text_muted))
                        .child(button),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(c(t.ui.text))
                        .child(what),
                ),
        );
    }
    list = list.child(
        div()
            .mt(px(2.))
            .pt(px(4.))
            .border_t_1()
            .border_color(c(t.ui.border))
            .text_size(px(11.))
            .text_color(c(t.ui.text_muted))
            .child(
                words::navigation_every_button_can_be_changed(&orbit_words(&st.navigation))
                    .to_string(),
            ),
    );
    preset_section(
        t,
        words::CAMERA.text(),
        words::MOUSE_CONTROLS_AS_IN.text(),
        crate::settings_view::camera_dropdown(state_entity, state, "gs-camera"),
        div()
            .flex()
            .items_center()
            .gap(px(16.))
            .child(figure(&layers, 64., 96.))
            .child(list),
    )
}

/// Each button's ways of moving the view, and which buttons any uses
/// (the left, middle and right).
fn mouse_rows(nav: &Navigation, invert: bool) -> (Vec<(String, String)>, [bool; 3]) {
    let index = |b: Button| match b {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
    };
    let mut lit = [false; 3];
    let mut rows = Vec::new();
    for button in [Button::Left, Button::Middle, Button::Right] {
        let mut ways: Vec<String> = Vec::new();
        if button == Button::Left {
            ways.push(words::SELECT.text().into());
        }
        for action in Action::ALL {
            for g in nav.gestures(action) {
                if let Some((other, _)) = g.with {
                    lit[index(other)] = true;
                }
                if g.button != button {
                    continue;
                }
                lit[index(button)] = true;
                let mut w = String::new();
                let keys = g.keys.label();
                if !keys.is_empty() {
                    w.push_str(&keys);
                    w.push(' ');
                }
                match g.with {
                    Some((other, Second::Held)) => {
                        w.push_str(&words::with_name_held(&other.name()).to_string())
                    }
                    Some((other, Second::Clicked)) => {
                        w.push_str(&words::after_a_click_of_name(&other.name()).to_string())
                    }
                    None => {}
                }
                w.push_str(action.name());
                ways.push(w);
            }
        }
        if button == Button::Right {
            ways.push(if ways.is_empty() {
                words::THE_MENU.text().into()
            } else {
                words::A_CLICK_THE_MENU.text().into()
            });
        }
        if ways.is_empty() {
            ways.push(words::NOTHING.text().into());
        }
        rows.push((
            button.name().to_owned(),
            ways.join(cad_words::app::CLAUSE_SEPARATOR.text()),
        ));
    }
    let wheel = match (nav.zoom_at_pointer, invert) {
        (true, false) => words::ZOOM_AT_THE_POINTER.text(),
        (true, true) => words::ZOOM_AT_THE_POINTER_REVERSED.text(),
        (false, false) => words::ZOOM_AT_THE_VIEWS_CENTRE.text(),
        (false, true) => words::ZOOM_AT_THE_VIEWS_CENTRE_REVERSED.text(),
    };
    rows.push((words::WHEEL.text().into(), wheel.into()));
    (rows, lit)
}

/// "Turntable orbit, about the pointer".
fn orbit_words(nav: &Navigation) -> String {
    let about = match nav.pivot {
        Pivot::Pointer => words::ABOUT_THE_POINTER.text(),
        Pivot::Automatic => words::ABOUT_THE_MODEL_OR_THE_POINTER.text(),
        Pivot::Model => words::ABOUT_THE_MODEL.text(),
        Pivot::View => words::ABOUT_THE_VIEWS_CENTRE.text(),
    };
    words::name_orbit_about(&about, &nav.style.name()).to_string()
}

/// The keys' preset and a few of its keys, as the keymap has them now.
fn keys(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let mut caps = div().flex().gap(px(8.));
    let mut n = 0;
    for (command_id, context, what) in crate::key_presets::SHOWN {
        if n == 7 {
            break;
        }
        let Some(chord) = state
            .keymap
            .keys_for(command_id, Some(context))
            .into_iter()
            .next()
        else {
            continue;
        };
        n += 1;
        caps = caps.child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .min_w(px(34.))
                        .h(px(32.))
                        .px(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(7.))
                        .bg(c(t.ui.bg_elevated))
                        .border_1()
                        .border_b_2()
                        .border_color(c(t.ui.border_strong))
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(chord_label(&chord)),
                )
                .child(
                    div()
                        .max_w_full()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_muted))
                        .child(what.text()),
                ),
        );
    }
    preset_section(
        t,
        words::KEYS.text(),
        words::SHORTCUTS_AS_IN.text(),
        crate::settings_view::keys_dropdown(state_entity, state, "gs-keys"),
        div()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(12.))
            .child(caps)
            .child(
                div()
                    .pt(px(4.))
                    .border_t_1()
                    .border_color(c(t.ui.border))
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_muted))
                    .child(words::KEYS_ARE_KEPT_PER_MODE_A.text()),
            ),
    )
}

// -------------------------------------------------- page 2: standards

fn standards(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let st = &state.settings;
    let drafting = st.drafting();
    let mut cards = div().flex().gap(px(12.));
    for (d, flag, place) in [
        (
            Drafting::Iso,
            "welcome/flag-iso.line.svg",
            words::EUROPE_THE_UK_AND_MOST_OF.text(),
        ),
        (
            Drafting::Ansi,
            "welcome/flag-ansi.line.svg",
            words::THE_UNITED_STATES.text(),
        ),
        (
            Drafting::As1100,
            "welcome/flag-as1100.line.svg",
            words::AUSTRALIA_AND_NEW_ZEALAND_JAPANS_JIS.text(),
        ),
    ] {
        cards = cards.child(
            choice(t, format!("gs-std-{}", d.id()), drafting == d)
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.))
                .px(px(10.))
                .pt(px(16.))
                .pb(px(14.))
                .child(figure(&[(flag, t.ornament.engrave)], 150., 90.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(d.name()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(t.ui.text_muted))
                                .text_center()
                                .child(place),
                        ),
                )
                .on_click(command(
                    state_entity,
                    "settings.set",
                    json!({ "key": "standard", "value": d.id() }),
                )),
        );
    }
    let mut sheets = div().flex().gap(px(16.));
    for (p, name, whose, how) in [
        (
            Projection::First,
            "first",
            words::EUROPES.text(),
            words::THE_TOP_VIEW_BELOW_THE_LEFT.text(),
        ),
        (
            Projection::Third,
            "third",
            words::THE_USS_AND_AUSTRALIAS.text(),
            words::THE_TOP_VIEW_ABOVE_THE_RIGHT.text(),
        ),
    ] {
        let layer = |l: &str| format!("welcome/proj-{name}.{l}.svg");
        let (paper, edge, line, thin) =
            (layer("paper"), layer("edge"), layer("line"), layer("thin"));
        sheets = sheets.child(
            choice(t, format!("gs-proj-{name}"), st.projection == p)
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(10.))
                .child(figure(
                    &[
                        (paper.as_str(), t.drawing.paper),
                        (edge.as_str(), t.drawing.paper_edge),
                        (thin.as_str(), t.drawing.line_thin),
                        (line.as_str(), t.drawing.line),
                    ],
                    246.,
                    174.,
                ))
                .child(
                    div()
                        .px(px(2.))
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .flex()
                                .gap(px(4.))
                                .text_size(px(13.))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(t.ui.text_strong))
                                        .child(if p == Projection::First {
                                            words::FIRST_ANGLE.text()
                                        } else {
                                            words::THIRD_ANGLE.text()
                                        }),
                                )
                                .child(
                                    div()
                                        .text_color(c(t.ui.text_muted))
                                        .child(format!("· {whose}")),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(t.ui.text_muted))
                                .child(how),
                        ),
                )
                .on_click(command(
                    state_entity,
                    "settings.set",
                    json!({ "key": "projection", "value": name }),
                )),
        );
    }
    let left = div()
        .w(px(580.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(22.))
        .child(
            div()
                .child(heading(
                    t,
                    words::DRAFTING_STANDARD.text(),
                    words::SETS_THE_SHEET_PROJECTION_AND_UNITS.text(),
                ))
                .child(cards),
        )
        .child(
            div()
                .child(heading(
                    t,
                    words::PROJECTION.text(),
                    words::WHERE_A_DRAWING_PUTS_THE_VIEWS.text(),
                ))
                .child(sheets),
        );
    let right = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(22.))
        .child(sheet(state_entity, state))
        .child(units(state_entity, state));
    div()
        .flex()
        .gap(px(24.))
        .child(left)
        .child(right)
        .into_any_element()
}

/// New Drawing's first sheet: its list, and the sheet at its proportions.
fn sheet(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let p = state.settings.paper;
    let [w, h] = p.landscape();
    let size = crate::settings::paper_size(p);
    let th = 104.;
    let tw = (th * w / h) as f32;
    let th = th as f32;
    let drawn = div()
        .relative()
        .w(px(tw))
        .h(px(th))
        .flex_none()
        .bg(c(t.drawing.paper))
        .border_1()
        .border_color(c(t.drawing.paper_edge))
        .shadow(float_shadow(t, 2., 8.))
        .child(
            div()
                .absolute()
                .top(px(4.))
                .left(px(4.))
                .right(px(4.))
                .bottom(px(4.))
                .border_1()
                .border_color(c(t.drawing.line)),
        )
        .child(
            div()
                .absolute()
                .right(px(4.))
                .bottom(px(4.))
                .w(px(tw * 0.34))
                .h(px(th * 0.15))
                .border_1()
                .border_color(c(t.drawing.line)),
        );
    div()
        .child(heading(
            t,
            words::DEFAULT_SHEET.text(),
            words::WHAT_NEW_DRAWING_STARTS_ON.text(),
        ))
        .child(
            crate::settings_view::menu_button(
                state_entity,
                t,
                "gs-sheet",
                words::label_size_landscape(p.name(), &size).to_string(),
                "settings.paper_menu",
            )
            .w_full()
            .h(px(32.)),
        )
        .child(
            div()
                .mt(px(10.))
                .h(px(140.))
                .rounded(crate::kit::radius(10.))
                .bg(c(t.ui.bg_surface))
                .border_1()
                .border_color(c(t.ui.border))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(22.))
                .child(drawn)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(24.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(p.short()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(t.ui.text_muted))
                                .child(size),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(t.ui.text_muted))
                                .child(words::LANDSCAPE.text()),
                        ),
                ),
        )
}

/// The units new documents read in, and an edge dimensioned in them.
fn units(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let st = &state.settings;
    let own = st.drafting().units();
    let name = |u: LengthUnit| match u {
        LengthUnit::Mm => words::MILLIMETRES,
        LengthUnit::Cm => words::CENTIMETRES,
        LengthUnit::M => words::METRES,
        LengthUnit::In => words::INCHES,
        LengthUnit::Ft => words::FEET,
    };
    let whose = st.drafting().name();
    let note = if st.units == own {
        words::whose_s_own(name(own), &whose).to_string()
    } else {
        words::your_choice_units_whose_s_is(name(own), name(st.units), &whose).to_string()
    };
    let options: Vec<(String, Value, bool)> = LengthUnit::ALL
        .into_iter()
        .map(|u| {
            (
                u.suffix().to_owned(),
                json!({ "key": "units", "value": u.suffix() }),
                st.units == u,
            )
        })
        .collect();
    // 100 mm as the new documents will show it
    let shown = cad_core::units::Units::of(st.units).show(100.0, cad_core::units::Quantity::Length);
    let ann = t.drawing.annotation;
    let tick = || div().w(px(1.)).h(px(36.)).bg(c(ann));
    let dimension = div()
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(shown.to_string()),
        )
        .child(
            div()
                .w(px(250.))
                .flex()
                .items_start()
                .child(tick())
                .child(div().flex_1().mt(px(8.)).h(px(1.)).bg(c(ann)))
                .child(tick()),
        )
        .child(
            div()
                .w(px(250.))
                .h(px(3.))
                .rounded(px(2.))
                .bg(c(t.drawing.line)),
        );
    div()
        .child(heading(t, words::UNITS.text(), &note))
        .child(crate::settings_view::seg_flags(
            state_entity,
            t,
            "gs-units",
            options,
        ))
        .child(
            div()
                .mt(px(10.))
                .px(px(16.))
                .pt(px(10.))
                .pb(px(12.))
                .rounded(crate::kit::radius(10.))
                .bg(c(t.ui.bg_surface))
                .border_1()
                .border_color(c(t.ui.border))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .child(dimension)
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_muted))
                        .child(words::A_100_MM_EDGE_IN_YOUR.text()),
                ),
        )
}

// ---------------------------------------------------- page 3: storage

fn storage(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let imbrex = state.get_started_imbrex || state.settings.pdm.enabled;
    let set = |on: bool| {
        command(
            state_entity,
            "settings.get_started_step",
            json!({ "imbrex": on }),
        )
    };
    let title = |s: &str| {
        div()
            .text_size(px(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(t.ui.text_strong))
            .child(s.to_owned())
    };
    let words = |s: &str| {
        div()
            .max_w(px(360.))
            .text_size(px(13.))
            .text_color(c(t.ui.text))
            .text_center()
            .child(s.to_owned())
    };
    let aside = |s: &str| {
        div()
            .text_size(px(12.))
            .text_color(c(t.ui.text_muted))
            .text_center()
            .child(s.to_owned())
    };
    let card = |id: &str, chosen: bool| {
        choice(t, id.to_owned(), chosen)
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.))
            .px(px(28.))
            .pt(px(26.))
            .pb(px(24.))
    };
    let art = |el: Div| {
        div()
            .h(px(150.))
            .pt(px(18.))
            .flex()
            .items_end()
            .justify_center()
            .child(el)
    };
    let files = card("gs-files", !imbrex)
        .child(
            div()
                .absolute()
                .left(px(16.))
                .top(px(16.))
                .px(px(10.))
                .py(px(4.))
                .rounded(px(12.))
                .bg(c(t.ui.accent))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.accent_fg))
                .child(words::JUST_GETTING_STARTED_CHOOSE_THIS.text()),
        )
        .child(art(figure(
            &[
                ("welcome/folder.hatch.svg", t.ornament.engrave_hatch),
                ("welcome/folder.line.svg", t.ornament.engrave),
                ("welcome/folder.dot.svg", t.ornament.dot),
            ],
            132.,
            120.,
        )))
        .child(title(words::FILES_AND_FOLDERS.text()))
        .child(words(
            &words::parts_assemblies_and_drawings_are(
                &cad_brand::assembly_ext!(),
                &cad_brand::drawing_ext!(),
                &cad_brand::part_ext!(),
            )
            .to_string(),
        ))
        .child(aside(words::NOTHING_TO_SET_UP.text()))
        .on_click(set(false));
    let pdm_card = card("gs-imbrex", imbrex)
        .child(art(mark(t, "pdm-mark", 124., t.ornament.engrave)))
        .child(title(pdm!()))
        .child(words(words::YOUR_ORGANISATIONS_PARTS_IN_ONE_PLACE.text()))
        .child(aside(words::NEEDS_A_SERVER_YOUR_ORGANISATIONS_OR.text()))
        .on_click(set(true));
    let mut page = div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(words::WHERE_SHOULD_YOUR_WORK_BE_KEPT.text()),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(c(t.ui.text_muted))
                        .child(words::FILES_AND_FOLDERS_WORKS_AT_ONCE.text()),
                ),
        )
        .child(div().flex().gap(px(20.)).child(files).child(pdm_card));
    if state.pdm.start_failed {
        page = page.child(crate::pdm_settings_view::note(
            t,
            "error-circle",
            t.ui.error,
            crate::pdm_state::COULD_NOT_START.text(),
        ));
    }
    page.child(
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(12.))
            .rounded(crate::kit::radius(10.))
            .bg(c(t.ui.accent_bg))
            .border_1()
            .border_color(c(t.ui.accent.with_alpha(0.4)))
            .child(ic("info", 16., t.ui.text_strong))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap(px(4.))
                    .text_size(px(13.))
                    .text_color(c(t.ui.text_strong))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(words::JUST_WANT_TO_GET_STARTED.text()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(words::CHOOSE_FILES_AND_FOLDERS_YOU_CAN.text()),
                    ),
            ),
    )
    .into_any_element()
}

// ----------------------------------------------------- page 4: Imbrex

fn imbrex(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let p = &state.pdm;
    let head = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(crate::pdm_ways_views::oculus(
            t,
            36.,
            t.ornament.engrave,
            t.ornament.dot,
        ))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::CONNECT_TO_IMBREX.text()),
        );
    // connected already (Get Started shown again): said, and Start
    let body = if let Some(me) = &p.me {
        let org = p
            .org_name()
            .unwrap_or(words::YOUR_ORGANISATION.text())
            .to_owned();
        div()
            .px(px(20.))
            .py(px(18.))
            .rounded(crate::kit::radius(12.))
            .bg(c(t.ui.bg_surface))
            .border_1()
            .border_color(c(t.ui.border))
            .child(crate::pdm_settings_view::note(
                t,
                "check-circle",
                t.ui.success,
                words::signed_in_to_org_as_name(&me.user.name, &org).to_string(),
            ))
    } else {
        // the same three ways in as the Imbrex tab:
        // choosing one closes Get Started and opens that way
        div()
            .pt(px(12.))
            .pb(px(2.))
            .rounded(crate::kit::radius(12.))
            .bg(c(t.ui.bg_surface))
            .border_1()
            .border_color(c(t.ui.border_strong))
            .child(crate::pdm_ways_views::doors(state_entity, state, 104.))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(head)
        .child(body)
        .into_any_element()
}
