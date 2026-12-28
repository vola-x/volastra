//! The right-click menu (`menus` says what is in it): a floating panel at
//! the pointer, rows with an icon, a label and the command's key, a check
//! on the one of several that is on, a chevron where a submenu opens
//! beside the row on hover, separators between groups. A click outside, or Esc, closes it; a row runs its
//! command and closes it. Laid over the whole window, above everything.
//!
//! A level is as wide as its widest row, measured (macOS's menus): never
//! narrower than [`WIDTH`], and past [`WIDEST`] a label ends in "…" rather
//! than leaving the panel (a bookmark's long name ran out of a fixed 220
//! px).

use crate::app_state::AppState;
use crate::kit::{c, float_shadow, ic, key_hint};
use crate::menus::{MenuEntry, MenuItem, OpenMenu};
use crate::targets::Named as _;
use gpui::{
    AnyElement, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, anchored, deferred, div, point, px,
};

const WIDTH: f32 = 220.;
/// The widest a level grows to.
const WIDEST: f32 = 420.;
const ROW: f32 = 28.;
const PAD: f32 = 4.;
const SEPARATOR: f32 = 9.;

/// The open menu over the window, or nothing.
pub fn render(
    state_entity: &Entity<AppState>,
    state: &AppState,
    window: &gpui::Window,
) -> Option<AnyElement> {
    crate::kit::menu_open(state.menu.is_some());
    let menu = state.menu.as_ref()?.as_allowed(state);
    let menu = menu.as_ref();
    let close = state_entity.clone();
    let close_right = state_entity.clone();
    // A click anywhere else closes it (and does nothing else), and the
    // component's reference popover it came out of when outside that too.
    let at = |ev: &gpui::MouseDownEvent| Some((f32::from(ev.position.x), f32::from(ev.position.y)));
    let mut layer = div()
        .id("context-menu-layer")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
            close.update(cx, |s, cx| {
                s.close_menu();
                s.pdm_menu_closed(at(ev));
                cx.notify();
            });
        })
        .on_mouse_down(gpui::MouseButton::Right, move |ev, _, cx| {
            close_right.update(cx, |s, cx| {
                s.close_menu();
                s.pdm_menu_closed(at(ev));
                cx.notify();
            });
        });
    // Each open level beside the row that opened it.
    let (mut x, mut y) = menu.at;
    let mut level = 0;
    while let Some(entries) = menu.level(level) {
        let width = width_of(window, state, entries);
        layer = layer.child(
            anchored()
                .position(point(px(x), px(y)))
                .snap_to_window_with_margin(px(8.))
                .child(panel(state_entity, state, menu, level, entries, width)),
        );
        let Some(&open) = menu.path.get(level) else {
            break;
        };
        x += width - 4.;
        y += crate::kit::dense_f(PAD) + offset_of(entries, open) - crate::kit::dense_f(PAD);
        level += 1;
    }
    Some(
        deferred(layer.region(|| "menu/away".into()))
            .priority(10)
            .into_any_element(),
    )
}

/// How wide a level is: its widest row as laid out (icon, label, key,
/// check, chevron, the paddings), between [`WIDTH`] and [`WIDEST`].
fn width_of(window: &gpui::Window, state: &AppState, entries: &[MenuEntry]) -> f32 {
    let d = crate::kit::dense_f;
    let measure = |text: &str, font: gpui::Font, size: f32| {
        let run = gpui::TextRun {
            len: text.len(),
            font,
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
            letter_spacing: None,
        };
        f32::from(
            window
                .text_system()
                .shape_line(text.to_owned().into(), px(size), &[run])
                .width(),
        )
    };
    let widest = entries
        .iter()
        .filter_map(|e| match e {
            MenuEntry::Item(i) => Some(i),
            MenuEntry::Separator => None,
        })
        .map(|i| {
            let mut w =
                d(8.) + 15. + d(8.) + measure(&i.label, crate::assets::ui_font(), 13.) + d(8.);
            if let Some(keys) = keys_of(state, i) {
                // a submenu's says what it holds now, in words
                w += d(8.)
                    + if i.children.is_empty() {
                        measure(&keys, gpui::font(crate::assets::MONO), 11.)
                    } else {
                        measure(&keys, crate::assets::ui_font(), 12.)
                    };
            }
            if i.checked {
                w += d(8.) + 13.;
            }
            if !i.children.is_empty() {
                w += d(8.) + 12.;
            }
            w
        })
        .fold(0., f32::max);
    // the panel's padding and border either side; a pixel to spare
    (widest + 2. * d(PAD) + 2. + 1.)
        .clamp(d(WIDTH), d(WIDEST))
        .ceil()
}

/// How far down its panel row `index` starts.
fn offset_of(entries: &[MenuEntry], index: usize) -> f32 {
    entries
        .iter()
        .take(index)
        .map(|e| match e {
            MenuEntry::Item(_) => crate::kit::dense_f(ROW),
            MenuEntry::Separator => crate::kit::dense_f(SEPARATOR),
        })
        .sum()
}

/// A row's key, from the keymap where keys go now.
fn keys_of(state: &AppState, item: &MenuItem) -> Option<String> {
    item.keys
        .clone()
        .or_else(|| item.key_for.and_then(|id| state.key_label(id)))
}

fn panel(
    state_entity: &Entity<AppState>,
    state: &AppState,
    menu: &OpenMenu,
    level: usize,
    entries: &[MenuEntry],
    width: f32,
) -> impl IntoElement {
    let t = &state.theme;
    let mut panel = div()
        .id(("context-menu", level))
        .w(px(width))
        .p(crate::kit::dense(PAD))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 8., 24.))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation());
    for (index, entry) in entries.iter().enumerate() {
        let item = match entry {
            MenuEntry::Separator => {
                panel = panel.child(
                    div()
                        .h(crate::kit::dense(SEPARATOR))
                        .flex()
                        .items_center()
                        .px(crate::kit::dense(6.))
                        .child(div().h(crate::kit::dense(1.)).w_full().bg(c(t.ui.border))),
                );
                continue;
            }
            MenuEntry::Item(item) => item,
        };
        let open = menu.path.get(level) == Some(&index);
        let color = if !item.enabled {
            t.ui.text_faint
        } else if item.danger {
            t.ui.error
        } else {
            t.ui.text
        };
        let icon_color = if item.danger {
            t.ui.error
        } else {
            t.ui.text_muted
        };
        let mut row = div()
            .id(("context-menu-row", level * 1000 + index))
            .h(crate::kit::dense(ROW))
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .px(crate::kit::dense(8.))
            .rounded(crate::kit::radius(5.))
            .text_size(px(13.))
            .text_color(c(color))
            .child(match item.icon {
                Some(icon) => ic(icon, 15., icon_color).into_any_element(),
                None => div().w(crate::kit::dense(15.)).into_any_element(),
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(item.label.clone()),
            );
        // what a row does, behind a (?) whose tooltip says it: no pop-up,
        // the menu its only place
        if item.enabled
            && let Some(what) = item.note.clone()
        {
            let (title, theme) = (item.label.clone(), t.clone());
            row = row.child(
                div()
                    .id(("context-menu-help", level * 1000 + index))
                    .flex_none()
                    .size(crate::kit::dense(17.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(c(t.ui.text_muted))
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(c(t.ui.text))
                    .child("?")
                    .tooltip(move |_, cx| {
                        crate::kit::Tooltip::why(
                            title.clone(),
                            None,
                            Some(what.clone()),
                            &theme,
                            cx,
                        )
                    })
                    .named(|| "menu/help".to_owned()),
            );
        }
        if let Some(keys) = keys_of(state, item) {
            // a submenu's text in the hint's place is what it holds now (a
            // component's Display State ›), in words, not
            // a key
            row = row.child(if item.children.is_empty() {
                key_hint(keys, t.ui.text_faint, 11.).into_any_element()
            } else {
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_faint))
                    .child(keys)
                    .into_any_element()
            });
        }
        if item.checked {
            row = row.child(ic("check", 13., t.ui.accent));
        }
        if !item.children.is_empty() {
            row = row.child(ic("chevron-right", 12., t.ui.text_faint));
        }
        if open {
            row = row.bg(c(t.ui.bg_hover));
        }
        if item.enabled {
            let hover = state_entity.clone();
            let click = state_entity.clone();
            let bg = if item.danger {
                t.ui.error_bg
            } else {
                t.ui.bg_hover
            };
            row = row
                .hover(move |s| s.bg(c(bg)))
                .on_hover(move |hovering: &bool, _, cx| {
                    if *hovering {
                        hover.update(cx, |s, cx| {
                            if s.menu_hover(level, index) {
                                cx.notify();
                            }
                        });
                    }
                })
                .on_click(move |_, _, cx| {
                    click.update(cx, |s, cx| {
                        s.menu_click(level, index);
                        cx.notify();
                    });
                });
        }
        // a greyed row says why it waits
        if !item.enabled
            && let Some(why) = item.note.clone()
        {
            let (title, theme) = (item.label.clone(), t.clone());
            row = row.tooltip(move |_, cx| {
                crate::kit::Tooltip::why(title.clone(), None, Some(why.clone()), &theme, cx)
            });
        }
        let name = format!("menu/{}", item.label);
        panel = panel.child(row.named(|| name));
    }
    panel.region(move || format!("menu/{level}"))
}
