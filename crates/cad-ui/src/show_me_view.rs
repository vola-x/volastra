//! Show Me How's card in the view: top right, under the navigator, where
//! it never covers the tool's panel or its keys. It says what the step
//! is, or every step (Step | List), and offers Do This Step for Me, Next
//! and Close; × ends the guide. It takes no keys: every key does what it
//! does without it.
//!
//! Thin: what it says is `AppState::guide_card`'s.

use crate::app_state::AppState;
use crate::controls::{Segment, Tone, segmented};
use crate::kit::{OverView as _, c, ic};
use crate::show_me::{Card, Mark, View};
use crate::targets::Named as _;
use cad_theme::{Rgba, Theme};
use cad_words::ui::show_me_view as words;
use gpui::{
    AnyElement, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use serde_json::{Value, json};

/// The card's width.
const WIDTH: f32 = 352.;

/// The card, `top` px from the view's top and `right` from its right (clear
/// of a sketch's docks); none while no guide shows over the document
/// showing.
pub fn card(
    state: &Entity<AppState>,
    app: &AppState,
    t: &Theme,
    (top, right): (f32, f32),
    away: Option<String>,
) -> Option<AnyElement> {
    let card = app.guide_card()?;
    let mark = t.ui.show_me;
    let header = div()
        .h(crate::kit::dense(40.))
        .flex_none()
        .flex()
        .items_center()
        .gap(crate::kit::dense(9.))
        .pl(crate::kit::dense(13.))
        .pr(crate::kit::dense(7.))
        .border_b_1()
        .border_color(c(t.ui.border))
        .child(ic("compass", 16., mark))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(card.title.clone()),
        )
        .child(icon_button(
            state,
            t,
            "guide-end",
            "x",
            words::END_GUIDE.text(),
            "guide.end",
        ));
    let mut body = div()
        .id("show-me")
        .absolute()
        .right(px(right))
        .top(px(top))
        .w(crate::kit::dense(WIDTH))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .shadow(crate::kit::float_shadow(t, 10., 30.))
        .text_color(c(t.ui.text))
        // clicks and the wheel are the card's, not the view's under it
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
        .over_view()
        .child(header);
    if let Some(planning) = &card.planning {
        return Some(
            body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(11.))
                    .px(crate::kit::dense(14.))
                    .pt(crate::kit::dense(16.))
                    .pb(crate::kit::dense(18.))
                    .text_size(px(13.))
                    .text_color(c(t.ui.text_strong))
                    .child(crate::kit::spinner_or_still(
                        "show-me-planning",
                        14.,
                        mark,
                        app.hold_still(),
                    ))
                    .child(div().flex_1().min_w_0().child(planning.clone())),
            )
            .into_any_element(),
        );
    }
    body = body.child(sub_row(state, t, &card));
    match card.view {
        View::Step if card.warn.is_none() && card.done.is_none() => {
            body = body.child(step_body(t, &card));
            if let Some(what) = away {
                body = body.child(away_note(state, t, &what));
            }
        }
        View::List => body = body.child(list_body(t, &card)),
        View::Step => {}
    }
    if let Some(why) = &card.refused {
        body = body.child(said(
            t,
            "warn",
            t.ui.warning,
            &words::do_this_step_for_me_did(why.clone()).render(),
            words::DO_IT_BY_HAND_AS_THE.text(),
        ));
    }
    if let Some((text, hint)) = &card.warn {
        body = body.child(said(t, "warn", t.ui.warning, text, hint));
    }
    if let Some((text, hint)) = &card.done {
        body = body.child(said(t, "check", t.ui.success, text, hint));
    }
    Some(body.child(footer(state, t, &card)).into_any_element())
}

/// Step n of m, a dot per step, and Step | List.
fn sub_row(state: &Entity<AppState>, t: &Theme, card: &Card) -> impl IntoElement {
    let dots = div()
        .flex_1()
        .min_w_0()
        .flex()
        .gap(px(4.))
        .overflow_hidden()
        .children(card.marks.iter().map(|m| {
            div()
                .w(px(13.))
                .h(px(4.))
                .flex_none()
                .rounded(px(2.))
                .bg(c(match m {
                    Mark::Done => t.ui.success,
                    Mark::Now => t.ui.show_me,
                    Mark::Next => t.ui.border_strong,
                }))
        }));
    let st = state.clone();
    div()
        .h(crate::kit::dense(38.))
        .flex_none()
        .flex()
        .items_center()
        .gap(crate::kit::dense(10.))
        .pl(crate::kit::dense(13.))
        .pr(crate::kit::dense(9.))
        .child(
            div()
                .flex_none()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(card.step_line.clone()),
        )
        .child(dots)
        .child(
            segmented(
                "show-me-view",
                t,
                Tone::Subtle,
                vec![
                    Segment::new(View::Step, words::STEP.text()),
                    Segment::new(View::List, words::LIST.text()),
                ],
                Some(&card.view),
                move |view, _, cx| {
                    st.update(cx, |s, cx| {
                        let word = match view {
                            View::Step => "step",
                            View::List => "list",
                        };
                        s.run("guide.view", json!({ "view": word }));
                        cx.notify();
                    });
                },
            )
            .flex_none(),
        )
}

/// The step's words, and its tip.
fn step_body(t: &Theme, card: &Card) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(9.))
        .px(crate::kit::dense(14.))
        .pt(crate::kit::dense(2.))
        .pb(crate::kit::dense(14.))
        .when(card.looked, |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(6.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(t.ui.success))
                    .child(ic("check", 13., t.ui.success))
                    .child(words::DONE.text()),
            )
        })
        .child(
            div()
                .min_w_0()
                .text_size(px(14.))
                .line_height(px(21.))
                .text_color(c(t.ui.text_strong))
                .child(card.text.clone()),
        )
        .when_some(card.how.clone(), |d, how| {
            d.child(
                div()
                    .flex()
                    .items_start()
                    .gap(crate::kit::dense(8.))
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(t.ui.show_me))
                    .child(
                        div()
                            .pt(px(2.))
                            .flex_none()
                            .child(ic("arrow-right", 13., t.ui.show_me)),
                    )
                    .child(div().flex_1().min_w_0().child(how)),
            )
        })
        .when(!card.tip.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .gap(crate::kit::dense(8.))
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(c(t.ui.text_muted))
                    .child(
                        div()
                            .pt(px(1.))
                            .flex_none()
                            .child(ic("bulb", 14., t.ui.text_muted)),
                    )
                    .child(div().flex_1().min_w_0().child(card.tip.clone())),
            )
        })
}

/// Every step: those done ticked, the one now lit, the rest to come.
fn list_body(t: &Theme, card: &Card) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(crate::kit::dense(8.))
        .pb(crate::kit::dense(10.))
        .children(card.rows.iter().map(|r| {
            let (ground, edge, fg) = match r.mark {
                Mark::Done => (Some(t.ui.success), t.ui.success, t.ui.show_me_fg),
                Mark::Now => (Some(t.ui.show_me), t.ui.show_me, t.ui.show_me_fg),
                Mark::Next => (None, t.ui.border_strong, t.ui.text_muted),
            };
            let number = div()
                .size(px(18.))
                .flex_none()
                .rounded(px(9.))
                .border_1()
                .border_color(c(edge))
                .when_some(ground, |d, g| d.bg(c(g)))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.5))
                .text_color(c(fg))
                .when(r.mark == Mark::Now, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(match r.mark {
                    Mark::Done => ic("check", 11., fg).into_any_element(),
                    _ => r.n.to_string().into_any_element(),
                });
            div()
                .flex()
                .items_start()
                .gap(crate::kit::dense(10.))
                .px(crate::kit::dense(7.))
                .py(crate::kit::dense(6.))
                .rounded(crate::kit::radius(6.))
                .when(r.mark == Mark::Now, |d| d.bg(c(t.ui.show_me_bg)))
                .child(number)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .text_color(c(match r.mark {
                            Mark::Now => t.ui.text_strong,
                            _ => t.ui.text_muted,
                        }))
                        .child(r.text.clone()),
                )
        }))
}

/// What happened (off the plan, lost) or what was made, with what to do.
fn said(t: &Theme, icon: &str, colour: Rgba, text: &str, hint: &str) -> impl IntoElement {
    div()
        .flex()
        .gap(crate::kit::dense(10.))
        .px(crate::kit::dense(14.))
        .pt(crate::kit::dense(2.))
        .pb(crate::kit::dense(14.))
        .child(div().pt(px(2.)).flex_none().child(ic(icon, 16., colour)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(crate::kit::dense(6.))
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(21.))
                        .text_color(c(t.ui.text_strong))
                        .child(text.to_owned()),
                )
                .when(!hint.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .text_color(c(t.ui.text_muted))
                            .child(hint.to_owned()),
                    )
                }),
        )
}

/// Do This Step for Me, then Next or Close.
fn footer(state: &Entity<AppState>, t: &Theme, card: &Card) -> impl IntoElement {
    let mut row = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(12.))
        .pt(crate::kit::dense(10.))
        .pb(crate::kit::dense(12.))
        .border_t_1()
        .border_color(c(t.ui.border));
    let does = card
        .can_do
        .clone()
        .map(Ok)
        .or(card.do_waits.clone().map(Err));
    if let Some(does) = does {
        row = row.child(button(
            state,
            t,
            "guide-do",
            Some("play"),
            words::DO_THIS_STEP_FOR_ME.text(),
            false,
            "guide.do_step",
            does,
        ));
    }
    if let Some(tip) = &card.ask {
        row = row.child(button(
            state,
            t,
            "guide-ask",
            None,
            words::ASK_FOR_A_NEW_PLAN.text(),
            false,
            "guide.ask",
            Ok(tip.clone()),
        ));
    }
    row = row.child(div().flex_1());
    if card.back {
        row = row.child(button(
            state,
            t,
            "guide-back",
            None,
            words::BACK.text(),
            false,
            "guide.back",
            Ok(words::SHOWS_THE_STEP_BEFORE.text().into()),
        ));
    }
    if card.next {
        row = row.child(button(
            state,
            t,
            "guide-next",
            None,
            words::NEXT.text(),
            card.next_main,
            "guide.next",
            Ok(match card.next_main {
                true => words::GOES_ON_TO_THE_NEXT_STEP.text().into(),
                false => words::GOES_ON_TO_THE_NEXT_STEP_2.text().into(),
            }),
        ));
    }
    if card.close {
        row = row.child(button(
            state,
            t,
            "guide-close",
            None,
            words::CLOSE.text(),
            true,
            "guide.end",
            Ok(words::CLOSES_THE_GUIDE.text().into()),
        ));
    }
    row
}

/// A card's button: its tooltip says what it does, or greyed, why it waits.
#[allow(clippy::too_many_arguments)]
fn button(
    state: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    icon: Option<&'static str>,
    label: &'static str,
    primary: bool,
    command: &'static str,
    tip: Result<String, String>,
) -> impl IntoElement {
    let fg = match primary {
        true => t.ui.accent_fg,
        false => t.ui.text_strong,
    };
    let theme = t.clone();
    let waits = tip.is_err();
    // gpui builds a tooltip once and keeps it while the pointer stays: an id
    // of its words, so Do This Step for Me clicked says the next step's
    let words = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        tip.hash(&mut h);
        h.finish() as usize
    };
    let mut b = div()
        .id(gpui::ElementId::from((id, words)))
        .h(crate::kit::dense(28.))
        .px(crate::kit::dense(11.))
        .flex()
        .flex_none()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .text_size(px(12.))
        .text_color(c(fg))
        .when_some(icon, |d, i| d.child(ic(i, 13., fg)))
        .child(label)
        .tooltip(move |_, cx| match &tip {
            Ok(does) => crate::kit::Tooltip::view(does.clone(), None, &theme, cx),
            Err(why) => crate::kit::Tooltip::why(label, None, Some(why.clone()), &theme, cx),
        });
    b = match primary {
        true => b.bg(c(t.ui.accent)).font_weight(FontWeight::MEDIUM),
        false => b.border_1().border_color(c(t.ui.border_strong)),
    };
    if waits {
        return b.opacity(0.4).named(move || format!("guide/{label}"));
    }
    b.cursor_pointer()
        .hover(|s| s.opacity(0.9))
        .on_click(crate::kit::command(state, command, Value::Null))
        .named(move || format!("guide/{label}"))
}

/// A small icon button in the card's header.
fn icon_button(
    state: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    command: &'static str,
) -> impl IntoElement {
    let theme = t.clone();
    div()
        .id(id)
        .size(crate::kit::dense(26.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(6.))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic(icon, 13., t.ui.text_muted))
        .tooltip(move |_, cx| crate::kit::Tooltip::view(label, None, &theme, cx))
        .on_click(crate::kit::command(state, command, Value::Null))
        .named(move || format!("guide/{label}"))
}

/// `el` ringed in the guide's colour, pulsing, with the step's number on
/// the ring and its words beside it (`Ring`); `radius` is the control's
/// own corner. Drawn over everything, so a bar or a pane that clips its
/// controls does not cut it; `id` is unique where it shows.
pub fn ringed(
    el: impl IntoElement,
    app: &AppState,
    ring: &crate::show_me::Ring,
    radius: f32,
    id: &str,
) -> gpui::Div {
    use gpui::{Animation, AnimationExt as _};
    let t = &app.theme;
    let mark = t.ui.show_me;
    let outline = move |o: f32| {
        div()
            .absolute()
            .top(px(-o))
            .left(px(-o))
            .right(px(-o))
            .bottom(px(-o))
            .rounded(px(radius + o))
            .border_2()
            .border_color(c(mark))
    };
    // the ring breathing out from 3 px to 6 and back
    let pulse = match app.hold_still() {
        true => outline(4.).into_any_element(),
        false => outline(3.)
            .with_animation(
                gpui::ElementId::Name(format!("{id}-pulse").into()),
                Animation::new(std::time::Duration::from_millis(1400)).repeat(),
                move |d, k| {
                    let w = 0.5 - 0.5 * (k * std::f32::consts::TAU).cos();
                    let o = 3. + 3. * w;
                    d.top(px(-o))
                        .left(px(-o))
                        .right(px(-o))
                        .bottom(px(-o))
                        .rounded(px(radius + o))
                        .opacity(1. - 0.35 * w)
                },
            )
            .into_any_element(),
    };
    let badge = ring.n.map(|n| {
        div()
            .absolute()
            .top(px(-12.))
            .left(px(-12.))
            .size(px(18.))
            .rounded(px(9.))
            .bg(c(mark))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(t.ui.show_me_fg))
            .child(n.to_string())
    });
    let words = ring.words.as_ref().map(|(text, side)| {
        use crate::kit::TextFit as _;
        let pill = div()
            .flex_none()
            .px(px(8.))
            .py(px(3.))
            .rounded(px(6.))
            .bg(c(mark))
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(c(t.ui.show_me_fg))
            .grows_to_text()
            .child(text.clone());
        match side {
            crate::show_me::Side::Below => div()
                .absolute()
                .top_full()
                .mt(px(10.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(pill),
            crate::show_me::Side::Right => div()
                .absolute()
                .left_full()
                .ml(px(12.))
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .child(pill),
        }
    });
    let over = div()
        .absolute()
        .inset_0()
        .child(pulse)
        .children(badge)
        .children(words);
    div()
        .relative()
        .flex_none()
        .child(el)
        .child(gpui::deferred(over).priority(5))
}

/// What the step says to click is out of view: Show It turns the view to
/// it.
fn away_note(state: &Entity<AppState>, t: &Theme, what: &str) -> impl IntoElement {
    let theme = t.clone();
    div()
        .mx(crate::kit::dense(14.))
        .mb(crate::kit::dense(14.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .pl(crate::kit::dense(10.))
        .pr(crate::kit::dense(8.))
        .py(crate::kit::dense(7.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.show_me_bg))
        .text_size(px(12.))
        .text_color(c(t.ui.text_strong))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(words::what_is_out_of_view(&what).to_string()),
        )
        .child(
            div()
                .id("guide-show-it")
                .flex_none()
                .h(crate::kit::dense(24.))
                .px(crate::kit::dense(10.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(6.))
                .bg(c(t.ui.show_me))
                .text_color(c(t.ui.show_me_fg))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(|s| s.opacity(0.9))
                .child(words::SHOW_IT.text())
                .tooltip(move |_, cx| {
                    crate::kit::Tooltip::view(words::TURNS_THE_VIEW_TO_IT.text(), None, &theme, cx)
                })
                .on_click(crate::kit::command(state, "guide.show_target", Value::Null))
                .named(|| "guide/Show It".into()),
        )
}

/// Where what the step says to click is in a view `w` by `h`: the box its
/// lit picks make on screen, or, out of view, the way to it from the
/// middle.
pub enum Spot {
    In {
        right: f32,
        top: f32,
        bottom: f32,
    },
    /// At the view's edge, `arrow` pointing the way to it.
    Away {
        x: f32,
        y: f32,
        arrow: &'static str,
    },
}

pub fn spot(app: &AppState, w: f32, h: f32) -> Option<Spot> {
    let d = app.active()?;
    if d.guide_refs.is_empty() {
        return None;
    }
    let (lo, hi) = d.guide_bounds?;
    let (wf, hf) = (f64::from(w), f64::from(h));
    let corners: Vec<Option<(f64, f64)>> = (0..8)
        .map(|k| {
            let p = glam::DVec3::new(
                if k & 1 == 0 { lo.x } else { hi.x },
                if k & 2 == 0 { lo.y } else { hi.y },
                if k & 4 == 0 { lo.z } else { hi.z },
            );
            d.camera.project(p, wf, hf)
        })
        .collect();
    let all: Option<Vec<(f64, f64)>> = corners.into_iter().collect();
    if let Some(all) = all {
        let (x0, x1) = all
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
        let (y0, y1) = all
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
        let seen = x1 > 0. && x0 < wf && y1 > 0. && y0 < hf;
        if seen {
            return Some(Spot::In {
                right: x1.min(wf) as f32,
                top: y0.max(0.) as f32,
                bottom: y1.min(hf) as f32,
            });
        }
    }
    // the way from the middle to it, at the view's edge
    let mid = (lo + hi) * 0.5;
    let (x, y) = d
        .camera
        .project(mid, wf, hf)
        .map_or((wf / 2., 0.), |(x, y)| (x, y));
    let (cx, cy) = (wf / 2., hf / 2.);
    let (dx, dy) = (x - cx, y - cy);
    // as far out as the view's edge, less room for the pill, the arrow
    // the way to it in eighths of a turn (the screen's y grows down)
    let kx = (wf / 2. - 80.).max(0.) / dx.abs().max(1e-9);
    let ky = (hf / 2. - 30.).max(0.) / dy.abs().max(1e-9);
    let eighth = ((dy.atan2(dx) / std::f64::consts::FRAC_PI_4).round() as i64).rem_euclid(8);
    let arrow = ["→", "↘", "↓", "↙", "←", "↖", "↑", "↗"][eighth as usize];
    let k = kx.min(ky).min(1.);
    Some(Spot::Away {
        x: (cx + dx * k) as f32,
        y: (cy + dy * k) as f32,
        arrow,
    })
}

/// What the card calls what is out of view: the step's label, or "It".
pub fn away_label(app: &AppState, spot: &Option<Spot>) -> Option<String> {
    let Some(Spot::Away { .. }) = spot else {
        return None;
    };
    Some(
        app.guide_label()
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| words::IT.text().to_owned()),
    )
}

/// The label beside what the step says to click, or the arrow at the view's
/// edge the way to it.
pub fn label(app: &AppState, t: &Theme, spot: &Option<Spot>) -> Option<AnyElement> {
    use crate::kit::TextFit as _;
    let said = app.guide_label()?;
    let pill = |text: String| {
        div()
            .px(px(9.))
            .py(px(4.))
            .rounded(px(7.))
            .bg(c(t.ui.show_me))
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(c(t.ui.show_me_fg))
            .grows_to_text()
            .child(text)
    };
    match spot.as_ref()? {
        Spot::In { right, top, bottom } => {
            if said.is_empty() {
                return None;
            }
            Some(
                div()
                    .absolute()
                    .left(px(right + 14.))
                    .top(px((top + bottom) / 2. - 12.))
                    .child(pill(said.clone()))
                    .into_any_element(),
            )
        }
        Spot::Away { x, y, arrow } => {
            let what = match said.is_empty() {
                true => words::OUT_OF_VIEW.text().to_owned(),
                false => said.clone(),
            };
            Some(
                div()
                    .absolute()
                    .left(px(x - 60.))
                    .top(px(y - 12.))
                    .child(pill(format!("{arrow} {what}")))
                    .into_any_element(),
            )
        }
    }
}

/// Where to click on the outline, in order: numbered rings at each
/// point, in a view `w` by `h`.
pub fn outline_clicks(app: &AppState, t: &Theme, w: f32, h: f32) -> Vec<AnyElement> {
    let Some(d) = app.active() else {
        return vec![];
    };
    let Some(o) = d.guide_outline.as_ref() else {
        return vec![];
    };
    o.clicks
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let (x, y) = d.camera.project(*p, f64::from(w), f64::from(h))?;
            Some(
                div()
                    .absolute()
                    .left(px(x as f32 - 9.))
                    .top(px(y as f32 - 9.))
                    .size(px(18.))
                    .rounded(px(9.))
                    .border_2()
                    .border_color(c(t.ui.show_me))
                    .bg(c(t.ui.bg_elevated.with_alpha(0.85)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.show_me))
                    .child((i + 1).to_string())
                    .into_any_element(),
            )
        })
        .collect()
}
