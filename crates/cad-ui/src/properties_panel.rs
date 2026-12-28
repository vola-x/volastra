//! The Properties panel: a model's properties in four sections, edited in
//! place. Core properties (Title, the model's name; Part number;
//! Description), Template properties (once the model uses a template),
//! Model properties (its own, + a row with an empty name box) and
//! Physical properties (worked out from the model, never typed).
//!
//! A row is the name, a `*` after a required one (lit while it has no
//! value), and its value by its kind: a text field whose `{{names}}` are
//! coloured and listed as typed, what it comes to under it; a number with
//! its unit; a Choice's menu; a Yes or No's tick. A property some
//! configuration has its own value of shows the one showing's with the
//! configurations' mark, read-only: a click opens the Configuration table
//! at it. A right-click is its menu. State and commands:
//! `app_properties.rs`.

use crate::app_state::AppState;
use crate::app_state::model_properties::{
    PhysicalRow, PropertyRow, RowKind, physical, rows, title,
};
use crate::kit::{TextFit as _, Tooltip, c, ic};
use crate::part_state::PartField;
use cad_core::properties::Group;
use cad_theme::Theme;
use cad_words::ui::properties_panel as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Bounds, Div, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Pixels, Stateful, StatefulInteractiveElement, Styled, div, px,
};
use serde_json::json;
use std::cell::Cell;
use std::rc::Rc;

/// The name column's width.
const LABEL: f32 = 96.;

/// The panel's values, for Tab (`tab_order`).
const FORM: &str = "properties";

pub fn panel(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return div().into_any_element();
    };
    d.pane.tab_order.begin(FORM);
    let mut list = div().flex().flex_col().pb(crate::kit::dense(10.));
    if d.properties().is_empty() {
        list = list.child(hint(
            t,
            words::THIS_ENGINE_KEEPS_NO_PROPERTIES_VOLASTRAS.text(),
        ));
        return list.into_any_element();
    }
    let all = rows(d);
    // Core properties: the model's name, then the two every model has
    list = list.child(section(t, words::CORE_PROPERTIES.text(), None, true));
    list = list.child(title_row(t, &title(d)));
    for r in all.iter().filter(|r| r.group == Group::Core) {
        list = list.child(property_row(state_entity, state, r));
    }
    // each solid body's part number and description: the part's rule,
    // every body's default; a body's own is typed in the Configuration
    // table alone
    if let Some(rule) = crate::app_state::body_numbers::rule(d) {
        list = list.child(bodies_section(state_entity, state, d, rule));
    }
    // Template properties: the template's, its name in a
    // pill with its menu; without one, a Use a Template button opening the
    // same menu (the heading then has nothing beside it)
    let template = d.property_template();
    let right = template.map(|tmpl| {
        opens_template_menu(
            state_entity,
            div()
                .id("prop-template-menu")
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .cursor_pointer(),
        )
        .child(
            div()
                .h(px(18.))
                .px(crate::kit::dense(7.))
                .flex()
                .items_center()
                .rounded(px(9.))
                .bg(c(t.ui.bg_hover))
                .text_size(px(11.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(c(t.ui.text_muted))
                .child(tmpl.label().to_string()),
        )
        .child(ic("chevron-down", 9., t.ui.text_muted))
        .into_any_element()
    });
    list = list.child(section(t, words::TEMPLATE_PROPERTIES.text(), right, false));
    match template {
        Some(_) => {
            if state.template_update().is_some() {
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(8.))
                        .mx(crate::kit::dense(12.))
                        .mb(crate::kit::dense(4.))
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(
                            match d
                                .property_template()
                                .and_then(crate::app_state::property_templates::shared_of)
                            {
                                Some(_) => words::rev_value_is_in_imbrex(
                                    &(state
                                        .template_update()
                                        .as_ref()
                                        .and_then(crate::app_state::property_templates::shared_of)
                                        .map_or(0, |(_, r)| r)),
                                )
                                .to_string(),
                                None => words::MY_TEMPLATES_HAS_CHANGED_IT.text().to_owned(),
                            },
                        )
                        .child(crate::kit::unless_refused(
                            "prop-template-update",
                            "property.update_template",
                            div()
                                .id("prop-template-update")
                                .cursor_pointer()
                                .text_color(c(t.ui.accent))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(words::UPDATE.text())
                                .on_click(crate::kit::command(
                                    state_entity,
                                    "property.update_template",
                                    json!(null),
                                )),
                            t,
                        )),
                );
            }
            for r in all.iter().filter(|r| r.group == Group::Template) {
                list = list.child(property_row(state_entity, state, r));
            }
        }
        None => {
            // the panel's own button (Flip's, Re-pick's), its chevron
            // saying it opens a menu
            list = list.child(
                div()
                    .flex()
                    .px(crate::kit::dense(12.))
                    .pb(crate::kit::dense(2.))
                    .child(crate::kit::unless_refused(
                        "prop-template-use",
                        "property.use_template",
                        opens_template_menu(
                            state_entity,
                            crate::controls::small_button(
                                "prop-template-use",
                                t,
                                words::USE_A_TEMPLATE.text(),
                                true,
                            )
                            .gap(crate::kit::dense(5.))
                            .cursor_pointer()
                            .child(ic(
                                "chevron-down",
                                9.,
                                t.ui.text_muted,
                            )),
                        ),
                        t,
                    )),
            );
        }
    }
    // Model properties: its own, + making one
    let plus = crate::variables_panel::icon_or_wait(
        state_entity,
        state,
        "prop-new".into(),
        "plus",
        13.,
        words::ADD_PROPERTY.text().into(),
        "property.new",
        json!(null),
        false,
    );
    list = list.child(section(
        t,
        words::MODEL_PROPERTIES.text(),
        Some(plus),
        false,
    ));
    let own: Vec<&PropertyRow> = all.iter().filter(|r| r.group == Group::Model).collect();
    let typing = d.pane.typing.as_ref();
    let new_row = typing.filter(|e| e.target == PartField::NewProperty);
    if own.is_empty() && new_row.is_none() {
        list = list
            .child(hint(t, words::FOR_ANYTHING_ELSE_A_LEAD_TIME.text()))
            .child(
                crate::variables_panel::empty_button(
                    state_entity,
                    state,
                    "prop-new-empty",
                    words::ADD_PROPERTY.text(),
                    "property.new",
                    json!(null),
                )
                .px(crate::kit::dense(12.)),
            );
    }
    for r in own {
        list = list.child(property_row(state_entity, state, r));
    }
    if let Some(e) = new_row {
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .min_h(crate::kit::dense(28.))
                .mx(crate::kit::dense(4.))
                .px(crate::kit::dense(8.))
                .child(field(
                    state_entity,
                    state,
                    t,
                    &e.buf,
                    false,
                    "prop-new-field",
                )),
        );
        if let Some(why) = d.pane.property_error.clone() {
            list = list.child(crate::variables_panel::error_line(
                t,
                crate::kit::Said::said(&why),
            ));
        }
    }
    // Physical properties: from the model, never typed
    let physical = physical(d);
    if !physical.is_empty() {
        let from = div()
            .flex_none()
            .text_size(px(11.5))
            .text_color(c(t.ui.text_faint))
            .child(words::FROM_THE_MODEL.text())
            .into_any_element();
        list = list.child(section(
            t,
            words::PHYSICAL_PROPERTIES.text(),
            Some(from),
            false,
        ));
        for r in &physical {
            list = list.child(physical_row(state_entity, t, r, d.state.assembly.is_some()));
        }
    }
    // what is required and not set: it cannot be released, and
    // the table shows where
    let missing = crate::app_state::model_properties::missing_count(d);
    if missing > 0 {
        list =
            list.child(
                div()
                    .flex()
                    .gap(crate::kit::dense(8.))
                    .mx(crate::kit::dense(10.))
                    .mt(crate::kit::dense(14.))
                    .px(crate::kit::dense(10.))
                    .py(crate::kit::dense(8.))
                    .rounded(crate::kit::radius(8.))
                    .border_1()
                    .border_color(c(t.ui.warning))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .child(
                        div()
                            .flex_none()
                            .pt(px(2.))
                            .child(ic("warn", 13., t.ui.warning)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().min_w_0().child(
                                words::missing_required_are_not_set_it(&missing).to_string(),
                            ))
                            .child(
                                div()
                                    .id("prop-missing-table")
                                    .cursor_pointer()
                                    .text_color(c(t.ui.accent))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(words::SHOW_IN_TABLE.text())
                                    .on_click(crate::kit::command(
                                        state_entity,
                                        "property.missing_table",
                                        json!(null),
                                    )),
                            ),
                    ),
            );
    }
    let (pane, scroll) = crate::controls::scroll_y("model-properties-scroll");
    crate::controls::with_thumb(pane.flex_1().min_h_0().child(list), scroll, true, t)
        .into_any_element()
}

/// The Bodies section: how many solid bodies are parts, the part's rule
/// for their numbers and descriptions (a click types it), what it comes to
/// for the first body, and where a body's own is typed.
fn bodies_section(
    state_entity: &Entity<AppState>,
    state: &AppState,
    d: &crate::app_state::OpenDocument,
    rule: &[String; 2],
) -> AnyElement {
    use cad_core::properties::BodyField;
    let t = &state.theme;
    let numbers = crate::app_state::body_numbers::numbers(d);
    let names = crate::app_state::body_numbers::rule_names(state.variables());
    let table = crate::variables_panel::icon_or_wait(
        state_entity,
        state,
        "prop-bodies-table".into(),
        "dock-table",
        13.,
        words::BODY_NUMBERS_IN_THE_CONFIGURATION_TABLE.text().into(),
        "property.body_table",
        json!(null),
        false,
    );
    let count = div()
        .flex_none()
        .text_size(px(11.5))
        .text_color(c(t.ui.text_faint))
        .child(words::count_parts(&numbers.len()).to_string());
    let clashes = crate::app_state::body_numbers::checks(d).map_or(0, |c| c.clashes.len());
    let count = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .child(count)
        .children((clashes > 0).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(c(t.ui.warning))
                .child(ic("warn", 11., t.ui.warning))
                .child(words::clashes_clashes(&clashes).to_string())
        }));
    let right = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .child(count)
        .child(table)
        .into_any_element();
    let mut out =
        div()
            .flex()
            .flex_col()
            .child(section(t, words::BODIES.text(), Some(right), false));
    let typing = d.pane.typing.as_ref();
    for (k, field) in BodyField::ALL.into_iter().enumerate() {
        let key = match field {
            BodyField::PartNumber => "part_number",
            BodyField::Description => "description",
        };
        d.pane.tab_order.add(
            FORM,
            PartField::BodyRule(field),
            "property.edit_body_rule",
            json!({ "field": key }),
        );
        let value: AnyElement = match typing.filter(|e| e.target == PartField::BodyRule(field)) {
            Some(e) => field_box(state_entity, state, t, &e.buf),
            None => {
                let st = state_entity.clone();
                let el = value_box(t, false)
                    .id(gpui::SharedString::from(format!("prop-body-rule-{key}")))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(c(t.ui.text))
                            .when_names(true)
                            .child(crate::expression_view::braced_shown(t, &rule[k], &names)),
                    )
                    .on_click(move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run("property.edit_body_rule", json!({ "field": key }));
                            cx.notify();
                        })
                    });
                let id = format!("prop-body-rule-{key}");
                crate::kit::unless_refused(id, "property.edit_body_rule", el, t).into_any_element()
            }
        };
        out = out.child(frame(t, label_text(t, field.label(), false, false), value));
        // what it comes to for the first body, as an example
        if let Some(first) = numbers.first() {
            let said = first.get(field);
            let (line, bad) = if said.problems.is_empty() {
                (said.shown.clone(), false)
            } else {
                (
                    said.problems
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(cad_words::app::REASON_SEPARATOR.text()),
                    true,
                )
            };
            out = out.child(
                div()
                    .ml(crate::kit::dense(LABEL + 20.))
                    .mr(crate::kit::dense(12.))
                    .mb(crate::kit::dense(3.))
                    .mt(px(-2.))
                    .text_size(px(11.5))
                    .text_color(c(if bad { t.ui.error } else { t.ui.text_faint }))
                    .truncate()
                    .child(line),
            );
        }
    }
    out = out.child(hint(t, words::EVERY_BODYS_DEFAULT_A_BODYS_OWN.text()));
    // the checks: a clash is warned of, one shape under several numbers
    // pointed out, what was not checked said
    use crate::app_state::body_numbers::{alike_said, clash_said, unchecked_said};
    if let Some(said) = clash_said(d) {
        out = out.child(check_line(
            state_entity,
            t,
            "warn",
            t.ui.warning,
            true,
            said,
        ));
    }
    if let Some(said) = alike_said(d) {
        out = out.child(check_line(
            state_entity,
            t,
            "info",
            t.ui.text_muted,
            false,
            said,
        ));
    }
    if let Some(said) = unchecked_said(d) {
        out = out.child(
            div()
                .px(crate::kit::dense(12.))
                .pt(crate::kit::dense(6.))
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(c(t.ui.text_faint))
                .child(said),
        );
    }
    out.into_any_element()
}

/// A check's line under the Bodies section: its mark, what it found and
/// Show in Table; ringed in the warning's colour for a clash.
fn check_line(
    state_entity: &Entity<AppState>,
    t: &Theme,
    icon: &'static str,
    tone: cad_theme::Rgba,
    ringed: bool,
    said: String,
) -> Div {
    let line = div()
        .flex()
        .gap(crate::kit::dense(8.))
        .mx(crate::kit::dense(10.))
        .mt(crate::kit::dense(8.))
        .px(crate::kit::dense(10.))
        .py(crate::kit::dense(8.))
        .rounded(crate::kit::radius(8.))
        .text_size(px(12.))
        .line_height(px(17.));
    let line = if ringed {
        line.border_1().border_color(c(t.ui.warning))
    } else {
        line.bg(c(t.ui.bg_hover))
    };
    line.child(div().flex_none().pt(px(2.)).child(ic(icon, 13., tone)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().min_w_0().child(said))
                .child(
                    div()
                        .id(if ringed {
                            "prop-bodies-clash-table"
                        } else {
                            "prop-bodies-alike-table"
                        })
                        .cursor_pointer()
                        .text_color(c(t.ui.accent))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(words::SHOW_IN_TABLE.text())
                        .on_click(crate::kit::command(
                            state_entity,
                            "property.body_table",
                            json!(null),
                        )),
                ),
        )
}

/// A body rule being typed: the panel's field, its names a rule's.
fn field_box(
    state_entity: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    buf: &crate::text_field::TextField,
) -> AnyElement {
    let mut f = div().flex_1().min_w_0().flex().flex_col().child(field(
        state_entity,
        state,
        t,
        buf,
        true,
        "prop-body-rule-field",
    ));
    if let Some(why) = state.active().and_then(|d| d.pane.property_error.clone()) {
        f = f.child(crate::variables_panel::error_line(
            t,
            crate::kit::Said::said(&why),
        ));
    }
    f.into_any_element()
}

/// A section's heading (`kit::heading`, sentence case), what goes at its
/// right after it.
/// `el` opening the template menu under itself, as a dropdown opens, not
/// where the click landed (over the button). Where it was drawn is read as
/// it paints, as `controls::slider` reads its track.
fn opens_template_menu(state_entity: &Entity<AppState>, el: Stateful<Div>) -> Stateful<Div> {
    let drawn: Rc<Cell<Option<Bounds<Pixels>>>> = Default::default();
    let probe = {
        let drawn = drawn.clone();
        gpui::canvas(move |b, _, _| drawn.set(Some(b)), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    };
    let open = state_entity.clone();
    el.relative().child(probe).on_click(move |ev, _, cx| {
        let at = match drawn.get() {
            Some(b) => (
                f32::from(b.origin.x),
                f32::from(b.origin.y + b.size.height) + 4.,
            ),
            None => (f32::from(ev.position().x), f32::from(ev.position().y)),
        };
        open.update(cx, |s, cx| {
            s.open_template_menu(at);
            cx.notify();
        })
    })
}

fn section(t: &Theme, text: &'static str, right: Option<AnyElement>, first: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .h(crate::kit::dense(30.))
        .mt(crate::kit::dense(if first { 2. } else { 8. }))
        .pl(crate::kit::dense(12.))
        .pr(crate::kit::dense(6.))
        .child(crate::kit::heading(t, text).flex_1())
        .children(right)
}

fn hint(t: &Theme, text: &'static str) -> Div {
    div()
        .px(crate::kit::dense(12.))
        .py(crate::kit::dense(4.))
        .text_size(px(11.5))
        .line_height(px(16.))
        .text_color(c(t.ui.text_faint))
        .child(text)
}

/// A row's frame: the name column and the value.
fn frame(t: &Theme, label: AnyElement, value: AnyElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .min_h(crate::kit::dense(28.))
        .mx(crate::kit::dense(4.))
        .px(crate::kit::dense(8.))
        .text_size(px(12.5))
        .child(
            div()
                .w(crate::kit::dense(LABEL))
                .flex_none()
                .min_w_0()
                .flex()
                .items_center()
                .text_color(c(t.ui.text_muted))
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .child(value),
        )
}

fn label_text(t: &Theme, name: &str, required: bool, missing: bool) -> AnyElement {
    div()
        .flex()
        .items_center()
        .min_w_0()
        .child(div().min_w_0().truncate().child(name.to_owned()))
        .children(required.then(|| {
            div()
                .flex_none()
                .ml(px(2.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(c(if missing {
                    t.ui.warning
                } else {
                    t.ui.text_muted
                }))
                .child("*")
        }))
        .into_any_element()
}

/// The Title: the model's name, read-only here.
fn title_row(t: &Theme, name: &str) -> Div {
    frame(
        t,
        label_text(t, words::TITLE.text(), false, false),
        div()
            .min_w_0()
            .truncate()
            .px(crate::kit::dense(8.))
            .text_color(c(t.ui.text))
            .child(name.to_owned())
            .into_any_element(),
    )
}

/// A value's box, at rest: its text, faint where it is not set; ringed in
/// the warning's colour while a required one has none.
fn value_box(t: &Theme, missing: bool) -> gpui::Div {
    let b = div()
        .flex_1()
        .min_w_0()
        .h(crate::kit::dense(24.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .overflow_hidden()
        .rounded(crate::kit::radius(6.))
        .cursor(gpui::CursorStyle::IBeam);
    if missing {
        b.border_1().border_color(c(t.ui.warning))
    } else {
        b.bg(c(t.ui.bg_base))
    }
}

fn property_row(state_entity: &Entity<AppState>, state: &AppState, r: &PropertyRow) -> AnyElement {
    let t = &state.theme;
    let d = state.active();
    let typing = d.and_then(|d| d.pane.typing.as_ref());
    let on = |target: PartField| typing.filter(|e| e.target == target);
    let key = r.key.clone();
    let naming = on(PartField::PropertyName(key.clone()));
    let valuing = on(PartField::PropertyValue(key.clone()));
    let unit = on(PartField::PropertyUnit(key.clone()));
    let listing = on(PartField::PropertyChoices(key.clone()));
    // one that varies is typed in the Configuration table; a Choice is
    // picked and a Yes or No ticked
    if let Some(d) = d
        && !r.varies
        && matches!(r.kind, RowKind::Text | RowKind::Number)
    {
        d.pane.tab_order.add(
            FORM,
            PartField::PropertyValue(key.clone()),
            "property.edit",
            json!({ "key": key }),
        );
    }
    let label: AnyElement = match naming {
        Some(e) => {
            field(state_entity, state, t, &e.buf, false, "prop-name-field").into_any_element()
        }
        None => label_text(t, &r.name, r.required, r.missing),
    };
    let value: AnyElement = if let Some(e) = unit.or(listing) {
        // a Number's unit or a Choice's list, typed before the kind changes
        let says = if unit.is_some() {
            words::UNIT.text()
        } else {
            words::CHOICES_A_COMMA_BETWEEN.text()
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(field(
                state_entity,
                state,
                t,
                &e.buf,
                false,
                "prop-kind-field",
            ))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_faint))
                    .child(says),
            )
            .into_any_element()
    } else if let Some(e) = valuing {
        let mut f = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(crate::kit::dense(6.))
            .child(field(
                state_entity,
                state,
                t,
                &e.buf,
                r.kind == RowKind::Text,
                "prop-value-field",
            ));
        if r.kind == RowKind::Number && !r.unit.is_empty() {
            f = f.child(
                div()
                    .flex_none()
                    .text_color(c(t.ui.text_muted))
                    .child(r.unit.clone()),
            );
        }
        f.into_any_element()
    } else if r.varies {
        varying_value(state_entity, t, r)
    } else {
        rest_value(state_entity, state, t, r)
    };
    let st = state_entity.clone();
    let menu_key = key.clone();
    let mut out = div()
        .id(gpui::SharedString::from(format!("prop-row-{key}")))
        .flex()
        .flex_col()
        .child(frame(t, label, value))
        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            st.update(cx, |s, cx| {
                s.open_property_menu(&menu_key, at);
                cx.notify();
            })
        });
    let typed_here = naming.or(valuing).or(unit).or(listing).is_some();
    if typed_here && let Some(why) = d.and_then(|d| d.pane.property_error.clone()) {
        out = out.child(crate::variables_panel::error_line(
            t,
            crate::kit::Said::said(&why),
        ));
    } else if r.names || !r.problems.is_empty() {
        // what a text naming variables comes to, under it
        let line = if r.problems.is_empty() {
            r.shown.clone()
        } else {
            r.problems
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(cad_words::app::REASON_SEPARATOR.text())
        };
        out = out.child(
            div()
                .ml(crate::kit::dense(LABEL + 20.))
                .mr(crate::kit::dense(12.))
                .mb(crate::kit::dense(3.))
                .mt(px(-2.))
                .text_size(px(11.5))
                .text_color(c(if r.problems.is_empty() {
                    t.ui.text_faint
                } else {
                    t.ui.error
                }))
                .truncate()
                .child(line),
        );
    }
    out.into_any_element()
}

/// A value nobody is typing, by its kind; a click types or picks.
fn rest_value(
    state_entity: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    r: &PropertyRow,
) -> AnyElement {
    let st = state_entity.clone();
    let key = r.key.clone();
    let id = gpui::SharedString::from(format!("prop-value-{}", r.key));
    let empty = r.value.is_empty();
    let missing = r.missing_here;
    let not_set = |b: Div| {
        b.text_color(c(if missing {
            t.ui.warning
        } else {
            t.ui.text_faint
        }))
        .child(if missing {
            words::REQUIRED.text()
        } else {
            words::NOT_SET.text()
        })
    };
    let cover = id.clone();
    let el = match r.kind {
        RowKind::YesNo => {
            let on = r.value == "yes";
            let tick = div()
                .size(crate::kit::dense(15.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(4.))
                .border_1()
                .border_color(c(if on {
                    t.ui.accent
                } else if missing {
                    t.ui.warning
                } else {
                    t.ui.border_strong
                }))
                .bg(c(if on { t.ui.accent } else { t.ui.bg_base }))
                .children(on.then(|| ic("check", 11., t.ui.accent_fg)));
            let says = match r.value.as_str() {
                "yes" => None,
                "no" => Some((words::NO.text(), t.ui.text_muted)),
                _ if missing => Some((words::REQUIRED.text(), t.ui.warning)),
                _ => Some((words::NOT_SET.text(), t.ui.text_faint)),
            };
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .px(crate::kit::dense(8.))
                .h(crate::kit::dense(24.))
                .cursor_pointer()
                .child(tick)
                .children(
                    says.map(|(s, tone)| div().text_size(px(12.)).text_color(c(tone)).child(s)),
                )
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run("property.toggle", json!({ "key": key }));
                        cx.notify();
                    })
                })
        }
        RowKind::Choice => {
            let b = value_box(t, missing);
            let b = if empty {
                not_set(b)
            } else {
                b.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text))
                        .child(r.value.clone()),
                )
            };
            b.child(div().flex_1())
                .child(ic("chevron-down", 10., t.ui.text_muted))
                .id(id)
                .cursor_pointer()
                .on_click(move |ev, _, cx| {
                    let at = (f32::from(ev.position().x), f32::from(ev.position().y));
                    st.update(cx, |s, cx| {
                        s.open_property_choices(&key, at);
                        cx.notify();
                    })
                })
        }
        RowKind::Text | RowKind::Number => {
            let b = value_box(t, missing);
            let b = if empty {
                not_set(b)
            } else if r.kind == RowKind::Text {
                b.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text))
                        .when_names(r.names)
                        .child(crate::expression_view::braced_shown(
                            t,
                            &r.value,
                            state.variables(),
                        )),
                )
            } else {
                b.child(
                    div()
                        .text_color(c(t.ui.text))
                        .grows_to_text()
                        .child(r.shown.clone()),
                )
            };
            b.id(id).on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("property.edit", json!({ "key": key }));
                    cx.notify();
                })
            })
        }
    };
    crate::kit::unless_refused(cover, "property.edit", el, t).into_any_element()
}

/// A property with values of configurations' own: the one showing's,
/// read-only, with the mark; a click opens the table at it.
fn varying_value(state_entity: &Entity<AppState>, t: &Theme, r: &PropertyRow) -> AnyElement {
    let st = state_entity.clone();
    let key = r.key.clone();
    let theme = t.clone();
    let tip = words::name_varies_by_configuration_a_click(&r.name).to_string();
    let empty = r.shown.is_empty();
    value_box(t, r.missing_here)
        .id(gpui::SharedString::from(format!("prop-varies-{}", r.key)))
        .cursor_pointer()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c(if empty {
                    if r.missing_here {
                        t.ui.warning
                    } else {
                        t.ui.text_faint
                    }
                } else {
                    t.ui.text
                }))
                .child(if empty {
                    if r.missing_here {
                        words::REQUIRED.text().to_owned()
                    } else {
                        words::NOT_SET.text().to_owned()
                    }
                } else {
                    r.shown.clone()
                }),
        )
        .child(ic("dock-configurations", 12., t.ui.accent))
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                s.run("property.table", json!({ "key": key }));
                cx.notify();
            })
        })
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .into_any_element()
}

/// A physical property's value of more characters than this can be wider than
/// the pane is at its usual width.
const LONG_VALUE: usize = 18;

fn physical_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    r: &PhysicalRow,
    assembly: bool,
) -> AnyElement {
    let known = r.value.is_some();
    let mut value = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .px(crate::kit::dense(8.))
        .child({
            let theme = t.clone();
            // a long one (a centre, several materials) is cut where the pane
            // is narrow: whole under the pointer
            let whole = r.value.clone().filter(|v| v.chars().count() > LONG_VALUE);
            div()
                .id(gpui::SharedString::from(format!(
                    "prop-physical-value-{}",
                    r.label
                )))
                .min_w_0()
                .truncate()
                .text_color(c(if known { t.ui.text } else { t.ui.text_faint }))
                .child(r.value.clone().unwrap_or_else(|| r.wait.clone()))
                .when_some(whole, |b, v| {
                    b.tooltip(move |_, cx| Tooltip::view(v.clone(), None, &theme, cx))
                })
        });
    if r.varies {
        let st = state_entity.clone();
        let theme = t.clone();
        value = value.child(
            div()
                .id(gpui::SharedString::from(format!(
                    "prop-physical-{}",
                    r.label
                )))
                .flex_none()
                .cursor_pointer()
                .child(ic("dock-configurations", 12., t.ui.accent))
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run("configuration.table", json!(null));
                        cx.notify();
                    })
                })
                .tooltip(move |_, cx| {
                    Tooltip::view(
                        words::A_VALUE_PER_CONFIGURATION_A_CLICK.text(),
                        None,
                        &theme,
                        cx,
                    )
                }),
        );
    }
    let row = frame(
        t,
        label_text(t, r.label, false, false),
        value.into_any_element(),
    );
    if !r.opens_mass {
        return row.into_any_element();
    }
    // Edit Mass Properties, under the mass, in line with the values; an
    // assembly's panel lists its components' masses, typed in their parts
    let st = state_entity.clone();
    div()
        .flex()
        .flex_col()
        .child(row)
        .child(
            div()
                .flex()
                .ml(crate::kit::dense(LABEL + 28.))
                .mb(crate::kit::dense(4.))
                .mt(px(-3.))
                .child(
                    div()
                        .id("prop-edit-mass")
                        .text_size(px(11.5))
                        .text_color(c(t.ui.accent))
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.8))
                        .child(match assembly {
                            true => words::MASS_OF_EACH_COMPONENT.text(),
                            false => words::EDIT_MASS_PROPERTIES.text(),
                        })
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.run("evaluate.mass_properties", json!({"open": true}));
                                cx.notify();
                            })
                        }),
                ),
        )
        .into_any_element()
}

/// A field being typed in a row (and a cell of the Configuration table's
/// Properties side): its text and caret, framed, ringed in the error's
/// colour while what was typed is refused; a text property's `{{names}}`
/// coloured and listed (`variable_list`).
pub(crate) fn field(
    state_entity: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    buf: &crate::text_field::TextField,
    braced: bool,
    id: &'static str,
) -> gpui::Stateful<Div> {
    let error = state.active().is_some_and(|d| {
        d.pane.property_error.is_some()
            || d.pane.configuration_error.is_some()
            || d.pane.argument_error.is_some()
    });
    let f = div()
        .relative()
        .flex_1()
        .min_w_0()
        .h(crate::kit::dense(24.))
        .px(crate::kit::dense(7.))
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if error { t.ui.error } else { t.ui.accent }))
        .text_color(c(t.ui.text_strong))
        .children(crate::variables_panel::probe(state))
        .children(braced.then(crate::variable_list_view::probe));
    let (family, size) = if braced {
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
    // a body's rule names the body and configuration too
    let body_names = state
        .active()
        .filter(|d| crate::app_state::body_numbers::typing_body(d))
        .map(|_| crate::app_state::body_numbers::rule_names(state.variables()));
    let text = if braced {
        crate::expression_view::braced(t, buf, body_names.as_deref().unwrap_or(state.variables()))
            .font_family(family)
    } else {
        crate::drawing_panels::typed_text(t, buf)
    };
    let f = f.child(mouse.wrap(text.text_size(px(size))));
    mouse.on(f.id(id))
}

/// A text that names variables is in the names' face.
trait WhenNames: Sized {
    fn when_names(self, names: bool) -> Self;
}

impl WhenNames for Div {
    fn when_names(self, names: bool) -> Self {
        if names {
            self.font_family(crate::assets::MONO).text_size(px(12.))
        } else {
            self
        }
    }
}
