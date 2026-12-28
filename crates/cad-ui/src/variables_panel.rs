//! The Variables tab of the part's left pane: the part's variables as rows,
//! and what the part knows of itself for drawings' `{{name}}`. A row is the
//! name, a mark where it varies by configuration, then what was typed
//! (`=width/2`, coloured when it names others) and what it comes to; its
//! description, where it has one, small under the name. A click selects it, a
//! double-click types a new value, and a right-click has the rest
//! (`menus::variable_row`); its tooltip says what uses it. `+` makes one, its
//! name typed first, Tab on to its value. State and commands:
//! `part_variables.rs`. The model's properties are a panel of their own
//! (`properties_panel.rs`).

use crate::app_state::AppState;
use crate::drawing_panels::{small_icon, typed_text};
use crate::kit::{TextFit as _, Tooltip, c};
use crate::part_state::PartField;
use crate::part_variables::{VariableRow, rows};
use crate::targets::Named as _;
use cad_theme::Theme;
use cad_words::ui::variables_panel as words;
use gpui::{
    AnyElement, Div, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::json;

/// A section's heading: `kit::heading`, sentence case.
pub(crate) fn heading(t: &Theme, text: &'static str) -> Div {
    crate::kit::heading(t, text).flex_1()
}

/// Where the field being typed in is drawn, so a click in it is not a
/// click away (`PartPane::in_edit_box`).
pub(crate) fn probe(state: &AppState) -> Option<AnyElement> {
    let cell = state.active()?.pane.edit_box.clone();
    Some(
        gpui::canvas(
            move |b, _, _| {
                cell.set(Some([
                    f32::from(b.origin.x),
                    f32::from(b.origin.y),
                    f32::from(b.size.width),
                    f32::from(b.size.height),
                ]))
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element(),
    )
}

/// A field being typed in a row: its text and caret, framed; a press puts
/// the caret where it lands, a drag selects (`field_mouse`).
pub(crate) fn field(
    state_entity: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    buf: &crate::text_field::TextField,
    mono: bool,
) -> gpui::Stateful<Div> {
    let error = state
        .active()
        .is_some_and(|d| d.pane.variable_error.is_some());
    let mut f = div()
        .relative()
        .flex_1()
        .min_w_0()
        .h(crate::kit::dense(22.))
        .px(crate::kit::dense(5.))
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(crate::kit::radius(4.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if error { t.ui.error } else { t.ui.accent }))
        .text_color(c(t.ui.text_strong))
        .children(probe(state))
        .child(crate::variable_list_view::probe());
    let (family, size) = if mono {
        (crate::assets::MONO, 12.)
    } else {
        (crate::assets::SANS, 12.5)
    };
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        &buf.shown(),
        family,
        size,
        crate::field_mouse::part_buf(),
        |_| {},
    );
    // an expression's names coloured, where the field takes variables
    let takes = state
        .active()
        .and_then(|d| d.pane.typing.as_ref())
        .is_some_and(|e| crate::variable_list::own(&e.target).is_some());
    f = f.child(mouse.wrap(if takes {
        crate::expression_view::typed(t, buf, state.variables())
    } else {
        typed_text(t, buf)
    }));
    mouse.on(f.id("var-field"))
}

/// A row's or the heading's small icon: `small_icon`, or while the
/// variables cannot change (`variables_wait`), greyed, saying why in its
/// tooltip and doing nothing.
#[allow(clippy::too_many_arguments)]
pub(crate) fn icon_or_wait(
    state_entity: &Entity<AppState>,
    state: &AppState,
    id: String,
    icon: &'static str,
    size: f32,
    tip: String,
    cmd: &'static str,
    args: serde_json::Value,
    danger: bool,
) -> AnyElement {
    let t = &state.theme;
    // a document that cannot be changed here says so first
    let wait = crate::kit::refused(cmd).map(String::from).or_else(|| {
        state
            .active()
            .and_then(crate::part_variables::variables_wait)
            .map(|why| why.text().into())
    });
    let Some(why) = wait else {
        return small_icon(state_entity, t, id, icon, size, tip, cmd, args, danger);
    };
    let theme = t.clone();
    let keys = state.key_label(cmd);
    div()
        .id(gpui::SharedString::from(id))
        .size(px(size + 8.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(5.))
        .child(
            gpui::svg()
                .path(crate::assets::icon(icon))
                .size(px(size * crate::kit::icon_size().factor()))
                .flex_none()
                .text_color(c(t.ui.text_faint)),
        )
        .tooltip(move |_, cx| {
            Tooltip::why(tip.clone(), keys.clone(), Some(why.clone()), &theme, cx)
        })
        .into_any_element()
}

/// An empty list's button, the heading's + as words (New Variable, Add
/// Property): `controls::small_button` under the list's hint, greyed and
/// saying why while the variables cannot change, as `icon_or_wait` is.
pub(crate) fn empty_button(
    state_entity: &Entity<AppState>,
    state: &AppState,
    id: &'static str,
    label: &'static str,
    cmd: &'static str,
    args: serde_json::Value,
) -> Div {
    let t = &state.theme;
    // a document that cannot be changed here says so first
    let wait = crate::kit::refused(cmd).map(String::from).or_else(|| {
        state
            .active()
            .and_then(crate::part_variables::variables_wait)
            .map(|why| why.text().into())
    });
    let button = crate::controls::small_button(id, t, label, wait.is_none());
    let button = match wait {
        None => button.on_click(crate::kit::command(state_entity, cmd, args)),
        Some(why) => {
            let theme = t.clone();
            let keys = state.key_label(cmd);
            button.tooltip(move |_, cx| {
                Tooltip::why(label, keys.clone(), Some(why.clone()), &theme, cx)
            })
        }
    };
    div()
        .flex()
        .px(crate::kit::dense(10.))
        .pb(crate::kit::dense(6.))
        .child(button)
}

pub(crate) fn error_line(t: &Theme, text: impl Into<gpui::SharedString>) -> Div {
    div()
        .mx(crate::kit::dense(8.))
        .mb(crate::kit::dense(4.))
        .px(crate::kit::dense(8.))
        .py(crate::kit::dense(4.))
        .rounded(crate::kit::radius(5.))
        .bg(c(t.ui.error_bg))
        .text_size(px(11.5))
        .line_height(px(15.))
        .text_color(c(t.ui.error))
        .child(text.into())
}

/// The variables' values and descriptions, for Tab (`tab_order`).
const FORM: &str = "variables";

pub fn pane(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return div().into_any_element();
    };
    d.pane.tab_order.begin(FORM);
    let typing = d.pane.typing.as_ref();
    let mut list = div().flex().flex_col().pb(crate::kit::dense(8.));
    list = list.child(
        div()
            .flex()
            .items_center()
            .h(crate::kit::dense(28.))
            .pl(crate::kit::dense(8.))
            .pr(crate::kit::dense(2.))
            .child(heading(t, words::VARIABLES.text()))
            .child(icon_or_wait(
                state_entity,
                state,
                "var-new".into(),
                "plus",
                15.,
                words::NEW_VARIABLE.text().into(),
                "variable.new",
                json!(null),
                false,
            )),
    );
    let all = rows(d);
    let new_row = typing.filter(|e| matches!(e.target, PartField::NewVariable(_)));
    if all.is_empty() && new_row.is_none() {
        list = list
            .child(
                div()
                    .px(crate::kit::dense(10.))
                    .py(crate::kit::dense(6.))
                    .text_size(px(11.5))
                    .line_height(px(16.))
                    .text_color(c(t.ui.text_faint))
                    .child(words::NAMED_VALUES_FOR_DIMENSIONS_AND_FEATURES.text()),
            )
            .child(empty_button(
                state_entity,
                state,
                "var-new-empty",
                words::NEW_VARIABLE.text(),
                "variable.new",
                json!(null),
            ));
    }
    for r in &all {
        list = list.child(variable_row(state_entity, state, r));
    }
    if let Some(e) = new_row {
        list = list.child(new_variable_row(state_entity, state, t, e));
        if let Some(why) = d.pane.variable_error.clone() {
            list = list.child(error_line(t, crate::kit::Said::said(&why)));
        }
    }
    let (pane, scroll) = crate::controls::scroll_y("part-variables-scroll");
    crate::controls::with_thumb(pane.flex_1().min_h_0().child(list), scroll, true, t)
        .into_any_element()
}

/// The name left, marked where it varies, over its description; what was typed
/// and what it comes to right.
fn variable_row(state_entity: &Entity<AppState>, state: &AppState, r: &VariableRow) -> AnyElement {
    let t = &state.theme;
    let d = state.active();
    let typing = d.and_then(|d| d.pane.typing.as_ref());
    let naming = typing.filter(|e| e.target == PartField::VariableName(r.name.clone()));
    let valuing = typing.filter(|e| e.target == PartField::VariableValue(r.name.clone()));
    let describing = typing.filter(|e| e.target == PartField::VariableComment(r.name.clone()));
    if let Some(d) = d {
        // one that varies is changed in the table alone
        if !r.varies {
            d.pane.tab_order.add(
                FORM,
                PartField::VariableValue(r.name.clone()),
                "variable.edit",
                json!({ "name": r.name, "field": "value" }),
            );
        }
        if describing.is_some() || !r.comment.is_empty() {
            d.pane.tab_order.add(
                FORM,
                PartField::VariableComment(r.name.clone()),
                "variable.edit",
                json!({ "name": r.name, "field": "comment" }),
            );
        }
    }
    let name_cell: AnyElement = match naming {
        Some(e) => field(state_entity, state, t, &e.buf, false).into_any_element(),
        None => div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(crate::kit::dense(6.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .text_color(c(if r.error.is_some() {
                        t.ui.error
                    } else {
                        t.ui.text_strong
                    }))
                    .child(r.name.clone()),
            )
            .children(
                r.varies
                    .then(|| crate::kit::ic("dock-configurations", 12., t.ui.accent)),
            )
            .into_any_element(),
    };
    let value_cell: AnyElement = match valuing {
        Some(e) => div()
            .flex_none()
            .w(crate::kit::dense(130.))
            .flex()
            .child(field(state_entity, state, t, &e.buf, true))
            .into_any_element(),
        None => {
            let mut cell = div()
                .flex_none()
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .font_family(crate::assets::MONO)
                .text_size(px(12.));
            if r.bound && !r.varies {
                // a long expression ends in …, the value after it whole
                cell = cell.child(
                    div()
                        .max_w(crate::kit::dense(120.))
                        .text_color(c(t.ui.text))
                        .truncate()
                        .child(crate::expression_view::shown(
                            t,
                            &r.expression,
                            state.variables(),
                        )),
                );
            }
            cell.child(
                div()
                    .text_color(c(if r.bound || r.varies {
                        t.ui.text_muted
                    } else {
                        t.ui.text
                    }))
                    .grows_to_text()
                    .child(r.value.clone()),
            )
            .into_any_element()
        }
    };
    let description: Option<AnyElement> = match describing {
        Some(e) => Some(
            div()
                .flex()
                .pb(crate::kit::dense(4.))
                .child(field(state_entity, state, t, &e.buf, false))
                .into_any_element(),
        ),
        None => (!r.comment.is_empty()).then(|| {
            div()
                .pb(crate::kit::dense(5.))
                .mt(px(-3.))
                .text_size(px(10.5))
                .line_height(px(14.))
                .text_color(c(t.ui.text_muted))
                .child(r.comment.clone())
                .into_any_element()
        }),
    };
    let used = if r.used_by.is_empty() {
        words::NOT_USED_YET.text().to_owned()
    } else {
        words::used_by_join(&r.used_by.join(cad_words::app::LIST_SEPARATOR.text())).to_string()
    };
    let varies = r.varies.then(|| {
        let showing = d
            .and_then(|d| d.configuration_showing())
            .map(|c| c.name.clone())
            .unwrap_or_default();
        words::name_varies_and_is_value(&r.name, &showing, &r.value).to_string()
    });
    let theme = t.clone();
    let st = state_entity.clone();
    let menu = state_entity.clone();
    let (name, menu_name) = (r.name.clone(), r.name.clone());
    let opens_table = r.varies;
    let mut row = div()
        .id(gpui::SharedString::from(format!("var-{}", r.name)))
        .flex()
        .flex_col()
        .mx(crate::kit::dense(4.))
        .px(crate::kit::dense(6.))
        .rounded(crate::kit::radius(5.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .h(crate::kit::dense(28.))
                .child(name_cell)
                .child(value_cell),
        )
        .children(description)
        // one click selects, and opens the table at one that varies, the one
        // place its values change; two type a new value
        .on_click(move |ev, _, cx| {
            st.update(cx, |s, cx| {
                if ev.click_count() >= 2 && !opens_table {
                    s.run("variable.edit", json!({ "name": name, "field": "value" }));
                } else {
                    s.run("variable.select", json!({ "name": name }));
                    if opens_table {
                        s.run("configuration.table", json!({ "variable": name }));
                    }
                }
                cx.notify();
            })
        })
        .on_mouse_down(gpui::MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            menu.update(cx, |s, cx| {
                s.open_variable_menu(&menu_name, at);
                cx.notify();
            })
        });
    let typed_here = naming.or(valuing).or(describing).is_some();
    // nothing over a field being typed in, or over the menu
    if !typed_here && state.menu.is_none() {
        row =
            row.tooltip(move |_, cx| Tooltip::why(used.clone(), None, varies.clone(), &theme, cx));
    }
    row = if r.selected {
        row.bg(c(t.ui.bg_selected))
    } else {
        row.hover(|s| s.bg(c(t.ui.bg_hover)))
    };
    let mut out = div().flex().flex_col().child(row.region({
        let key = format!("variables/{}", r.name);
        move || key
    }));
    if typed_here && let Some(why) = d.and_then(|d| d.pane.variable_error.clone()) {
        out = out.child(error_line(t, crate::kit::Said::said(&why)));
    } else if let Some(why) = &r.error {
        // a variable with no value says why under it, selected or not
        // (a division by one now 0 showed only "—")
        out = out.child(error_line(t, why.to_string()));
    }
    out.into_any_element()
}

/// A variable being made: its name, then its value, typed in place.
fn new_variable_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    e: &crate::part_state::PartEdit,
) -> AnyElement {
    let (name, value): (AnyElement, AnyElement) = match &e.target {
        PartField::NewVariable(Some(name)) => (
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .text_color(c(t.ui.text_strong))
                .child(name.clone())
                .into_any_element(),
            div()
                .flex_none()
                .w(crate::kit::dense(130.))
                .flex()
                .child(field(state_entity, state, t, &e.buf, true))
                .into_any_element(),
        ),
        _ => (
            field(state_entity, state, t, &e.buf, false).into_any_element(),
            div()
                .flex_none()
                .font_family(crate::assets::MONO)
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(words::TAB_VALUE.text())
                .into_any_element(),
        ),
    };
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .h(crate::kit::dense(28.))
        .mx(crate::kit::dense(4.))
        .px(crate::kit::dense(6.))
        .rounded(crate::kit::radius(5.))
        .bg(c(t.ui.bg_selected))
        .child(name)
        .child(value)
        .into_any_element()
}
