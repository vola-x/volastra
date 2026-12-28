//! Choose Theme…: a slim list of
//! the themes under the title bar, as VS Code's. The palette closes and
//! this opens in its place; ↑ ↓ move, round from the last to the first, and
//! the window takes the lit theme at once, typing filters, Enter keeps it (saved as Settings' theme), and Esc
//! or a click outside puts back the theme it opened on. Settings ›
//! Appearance keeps its theme cards. The state is here (GPUI-free); the
//! overlay below draws it.

use crate::app_state::AppState;
use crate::kit::{c, float_shadow, ic};
use cad_theme::Variant;
use cad_theme::omarchy::{self, Omarchy};
use cad_words::ui::theme_picker as words;
use gpui::{
    Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};

/// The open list.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemePicker {
    /// What is typed: it filters the list by name.
    pub query: crate::text_field::TextField,
    /// The lit row, in [`rows`]' order: the theme showing.
    pub selected: usize,
    /// The theme showing when the list opened: every close but Enter's
    /// shows it again.
    pub before: String,
}

/// The themes the list shows for `query`, dark ones first, each by id with
/// its name: Omarchy's first where Omarchy is installed,
/// then in the bundled order within each group.
pub fn rows(omarchy: Option<&Omarchy>, query: &str) -> Vec<(&'static str, String, Variant)> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<(&'static str, String, Variant)> = omarchy
        .map(|o| {
            (
                omarchy::ID,
                words::omarchy_name(&o.name).to_string(),
                o.theme.variant,
            )
        })
        .into_iter()
        .chain(
            crate::settings_view::themes()
                .iter()
                .map(|(id, t)| (id.as_str(), crate::settings_view::theme_name(id), t.variant)),
        )
        .filter(|(id, name, _)| q.is_empty() || name.to_lowercase().contains(&q) || id.contains(&q))
        .collect();
    // a stable sort: the bundled order kept within dark and light
    out.sort_by_key(|(_, _, v)| *v != Variant::Dark);
    out
}

impl AppState {
    /// Opens the list over everything, the theme showing lit; the palette
    /// that asked for it closes.
    pub fn open_theme_picker(&mut self) {
        self.palette = None;
        let before = self.theme_id.clone();
        let selected = rows(self.omarchy.current.as_ref(), "")
            .iter()
            .position(|(id, ..)| *id == before)
            .unwrap_or(0);
        self.theme_picker = Some(ThemePicker {
            query: Default::default(),
            selected,
            before,
        });
    }

    /// Closes the list: `keep` saves the lit theme as Settings' (Enter, a
    /// click on a row), else the theme it opened on shows again.
    pub fn close_theme_picker(&mut self, keep: bool) {
        let Some(p) = self.theme_picker.take() else {
            return;
        };
        if keep {
            if let Some((id, ..)) =
                rows(self.omarchy.current.as_ref(), &p.query.text).get(p.selected)
            {
                self.run(
                    "settings.set",
                    serde_json::json!({ "key": "theme", "value": id }),
                );
            }
        } else if self.theme_id != p.before {
            let _ = self.set_theme(&p.before);
        }
    }

    /// Shows the lit theme, without saving it.
    fn preview_theme(&mut self) {
        let Some(p) = &self.theme_picker else { return };
        let Some(id) = rows(self.omarchy.current.as_ref(), &p.query.text)
            .get(p.selected)
            .map(|(id, ..)| *id)
        else {
            return;
        };
        if self.theme_id != id {
            let _ = self.set_theme(id);
        }
    }

    /// A key while the list is open: it takes every key, ⌘ ones by the
    /// overlays' rule (⌘K or Choose Theme's key again closes it).
    pub fn theme_picker_key(&mut self, key: &str, ch: Option<char>, chord: &str) -> bool {
        let m = crate::text_field::KeyMods::from_chord(chord);
        let Some(p) = &mut self.theme_picker else {
            return false;
        };
        let count = rows(self.omarchy.current.as_ref(), &p.query.text).len();
        match key {
            "escape" => self.close_theme_picker(false),
            "enter" => self.close_theme_picker(true),
            // round from the last to the first and back, as VS Code's list
            "up" if count > 0 => {
                p.selected = (p.selected + count - 1) % count;
                self.preview_theme();
            }
            "down" if count > 0 => {
                p.selected = (p.selected + 1) % count;
                self.preview_theme();
            }
            "up" | "down" => {}
            _ => {
                let before = p.query.text.clone();
                let used = p.query.key(key, ch, m);
                if p.query.text != before {
                    p.selected = 0;
                    self.preview_theme();
                }
                if !used && m.cmd {
                    return self.overlay_cmd_key(chord, &["window.palette", "window.theme"], |s| {
                        s.close_theme_picker(false)
                    });
                }
            }
        }
        true
    }
}

/// The list's overlay, where the palette was.
pub fn render(state_entity: &Entity<AppState>, state: &AppState) -> Option<impl IntoElement> {
    let p = state.theme_picker.as_ref()?;
    let t = &state.theme;
    let all = rows(state.omarchy.current.as_ref(), &p.query.text);
    let selected = p.selected.min(all.len().saturating_sub(1));
    let mut list = div().flex().flex_col().p(crate::kit::dense(4.));
    let mut group: Option<Variant> = None;
    for (i, (id, name, variant)) in all.iter().enumerate() {
        // "Dark themes" and "Light themes", as VS Code's list
        if group != Some(*variant) {
            group = Some(*variant);
            list = list.child(
                crate::kit::heading(
                    t,
                    match variant {
                        Variant::Dark => words::DARK_THEMES.text(),
                        Variant::Light => words::LIGHT_THEMES.text(),
                    },
                )
                .h(crate::kit::dense(26.))
                .px(crate::kit::dense(10.))
                .flex()
                .items_center(),
            );
        }
        let on = i == selected;
        let theme = crate::settings_view::theme_choices(state)
            .into_iter()
            .find(|(k, ..)| k == id)
            .map(|(.., th)| th);
        let swatch = |rgba: cad_theme::Rgba| {
            div()
                .size(crate::kit::dense(12.))
                .rounded_full()
                .border_1()
                .border_color(c(t.ui.border_strong))
                .bg(c(rgba))
        };
        let swatches = theme.map(|th| {
            div()
                .flex_none()
                .flex()
                .gap(crate::kit::dense(3.))
                .child(swatch(th.ui.bg_window))
                .child(swatch(th.ui.accent))
                .child(swatch(th.ui.text))
                .child(swatch(th.cad.sketch_under_constrained))
        });
        let st = state_entity.clone();
        let pick = i;
        list = list.child(
            div()
                .id(("theme-row", i))
                .h(crate::kit::dense(32.))
                .px(crate::kit::dense(10.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(10.))
                .rounded(crate::kit::radius(6.))
                .text_size(px(13.))
                .cursor_pointer()
                .when_lit(on, t)
                .children(swatches)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text_strong))
                        .child(name.clone()),
                )
                // the theme it opened on, kept by Esc
                .children((*id == p.before).then(|| ic("check", 13., t.ui.text_muted)))
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        if let Some(p) = &mut s.theme_picker {
                            p.selected = pick;
                        }
                        s.close_theme_picker(true);
                        cx.notify();
                    })
                }),
        );
    }
    if all.is_empty() {
        list = list.child(
            div()
                .h(crate::kit::dense(40.))
                .px(crate::kit::dense(10.))
                .flex()
                .items_center()
                .text_size(px(12.5))
                .text_color(c(t.ui.text_faint))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(words::no_theme_is_called_text(&p.query.text).to_string()),
                ),
        );
    }
    let close = state_entity.clone();
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .pt(crate::kit::dense(40.))
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                close.update(cx, |s, cx| {
                    s.close_theme_picker(false);
                    cx.notify();
                })
            })
            .child(
                // as tall as its rows, up to the palette's height
                div()
                    .w(crate::kit::dense(420.))
                    .max_h(crate::kit::dense(460.))
                    .flex()
                    .flex_col()
                    .rounded(crate::kit::radius(12.))
                    .bg(c(t.ui.bg_elevated))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(float_shadow(t, 12., 40.))
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .h(crate::kit::dense(44.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(crate::kit::dense(10.))
                            .px(crate::kit::dense(14.))
                            .border_b_1()
                            .border_color(c(t.ui.border))
                            .child(ic("search", 16., t.ui.text_muted))
                            .child({
                                // a press puts the caret where it lands, a
                                // drag selects (field_mouse)
                                let mouse = crate::field_mouse::Mouse::new(
                                    state_entity,
                                    &p.query.text,
                                    crate::assets::SANS,
                                    14.,
                                    crate::field_mouse::buf(|s| {
                                        s.theme_picker.as_mut().map(|p| &mut p.query)
                                    }),
                                    |_| {},
                                );
                                let field = div()
                                    .id("theme-query")
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .text_size(px(14.))
                                    .text_color(c(t.ui.text_strong))
                                    .cursor_text()
                                    .child(mouse.wrap(crate::settings_view::typed(t, &p.query)))
                                    .children(p.query.text.is_empty().then(|| {
                                        div()
                                            .ml(crate::kit::dense(4.))
                                            .text_color(c(t.ui.text_faint))
                                            .child(words::CHOOSE_A_THEME.text())
                                    }));
                                mouse.on(field)
                            })
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(c(t.ui.text_faint))
                                    .child(words::TO_TRY_TO_KEEP.text()),
                            ),
                    )
                    .child(div().flex_1().min_h_0().child(list)),
            ),
    )
}

trait LitExt {
    fn when_lit(self, on: bool, t: &cad_theme::Theme) -> Self;
}

impl LitExt for gpui::Stateful<gpui::Div> {
    /// The lit row as the palette's, the rest lit on hover only: hovering
    /// does not try a theme, the keys do.
    fn when_lit(self, on: bool, t: &cad_theme::Theme) -> Self {
        if on {
            self.bg(c(t.ui.accent_bg))
        } else {
            let hover = c(t.ui.bg_hover);
            self.hover(move |s| s.bg(hover))
        }
    }
}
