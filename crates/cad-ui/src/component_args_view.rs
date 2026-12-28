//! A component's arguments in a popover beside its pill: the Arguments panel's rows for the set the
//! component uses, what it comes to, why it fails where it does, and Defaults. A click outside
//! closes it, as Esc does. What it shows is `app_component_args`'s.

use cad_words::ui::component_args_view as words;
use gpui::prelude::*;
use gpui::{AnyElement, Entity, MouseButton, anchored, deferred, div, point, px};
use serde_json::json;

use crate::app_algo_args::{rows_of, values_of};
use crate::app_component_args::set_of;
use crate::app_state::AppState;
use crate::arguments_panel::{ArgsOf, LABEL, frame, row};
use crate::kit::{TextFit, c, command, dense, float_shadow};
use crate::part_state::PartField;
use crate::targets::Named as _;

/// The popover's width.
const WIDTH: f32 = 340.;

/// The popover, open: over the whole window, a click outside closing it.
pub fn popover(st: &Entity<AppState>, s: &AppState) -> Option<AnyElement> {
    let open = s.component_args.as_ref()?;
    let d = s.active().filter(|d| d.id == open.doc)?;
    let a = d.state.assembly.as_ref()?;
    let comp = a.component(&open.component)?;
    let set = set_of(d, &open.component)?;
    let t = &s.theme;
    let of = ArgsOf::Component(open.component.clone());
    d.pane.tab_order.begin(of.form());
    let typing = d.pane.typing.as_ref().and_then(|e| match &e.target {
        PartField::ComponentArgument(c, name) if *c == open.component => {
            Some((name.as_str(), &e.buf))
        }
        _ => None,
    });
    let mut body = div()
        .id("component-args")
        .w(dense(WIDTH))
        .max_h(px(520.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .py(dense(6.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 8., 24.))
        .text_size(px(12.5))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    // its name and its part, then Defaults
    let off = !values_of(&set.declared, &set.values, None, None).is_empty();
    let theme = t.clone();
    body = body.child(
        div()
            .flex()
            .items_center()
            .gap(dense(8.))
            .px(dense(14.))
            .pb(dense(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(c(t.ui.text_strong))
                            .child(comp.display_name()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_faint))
                            .child(words::arguments_of_label(&comp.part.label).to_string()),
                    ),
            )
            .child(crate::kit::unless_refused(
                "component-args-defaults",
                "assembly.reset_arguments",
                crate::controls::small_button(
                    "component-args-defaults",
                    t,
                    words::DEFAULTS.text(),
                    off,
                )
                .when(off, |b| {
                    b.on_click(command(
                        st,
                        "assembly.reset_arguments",
                        json!({ "component": open.component.0 }),
                    ))
                })
                .tooltip(move |_, cx| {
                    crate::kit::Tooltip::view(
                        if off {
                            words::EVERY_ARGUMENT_BACK_TO_ITS_DEFAULT.text()
                        } else {
                            words::EVERY_ARGUMENT_IS_ITS_DEFAULT.text()
                        },
                        None,
                        &theme,
                        cx,
                    )
                })
                .grows_to_text(),
                t,
            )),
    );
    for r in &rows_of(&set.declared, &set.values, d.units) {
        let typed = typing.filter(|(name, _)| *name == r.name).map(|(_, b)| b);
        body = body.child(row(st, s, t, r, typed, false, &of));
        // a click on one that follows a variable varying by configuration:
        // where it is changed
        if typed.is_none()
            && open.refused.as_deref() == Some(r.name.as_str())
            && let Some(e) = crate::app_component_args::expression_of(d, &open.component, &r.name)
        {
            body = body.child(
                div()
                    .ml(dense(LABEL + 20.))
                    .mr(dense(12.))
                    .mb(dense(4.))
                    .min_w_0()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(
                        crate::value_field::refused_note(&e, s.variables())
                            .render()
                            .into_owned(),
                    ),
            );
        }
        if typed.is_some()
            && let Some(why) = d.pane.argument_error.clone()
        {
            body = body.child(
                div()
                    .ml(dense(LABEL + 20.))
                    .mr(dense(12.))
                    .mb(dense(4.))
                    .min_w_0()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.error))
                    .child(crate::kit::Said::said(&why)),
            );
        }
    }
    // what the set comes to: one BOM line for every use of it
    let number: AnyElement = match &set.part_number {
        Some(n) => div()
            .min_w_0()
            .truncate()
            .font_family(crate::assets::MONO)
            .text_size(px(12.))
            .text_color(c(t.ui.text_strong))
            .child(n.clone())
            .into_any_element(),
        None => div()
            .text_color(c(t.ui.error))
            .child(words::NOT_GIVEN.text())
            .into_any_element(),
    };
    body = body.child(
        frame(t, words::PART_NUMBER.text(), number)
            .mt(dense(4.))
            .pt(dense(6.))
            .border_t_1()
            .border_color(c(t.ui.border)),
    );
    if let Some(desc) = &set.description {
        body = body.child(frame(
            t,
            words::DESCRIPTION.text(),
            div()
                .min_w_0()
                .truncate()
                .text_color(c(t.ui.text))
                .child(desc.clone())
                .into_any_element(),
        ));
    }
    // the set fails: where and why, and that it shows as it last built
    if let Some(f) = &set.failed {
        let at = f
            .line
            .map(|l| words::fails_at_line_l(&l).to_string())
            .unwrap_or_default();
        body = body.child(
            div()
                .mx(dense(14.))
                .mt(dense(6.))
                .min_w_0()
                .text_size(px(11.5))
                .text_color(c(t.ui.error))
                .child(words::at_trim_end_it_shows_as(&at, &f.message.trim_end()).to_string()),
        );
    }
    let st2 = st.clone();
    let layer = div()
        .id("component-args-layer")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            st2.update(cx, |s, cx| {
                s.run("assembly.arguments", json!({ "close": true }));
                cx.notify();
            })
        })
        .child(
            anchored()
                .position(point(px(open.at.0 + 8.), px(open.at.1 + 12.)))
                .snap_to_window_with_margin(px(8.))
                .child(body),
        )
        .named(|| "component-args/away".into());
    // under the variable list (9) as a field in it is typed, and under a
    // menu opened from it (10)
    Some(deferred(layer).priority(8).into_any_element())
}

/// Esc in the popover: closes it, unless a field is typed in, which Esc
/// takes back first.
pub fn escape(s: &mut AppState) -> bool {
    if s.component_args.is_none() {
        return false;
    }
    let typed = s.active().is_some_and(|d| {
        d.pane
            .typing
            .as_ref()
            .is_some_and(|e| matches!(e.target, PartField::ComponentArgument(..)))
    });
    if typed {
        return false;
    }
    s.component_args = None;
    true
}
