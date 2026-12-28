//! A refusal drawn: the popover that says why, beside the control that
//! asked, its arrow pointing at it; the control's warning look. Where it
//! stands is `extension_refusal`'s; theme tokens only, the warning tones.

use crate::app_state::AppState;
use crate::extension_refusal::Place;
use crate::kit::{c, float_shadow, ic};
use cad_extension::protocol::Refusal;
use cad_theme::Theme;
use cad_words::ui::extension_refusal_views as words;
use gpui::{
    Anchor, AnyElement, App, Div, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, PathBuilder, StatefulInteractiveElement, Styled, Window, anchored, canvas,
    deferred, div, point, px, relative,
};
use serde_json::Value;

/// The popover's width.
pub const WIDTH: f32 = 340.;
/// From the control's edge to the popover's.
const GAP: f32 = 22.;
/// How far the arrow stands out of the popover.
const ARROW: f32 = 9.;

/// Which side of the control the popover goes: right of what is at the
/// view's left (the settings, the tree), left of the right pane's, under
/// the bar's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Right,
    Left,
    Below,
}

impl Side {
    pub fn of(place: Place) -> Self {
        match place {
            Place::Settings | Place::Tree => Side::Right,
            Place::Pane => Side::Left,
            Place::Bar => Side::Below,
        }
    }
}

fn stop(_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// The popover: the warning sign and the title, its ×, the reason, and
/// What to do on the darker ground when there is something to do; an
/// arrow at `arrow`'s edge when it stands by a control. The arrow is the
/// card's sibling, after it: a box paints its border over its children
/// (`gpui::Style::paint`), and the arrow must cover the border where they
/// meet.
pub fn card(state_entity: &Entity<AppState>, t: &Theme, r: &Refusal, arrow: Option<Side>) -> Div {
    let st = state_entity.clone();
    let close = div()
        .id("ext-refusal-close")
        .flex_none()
        .size(crate::kit::dense(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(6.))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic("x", 12., t.ui.text_muted))
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                s.run("extension.dismiss", Value::Null);
                cx.notify();
            })
        });
    let head = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .child(ic("alert", 16., t.ui.warning))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(r.title.clone()),
        )
        .child(close);
    let mut el = div()
        .id("ext-refusal")
        .relative()
        .w(crate::kit::dense(WIDTH))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(10.))
        .pt(crate::kit::dense(12.))
        .pr(crate::kit::dense(12.))
        .pb(crate::kit::dense(12.))
        .pl(crate::kit::dense(14.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.warning))
        .shadow(float_shadow(t, 6., 20.))
        .text_size(px(13.))
        .line_height(px(19.))
        .text_color(c(t.ui.text))
        .on_mouse_down(MouseButton::Left, stop)
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
        .child(head)
        .child(div().child(r.reason.clone()));
    if let Some(todo) = &r.todo {
        el = el.child(
            div()
                .flex()
                .flex_col()
                .gap(crate::kit::dense(3.))
                .py(crate::kit::dense(9.))
                .px(crate::kit::dense(12.))
                .rounded(crate::kit::radius(8.))
                .bg(c(t.ui.bg_surface))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_muted))
                        .child(words::WHAT_TO_DO.text()),
                )
                .child(div().text_color(c(t.ui.text_strong)).child(todo.clone())),
        );
    }
    let mut out = div().relative().child(el);
    if let Some(side) = arrow {
        out = out.child(arrow_el(t, side));
    }
    out
}

/// The arrow at the popover's edge pointing at the control: the popover's
/// ground over its border where they meet, the two outer sides in the
/// warning colour.
fn arrow_el(t: &Theme, side: Side) -> AnyElement {
    let fill = c(t.ui.bg_elevated);
    let line = c(t.ui.warning);
    let (long, short) = (2. * ARROW, ARROW + 1.);
    let holder = match side {
        Side::Right => div()
            .absolute()
            .left(px(-ARROW))
            .top(relative(0.5))
            .mt(px(-ARROW))
            .w(px(short))
            .h(px(long)),
        Side::Left => div()
            .absolute()
            .right(px(-ARROW))
            .top(relative(0.5))
            .mt(px(-ARROW))
            .w(px(short))
            .h(px(long)),
        Side::Below => div()
            .absolute()
            .top(px(-ARROW))
            .left(relative(0.5))
            .ml(px(-ARROW))
            .w(px(long))
            .h(px(short)),
    };
    holder
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                    // tip, then the two ends of the base (inside the border)
                    let (tip, a, b) = match side {
                        Side::Right => (
                            (x + 0.5, y + h / 2.),
                            (x + w, y + 0.5),
                            (x + w, y + h - 0.5),
                        ),
                        Side::Left => ((x + w - 0.5, y + h / 2.), (x, y + 0.5), (x, y + h - 0.5)),
                        Side::Below => (
                            (x + w / 2., y + 0.5),
                            (x + 0.5, y + h),
                            (x + w - 0.5, y + h),
                        ),
                    };
                    let p = |(x, y): (f32, f32)| point(px(x), px(y));
                    let mut f = PathBuilder::fill();
                    f.move_to(p(tip));
                    f.line_to(p(a));
                    f.line_to(p(b));
                    f.close();
                    if let Ok(path) = f.build() {
                        window.paint_path(path, fill);
                    }
                    let mut s = PathBuilder::stroke(px(1.));
                    s.move_to(p(a));
                    s.line_to(p(tip));
                    s.line_to(p(b));
                    if let Ok(path) = s.build() {
                        window.paint_path(path, line);
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}

/// The popover standing by the element it is a child of (which must be
/// `relative`): drawn over everything, `GAP` from its `side` edge, centred
/// on it, kept inside the window.
pub fn beside(side: Side, card: impl IntoElement + 'static) -> AnyElement {
    let (holder, anchor, offset) = match side {
        Side::Right => (
            div().absolute().right_0().top(relative(0.5)),
            Anchor::LeftCenter,
            point(px(GAP), px(0.)),
        ),
        Side::Left => (
            div().absolute().left_0().top(relative(0.5)),
            Anchor::RightCenter,
            point(px(-GAP), px(0.)),
        ),
        Side::Below => (
            div().absolute().bottom_0().left(relative(0.5)),
            Anchor::TopCenter,
            point(px(0.), px(GAP - 6.)),
        ),
    };
    holder
        .child(deferred(
            anchored()
                .anchor(anchor)
                .offset(offset)
                .snap_to_window_with_margin(px(8.))
                .child(card),
        ))
        .into_any_element()
}

/// A small square button (a row's Play or Run) turned to its warning
/// look: the warning border and tint, the warning sign for its icon.
pub fn warn_small<E: Styled + ParentElement>(el: E, t: &Theme) -> E {
    el.border_color(c(t.ui.warning))
        .bg(c(t.ui.warning_bg))
        .child(ic("alert", 13., t.ui.warning))
}
