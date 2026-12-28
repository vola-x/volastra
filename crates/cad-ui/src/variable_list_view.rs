//! The variables' list as drawn (`variable_list`): the drawing's `{{`
//! list's look, each name in the accent's monospace with what it comes to
//! and its comment, the row ↓ lit, every row clickable, scrolling past
//! eight. The window draws it once, over everything, under the box of the
//! field typed in (above it where there is no room below), which each
//! such field's view records with [`probe`].

use crate::app_state::AppState;
use crate::assets::MONO;
use crate::kit::{c, dense_f, float_shadow};
use crate::variable_list::{self, Row};
use cad_theme::Rgba;
use gpui::{
    AnyElement, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, Styled,
    anchored, deferred, div, point, px,
};

const ROW: f32 = 26.;
const PAD: f32 = 4.;
const TALLEST: f32 = 212.;
const NARROWEST: f32 = 220.;
const WIDEST: f32 = 440.;
/// Between the field and the list.
const GAP: f32 = 3.;

fn window_id(window: &gpui::Window) -> u64 {
    window.window_handle().window_id().as_u64()
}

fn bounds_of(b: gpui::Bounds<gpui::Pixels>) -> [f32; 4] {
    [
        f32::from(b.origin.x),
        f32::from(b.origin.y),
        f32::from(b.size.width),
        f32::from(b.size.height),
    ]
}

/// Records where a field being typed in is drawn, for the list to go
/// under: an empty layer over its box. Every field that takes variables
/// has one while it is typed in.
pub fn probe() -> AnyElement {
    gpui::canvas(
        |b, window, _| {
            if variable_list::field_drawn(window_id(window), bounds_of(b)) {
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// The list over the window, or nothing.
pub fn render(
    state_entity: &Entity<AppState>,
    state: &AppState,
    window: &gpui::Window,
) -> Option<AnyElement> {
    // every frame counts, list or none: a box is the frame before's
    let field = variable_list::frame(window_id(window));
    let (rows, on) = state.variable_list();
    if rows.is_empty() {
        return None;
    }
    let [x, y, w, h] = field?;
    let t = &state.theme;
    let width = width_of(window, &rows).max(w);
    let height = (rows.len() as f32 * dense_f(ROW) + 2. * dense_f(PAD) + 2.).min(dense_f(TALLEST));
    // under the field; over it where the window ends first
    let below = y + h + GAP;
    let room = f32::from(window.viewport_size().height) - 8.;
    let top = if below + height > room && y - GAP - height >= 8. {
        y - GAP - height
    } else {
        below
    };
    let (list, scroll) = crate::controls::scroll_y("variable-list");
    if let Some(i) = on {
        let row_top = dense_f(PAD) + i as f32 * dense_f(ROW);
        crate::controls::reveal(&scroll, row_top, row_top + dense_f(ROW));
    }
    let mut list = list
        .w(px(width))
        .max_h(crate::kit::dense(TALLEST))
        .p(crate::kit::dense(PAD))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 18.))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    for (i, row) in rows.iter().enumerate() {
        let st = state_entity.clone();
        list = list.child(
            div()
                .id(("variable-row", i))
                .flex()
                .items_center()
                .gap(crate::kit::dense(10.))
                .px(crate::kit::dense(8.))
                .h(crate::kit::dense(ROW))
                .flex_none()
                .rounded(crate::kit::radius(5.))
                .bg(c(if on == Some(i) {
                    t.ui.accent_bg
                } else {
                    Rgba::default()
                }))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .text_size(px(12.))
                .font_family(crate::assets::SANS)
                .child(
                    div()
                        .flex_none()
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .text_color(c(t.ui.accent))
                        .child(row.name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(c(t.ui.text))
                        .child(row.value.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(row.note.clone()),
                )
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    st.update(cx, |s, cx| {
                        s.variable_list_pick(i);
                        cx.notify();
                    })
                }),
        );
    }
    // where it is, for a press on it (outside the pane that scrolls: a
    // layer over the pane's padding too would be more than it shows, and
    // the pane would scroll by it)
    let list = crate::controls::with_thumb(list, scroll, false, t).child(
        gpui::canvas(
            |b, _, _| variable_list::list_drawn(bounds_of(b)),
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    );
    Some(
        deferred(
            anchored()
                .position(point(px(x), px(top)))
                .snap_to_window_with_margin(px(8.))
                .child(list),
        )
        .priority(9)
        .into_any_element(),
    )
}

/// How wide the list is: its widest row as laid out (the name, what it
/// comes to, its comment, the gaps and paddings), between [`NARROWEST`]
/// and [`WIDEST`], past which a comment ends in "…".
fn width_of(window: &gpui::Window, rows: &[Row]) -> f32 {
    let measure = |text: &str, font: gpui::Font, size: f32| {
        if text.is_empty() {
            return 0.;
        }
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
    let gap = dense_f(10.);
    let widest = rows
        .iter()
        .map(|r| {
            let note = measure(&r.note, gpui::font(crate::assets::SANS), 11.);
            measure(&r.name, gpui::font(MONO), 11.5)
                + gap
                + measure(&r.value, gpui::font(crate::assets::SANS), 12.)
                + if note > 0. { gap + note } else { 0. }
        })
        .fold(0., f32::max);
    (widest + 2. * dense_f(8.) + 2. * dense_f(PAD) + 4.).clamp(NARROWEST, WIDEST)
}
