//! The Outliner's Display states section (Details and G's right half): a
//! heading that folds, with + for a new state from what shows; a row per
//! state, its radio lit on the one showing, ★ on the default (☆ on a
//! hovered row makes it the default); the state showing counting what Hide
//! and Show changed on top of it, with Revert and Update under it. A click
//! shows a state, a double-click renames it, a right-click offers its menu
//! (`menus::display_state_row`).
//!
//! Self-contained, so the docks can move it into a panel
//! of its own: [`section`] is the whole of it, and [`heading`] is the
//! Outliner's heading for its Bodies too.

use crate::app_state::AppState;
use crate::drawing_panels::{TreeRow, tree_row};
use crate::kit::{Tooltip, c, command, ic};
use crate::part_state::PartField;
use cad_core::display_states::StateId;
use cad_theme::Theme;
use cad_words::ui::display_states_view as words;
use gpui::{
    AnyElement, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::{Value, json};

/// A section's heading in the Outliner: its chevron and title fold it,
/// its count after, and an action at its end (+).
pub(crate) fn heading(
    state_entity: &Entity<AppState>,
    t: &Theme,
    key: &str,
    title: &'static str,
    count: usize,
    folded: bool,
    fold_args: Value,
    action: Option<(&'static str, &'static str, &'static str)>,
) -> AnyElement {
    let fold_label = if folded {
        words::unfold_title(title)
    } else {
        words::fold_title(title)
    };
    let theme = t.clone();
    let toggle = div()
        .id(gpui::SharedString::from(format!("{key}-fold")))
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .child(ic(
            if folded {
                "chevron-right"
            } else {
                "chevron-down"
            },
            10.,
            t.ui.text_faint,
        ))
        .child(crate::kit::heading(t, title))
        .child(
            div()
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(count.to_string()),
        )
        .on_click(command(state_entity, "display_state.fold", fold_args))
        .tooltip(move |_, cx| Tooltip::view(fold_label.to_string(), None, &theme, cx));
    let mut row = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(crate::kit::dense(4.))
        .h(crate::kit::dense(30.))
        .mx(crate::kit::dense(4.))
        .pl(crate::kit::dense(6.))
        .pr(crate::kit::dense(4.))
        .child(toggle);
    if let Some((icon, tip, cmd)) = action {
        let theme = t.clone();
        let button = div()
            .id(gpui::SharedString::from(format!("{key}-action")))
            .flex_none()
            .size(crate::kit::dense(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(5.))
            .hover(|s| s.bg(c(theme.ui.bg_hover)))
            .child(ic(icon, 14., t.ui.text_muted))
            .on_click(command(state_entity, cmd, Value::Null))
            .tooltip({
                let theme = t.clone();
                move |_, cx| Tooltip::view(tip, None, &theme, cx)
            });
        row = row.child(crate::kit::unless_refused(
            format!("{key}-action"),
            cmd,
            button,
            t,
        ));
    }
    row.into_any_element()
}

/// The line between the Outliner's sections.
pub(crate) fn rule(t: &Theme) -> AnyElement {
    div()
        .flex_none()
        .h(px(1.))
        .mx(crate::kit::dense(12.))
        .my(crate::kit::dense(6.))
        .bg(c(t.ui.border))
        .into_any_element()
}

/// The state showing's radio, lit, or another's.
pub(crate) fn radio(t: &Theme, on: bool) -> AnyElement {
    let r = div()
        .flex_none()
        .size(crate::kit::dense(12.))
        .rounded_full();
    if on {
        r.border_4().border_color(c(t.ui.accent))
    } else {
        r.border_1().border_color(c(t.ui.text_faint))
    }
    .into_any_element()
}

/// The dot on what differs from the state showing (G's right half).
pub(crate) fn change_dot(t: &Theme, id: String, tip: String) -> AnyElement {
    let theme = t.clone();
    div()
        .id(gpui::SharedString::from(id))
        .flex_none()
        .size(crate::kit::dense(14.))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(crate::kit::dense(7.))
                .rounded_full()
                .bg(c(t.ui.warning)),
        )
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .into_any_element()
}

/// Revert and Update under the state showing.
fn act_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: String,
    text: String,
    tip: &'static str,
    cmd: &'static str,
    primary: bool,
) -> AnyElement {
    let theme = t.clone();
    let (bg, fg) = if primary {
        (t.ui.accent, t.ui.accent_fg)
    } else {
        (t.ui.bg_elevated, t.ui.text)
    };
    let key = id.clone();
    let el = div()
        .id(gpui::SharedString::from(id))
        .flex_none()
        .h(crate::kit::dense(22.))
        .px(crate::kit::dense(10.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(6.))
        .bg(c(bg))
        .hover(|s| s.opacity(0.88))
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(c(fg))
        .child(text)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(command(state_entity, cmd, Value::Null))
        .tooltip(move |_, cx| Tooltip::view(tip, None, &theme, cx));
    crate::kit::unless_refused(key, cmd, el, t).into_any_element()
}

/// The whole section: its heading, then (unfolded) its rows.
pub fn section(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return div().into_any_element();
    };
    let folded = d.pane.states_folded;
    let mut out = div().flex_none().flex().flex_col().child(heading(
        state_entity,
        t,
        "ds",
        words::DISPLAY_STATES.text(),
        d.display.states.len(),
        folded,
        json!({ "section": "states" }),
        Some((
            "plus",
            words::NEW_DISPLAY_STATE_WHAT_SHOWS_NOW.text(),
            "display_state.new",
        )),
    ));
    if folded {
        return out.into_any_element();
    }
    let showing = d.state_showing().id;
    let changed = d.state_changes();
    let pane_w = state.panel_w.get();
    for s in &d.display.states {
        let id = s.id;
        let on = id == showing;
        let key = format!("ds-{id}");
        let mut r = TreeRow::new(key.clone(), 0, radio(t, on), s.name.clone());
        r.pane_w = pane_w;
        r.renaming = d
            .pane
            .typing
            .as_ref()
            .filter(|e| e.target == PartField::StateName(id))
            .map(|e| e.buf.clone());
        if r.renaming.is_some() {
            r.probe = Some(crate::part_panels::edit_probe(d));
            r.rename_buf = Some(crate::field_mouse::part_buf());
        }
        if on && changed > 0 {
            r.suffix.push(change_dot(
                t,
                format!("{key}-chg"),
                words::what_shows_differs_from_name_update(&s.name).to_string(),
            ));
            r.pinned.push(
                div()
                    .flex_none()
                    .pr(crate::kit::dense(4.))
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_muted))
                    .child(crate::app_state::display_states::changes(changed))
                    .into_any_element(),
            );
        }
        if d.display.is_default(id) {
            let theme = t.clone();
            r.suffix.push(
                div()
                    .id(gpui::SharedString::from(format!("{key}-default")))
                    .flex_none()
                    .size(crate::kit::dense(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(ic("star-fill", 13., t.ui.text_muted))
                    .tooltip(move |_, cx| {
                        Tooltip::view(
                            words::THE_DEFAULT_THUMBNAILS_AND_WHAT_A.text(),
                            None,
                            &theme,
                            cx,
                        )
                    })
                    .into_any_element(),
            );
        } else {
            let theme = t.clone();
            let star = div()
                .id(gpui::SharedString::from(format!("{key}-make-default")))
                .flex_none()
                .size(crate::kit::dense(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(4.))
                .hover(|st| st.bg(c(theme.ui.bg_elevated)))
                .child(ic("star", 13., t.ui.text_muted))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(command(
                    state_entity,
                    "display_state.make_default",
                    json!({ "state": id }),
                ))
                .tooltip({
                    let theme = t.clone();
                    move |_, cx| Tooltip::view(words::MAKE_THE_DEFAULT.text(), None, &theme, cx)
                });
            r.actions = vec![
                crate::kit::unless_refused(
                    format!("{key}-make-default"),
                    "display_state.make_default",
                    star,
                    t,
                )
                .into_any_element(),
            ];
            r.actions_w = 22.0;
        }
        out = out.child(state_row(state_entity, t, r, id));
        if on && changed > 0 {
            out = out.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(6.))
                    .pl(crate::kit::dense(42.))
                    .pr(crate::kit::dense(8.))
                    .pt(crate::kit::dense(2.))
                    .pb(crate::kit::dense(6.))
                    .child(act_button(
                        state_entity,
                        t,
                        format!("{key}-revert"),
                        words::REVERT.text().into(),
                        words::SHOW_THE_STATE_AS_IT_IS.text(),
                        "display_state.revert",
                        false,
                    ))
                    .child(act_button(
                        state_entity,
                        t,
                        format!("{key}-update"),
                        words::update_name(&s.name).to_string(),
                        words::KEEP_WHAT_SHOWS_NOW_IN_THIS.text(),
                        "display_state.update",
                        true,
                    )),
            );
        }
    }
    out.pb(crate::kit::dense(4.)).into_any_element()
}

/// A state's row: a click shows it, a double-click renames it, a
/// right-click opens its menu.
fn state_row(state_entity: &Entity<AppState>, t: &Theme, r: TreeRow, id: StateId) -> AnyElement {
    let st = state_entity.clone();
    let menu = state_entity.clone();
    tree_row(state_entity, t, r)
        .on_click(move |ev, _, cx| {
            st.update(cx, |s, cx| {
                s.commit_typing();
                if ev.click_count() >= 2 {
                    s.run("display_state.rename", json!({ "state": id }));
                } else {
                    s.run("display_state.show", json!({ "state": id }));
                }
                cx.notify();
            })
        })
        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            menu.update(cx, |s, cx| {
                s.open_state_menu(id, at);
                cx.notify();
            });
        })
        .into_any_element()
}
