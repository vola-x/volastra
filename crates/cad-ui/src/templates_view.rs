//! The Property Templates dialog.
//!
//! At the left the templates: the organisation's in the PDM while signed
//! in, then My templates, a dot on each changed and a mark on each with a
//! problem. In the middle the one showing, drawn as a model's Properties
//! panel will show it: its core properties locked (a lock where its own
//! have a grip to drag), its own each with what a model starts with, a
//! problem said under its row. How to edit one is said four ways: the line
//! over the panel, a row lit with its pencil under the pointer, the one
//! picked ringed with its pencil lit, and the inspector at the right saying
//! what it edits. The inspector: a property's name and the key drawings
//! read, its kind, a Number's unit, a Choice's list, what it starts as in
//! its kind's own control, Required; a core one only what it starts as and
//! Required. [Cancel] [Save], Save greyed while there are problems, the
//! footer listing them. State and commands: `app_templates.rs`.

use crate::app_state::AppState;
use crate::app_state::property_templates::{
    CORE_ROWS, Draft, READ_ONLY, TemplateField, TemplatePick, TemplatesDialog, property_label,
    template_key,
};
use crate::controls::{Segment, Tone};
use crate::kit::{Tooltip, c, command, dense, ic, radius};
use cad_core::properties::{Kind, TemplateProblem, TemplateProperty, TemplateSpot};
use cad_theme::Theme;
use cad_words::ui::templates_view as words;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, div, px,
};
use serde_json::{Value, json};

const LIST_W: f32 = 220.;
const INSPECTOR_W: f32 = 360.;
/// The panel drawn in the middle, a little wider than a dock's.
const CARD_W: f32 = 372.;
/// The panel's name column.
const LABEL_W: f32 = 116.;

/// A row of the template's own being dragged to another's place.
#[derive(Clone)]
struct RowDrag {
    from: usize,
    label: String,
}

/// The dialog over the window, or nothing.
/// The dialog's fields, for Tab (`tab_order`).
const FORM: &str = "templates";

pub fn dialog(st: &Entity<AppState>, s: &AppState) -> Option<AnyElement> {
    let dlg = s.property_templates.as_ref()?;
    let t = &s.theme;
    let mut shade = t.ui.bg_window;
    shade.a = 0.55;
    dlg.tab_order.begin(FORM);
    let mut body = div().flex().flex_1().min_h_0().child(list(st, s, dlg));
    body = match dlg.selected.and_then(|i| dlg.list.get(i).map(|d| (i, d))) {
        Some((i, d)) => body
            .child(middle(st, s, dlg, i, d))
            .child(inspector(st, s, dlg, d)),
        None => body.child(empty(st, t)),
    };
    let card = div()
        .children(crate::targets::mark_region(|| "dialog".into()))
        .w(dense(1200.))
        .h(dense(720.))
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 12., 40.))
        .text_size(px(12.5))
        .text_color(c(t.ui.text))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(head(st, t))
        .child(body)
        .child(foot(st, s, dlg));
    Some(
        div()
            .children(crate::targets::mark_region(|| "dialog/away".into()))
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(c(shade))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card)
            .into_any_element(),
    )
}

/// Whether template `d` is shown and not changed here: the organisation's,
/// to one who is not its admin.
fn read_only(s: &AppState, d: &Draft) -> bool {
    d.shared().is_some() && !s.pdm.org_admin()
}

/// What is typed in `field` as it is typed, else what is kept.
fn live(dlg: &TemplatesDialog, field: &TemplateField, kept: &str) -> String {
    dlg.typing_in(field)
        .map_or_else(|| kept.to_owned(), |b| b.text.clone())
}

fn head(st: &Entity<AppState>, t: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(dense(10.))
        .h(dense(46.))
        .pl(dense(16.))
        .pr(dense(12.))
        .border_b_1()
        .border_color(c(t.ui.border))
        .child(ic("tag", 14., t.ui.text_muted))
        .child(
            div()
                .flex_1()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::PROPERTY_TEMPLATES.text()),
        )
        .child(
            div()
                .id("templates-close")
                .size(dense(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius(6.))
                .hover(|h| h.bg(c(t.ui.bg_hover)))
                .child(ic("x", 12., t.ui.text_muted))
                .on_click(command(st, "property_template.cancel", json!(null))),
        )
}

// ---------------------------------------------------------------- the list

/// The templates to pick from.
fn list(st: &Entity<AppState>, s: &AppState, dlg: &TemplatesDialog) -> AnyElement {
    let t = &s.theme;
    let mut col = div()
        .w(dense(LIST_W))
        .flex_none()
        .flex()
        .flex_col()
        .pt(dense(4.))
        .border_r_1()
        .border_color(c(t.ui.border));
    let signed_in = s.pdm.org_name().is_some();
    if signed_in {
        let new = s.pdm.org_admin().then_some(true);
        col = col.child(list_heading(st, t, words::ORGANISATION.text(), new));
        for (i, d) in dlg
            .list
            .iter()
            .enumerate()
            .filter(|(_, d)| d.shared().is_some())
        {
            col = col.child(entry(st, t, dlg, i, d));
        }
    }
    col = col.child(list_heading(st, t, words::MY_TEMPLATES.text(), Some(false)));
    let mine: Vec<(usize, &Draft)> = dlg
        .list
        .iter()
        .enumerate()
        .filter(|(_, d)| d.shared().is_none())
        .collect();
    if mine.is_empty() && !dlg.list.is_empty() {
        col = col.child(
            div()
                .id("template-new-mine")
                .flex()
                .items_center()
                .gap(dense(8.))
                .h(dense(30.))
                .mx(dense(8.))
                .px(dense(8.))
                .rounded(radius(7.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(c(t.ui.accent))
                .font_weight(FontWeight::MEDIUM)
                .hover(|h| h.bg(c(t.ui.bg_hover)))
                .child(ic("plus", 12., t.ui.accent))
                .child(words::NEW_TEMPLATE.text())
                .on_click(command(
                    st,
                    "property_template.new",
                    json!({ "shared": false }),
                )),
        );
    }
    for (i, d) in mine {
        col = col.child(entry(st, t, dlg, i, d));
    }
    if !signed_in {
        col = col.child(list_hint(t, words::SIGN_IN_TO_IMBREX_TO_SEE.text()).mt(dense(10.)));
    }
    col.into_any_element()
}

fn list_hint(t: &Theme, text: &'static str) -> Div {
    div()
        .min_w_0()
        .px(dense(16.))
        .py(dense(4.))
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(c(t.ui.text_muted))
        .child(text)
}

/// A section of the list: its heading, + for a new one where one may be
/// made (`Some(shared)`).
fn list_heading(st: &Entity<AppState>, t: &Theme, text: &'static str, new: Option<bool>) -> Div {
    let theme = t.clone();
    div()
        .flex()
        .items_center()
        .gap(dense(6.))
        .h(dense(30.))
        .mt(dense(6.))
        .pl(dense(16.))
        .pr(dense(8.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(crate::kit::heading(t, text)),
        )
        .children(new.map(|shared| {
            div()
                .id(if shared {
                    "template-new-shared"
                } else {
                    "template-new"
                })
                .size(dense(22.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius(6.))
                .cursor_pointer()
                .hover(|h| h.bg(c(t.ui.bg_hover)))
                .child(ic("plus", 12., t.ui.text_muted))
                .on_click(command(
                    st,
                    "property_template.new",
                    json!({ "shared": shared }),
                ))
                .tooltip(move |_, cx| Tooltip::view(words::NEW_TEMPLATE.text(), None, &theme, cx))
        }))
}

/// A template in the list: its name, a mark while it has a problem, a dot
/// while it is changed, the organisation's revision.
fn entry(
    st: &Entity<AppState>,
    t: &Theme,
    dlg: &TemplatesDialog,
    i: usize,
    d: &Draft,
) -> AnyElement {
    let on = dlg.selected == Some(i);
    let typed = live(dlg, &TemplateField::Name, &d.name);
    let typed = if on { typed } else { d.name.clone() };
    let named = !typed.trim().is_empty();
    let shown = if named {
        typed.trim().to_owned()
    } else {
        d.label()
    };
    let rev = d.shared().map(|(_, r)| {
        if dlg.was.get(i).is_some_and(Option::is_some) {
            words::rev_r(&r).to_string()
        } else {
            words::NEW.text().to_owned()
        }
    });
    let mut r = div()
        .id(SharedString::from(format!("template-{i}")))
        .flex()
        .items_center()
        .gap(dense(8.))
        .h(dense(30.))
        .mx(dense(6.))
        .px(dense(10.))
        .rounded(radius(6.))
        .cursor_pointer()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c(if named { t.ui.text } else { t.ui.warning }))
                .child(shown),
        )
        .children((!dlg.problems_of(i).is_empty()).then(|| ic("warn", 12., t.ui.warning)))
        .children(dlg.changed(i).then(|| dot(t)))
        .children(rev.map(|r| {
            div()
                .flex_none()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(r)
        }))
        .on_click(command(
            st,
            "property_template.select",
            json!({ "index": i }),
        ));
    r = if on {
        r.bg(c(t.ui.bg_selected))
            .text_color(c(t.ui.text_strong))
            .font_weight(FontWeight::MEDIUM)
    } else {
        r.hover(|h| h.bg(c(t.ui.bg_hover)))
    };
    r.into_any_element()
}

/// What a changed template, and the footer's summary, carry.
fn dot(t: &Theme) -> Div {
    div()
        .size(dense(7.))
        .flex_none()
        .rounded_full()
        .bg(c(t.ui.accent))
}

// ---------------------------------------------------------------- the middle

/// The template showing: its name and where it is kept, over the panel as a
/// model on it shows it.
fn middle(
    st: &Entity<AppState>,
    s: &AppState,
    dlg: &TemplatesDialog,
    i: usize,
    d: &Draft,
) -> AnyElement {
    let t = &s.theme;
    let ro = read_only(s, d);
    let problems = dlg.problems_of(i);
    let name_problem = problems.iter().find(|p| p.spot == TemplateSpot::Name);
    let name = text_box(
        st,
        s,
        dlg,
        TextBox {
            field: TemplateField::Name,
            kept: &d.name,
            empty: words::TYPE_A_NAME.text(),
            edit: json!({ "field": "name" }),
            id: "template-name".into(),
            read_only: ro,
            warn: name_problem.is_some(),
            title: true,
            suffix: None,
        },
    );
    let open = st.clone();
    let theme = t.clone();
    let more = div()
        .id("template-more")
        .size(dense(26.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius(6.))
        .cursor_pointer()
        .hover(|h| h.bg(c(t.ui.bg_hover)))
        .child(ic("more", 13., t.ui.text_muted))
        .on_click(move |ev, _, cx| {
            let at = (f32::from(ev.position().x), f32::from(ev.position().y));
            open.update(cx, |s, cx| {
                s.open_template_more_menu(at);
                cx.notify();
            })
        })
        .tooltip(move |_, cx| Tooltip::view(words::DUPLICATE_DELETE.text(), None, &theme, cx));
    let kept = dlg.was.get(i).is_some_and(Option::is_some);
    let users = d.key().map_or(0, |key| {
        s.documents
            .iter()
            .filter(|doc| doc.property_template().and_then(template_key) == Some(key))
            .count()
    });
    let place = match (d.shared(), kept) {
        (Some((_, r)), true) => words::rev_r_in_imbrex(&r).to_string(),
        (Some(_), false) => words::NEW_IN_IMBREX_SAVE_MAKES_IT.text().to_owned(),
        (None, true) => words::IN_MY_TEMPLATES.text().to_owned(),
        (None, false) => words::NEW_IN_MY_TEMPLATES.text().to_owned(),
    };
    let meta = match users {
        0 => place,
        n => words::place_n_models_open_use_it(&n, &place).to_string(),
    };
    let mut top = div()
        .flex_none()
        .px(dense(20.))
        .pt(dense(14.))
        .pb(dense(12.))
        .border_b_1()
        .border_color(c(t.ui.border))
        .child(
            div()
                .flex()
                .items_center()
                .gap(dense(6.))
                .child(name)
                .child(more),
        )
        .child(
            div()
                .mt(px(2.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(meta),
        );
    if let Some(p) = name_problem {
        top = top.child(problem_line(t, &p.text.render()).mt(dense(6.)));
    }
    if ro {
        top = top.child(
            div()
                .flex()
                .items_center()
                .gap(dense(10.))
                .mt(dense(12.))
                .pl(dense(12.))
                .pr(dense(8.))
                .py(dense(7.))
                .rounded(radius(8.))
                .bg(c(t.ui.bg_base))
                .text_size(px(12.))
                .child(ic("lock", 13., t.ui.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(words::ONLY_AN_ADMIN_CAN_CHANGE_THE.text()),
                )
                .child(crate::file_views::button(
                    st,
                    t,
                    "templates-duplicate".into(),
                    words::DUPLICATE_TO_MY_TEMPLATES.text(),
                    None,
                    false,
                    ("property_template.duplicate", json!(null)),
                )),
        );
    }
    let caption = div()
        .w(dense(CARD_W))
        .mx_auto()
        .mb(dense(10.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .text_size(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(dense(7.))
                .text_color(c(t.ui.text))
                .child(ic("pencil", 13., t.ui.accent))
                .child(if ro {
                    words::CLICK_A_PROPERTY_TO_SEE_HOW.text()
                } else {
                    words::CLICK_A_PROPERTY_TO_EDIT_IT.text()
                }),
        )
        .child(
            div()
                .pl(dense(20.))
                .text_color(c(t.ui.text_muted))
                .child(words::EACH_VALUE_IS_WHAT_A_MODEL.text()),
        );
    let (pane, scroll) = crate::controls::scroll_y("templates-stage");
    let stage = pane
        .flex_1()
        .min_h_0()
        .bg(c(t.ui.bg_base))
        .pt(dense(16.))
        .pb(dense(28.))
        .child(caption)
        .child(panel(st, s, dlg, d, &problems, ro));
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(top)
        .child(crate::controls::with_thumb(stage, scroll, true, t))
        .into_any_element()
}

/// The template as a model's Properties panel will show it.
fn panel(
    st: &Entity<AppState>,
    s: &AppState,
    dlg: &TemplatesDialog,
    d: &Draft,
    problems: &[TemplateProblem],
    ro: bool,
) -> Div {
    let t = &s.theme;
    let mut card = div()
        .w(dense(CARD_W))
        .mx_auto()
        .flex()
        .flex_col()
        .pb(dense(8.))
        .rounded(radius(10.))
        .bg(c(t.ui.bg_surface))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 8., 24.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(dense(8.))
                .h(dense(38.))
                .px(dense(14.))
                .child(ic("tag", 13., t.ui.text_muted))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(words::PROPERTIES.text()),
                ),
        )
        .child(section(t, words::CORE_PROPERTIES.text(), None, true))
        .child(frame(
            t,
            ic("lock", 12., t.ui.text_muted).into_any_element(),
            label(t, words::TITLE.text(), false, false),
            div()
                .px(dense(8.))
                .text_color(c(t.ui.text_muted))
                .child(words::THE_MODELS_NAME.text())
                .into_any_element(),
        ));
    for (ci, (key, name)) in CORE_ROWS.iter().enumerate() {
        let set = &d.core[ci];
        let starts = live(dlg, &TemplateField::CoreStarts(ci), &set.starts);
        card = card.child(row(
            st,
            t,
            Row {
                id: format!("template-core-{key}"),
                picked: dlg.picked == Some(TemplatePick::Core(ci)),
                read_only: ro,
                slot: ic("lock", 12., t.ui.text_muted).into_any_element(),
                label: label(t, name.text(), set.required, false),
                value: value_box(t, &starts, false),
                pick: json!({ "core": key }),
                drag: None,
            },
        ));
    }
    let pill = div()
        .h(px(18.))
        .px(dense(7.))
        .flex()
        .items_center()
        .max_w(dense(190.))
        .rounded(px(9.))
        .bg(c(t.ui.bg_hover))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(t.ui.text_muted))
        .child(div().min_w_0().truncate().child(match d.shared() {
            Some((_, r)) if r > 0 => words::label_rev_r(&d.label(), &r).to_string(),
            Some(_) => words::label_new(&d.label()).to_string(),
            None => d.label(),
        }))
        .into_any_element();
    card = card.child(section(
        t,
        words::TEMPLATE_PROPERTIES.text(),
        Some(pill),
        false,
    ));
    for (i, p) in d.properties.iter().enumerate() {
        let name = live(dlg, &TemplateField::Property(i), &p.name);
        let named = !name.trim().is_empty();
        let shown = if named {
            name.trim().to_owned()
        } else {
            property_label(p)
        };
        card = card.child(row(
            st,
            t,
            Row {
                id: format!("template-prop-{i}"),
                picked: dlg.picked == Some(TemplatePick::Property(i)),
                read_only: ro,
                slot: ic("grip", 12., t.ui.text_muted).into_any_element(),
                label: label(t, &shown, p.required, !named),
                value: panel_value(t, dlg, i, p),
                pick: json!({ "index": i }),
                drag: (!ro).then(|| RowDrag {
                    from: i,
                    label: shown.clone(),
                }),
            },
        ));
        let mine = problems.iter().find(|x| {
            matches!(x.spot,
                TemplateSpot::PropertyName(k) | TemplateSpot::Choices(k) | TemplateSpot::Starts(k)
                    if k == i)
        });
        if let Some(x) = mine {
            card = card.child(
                problem_line(t, &x.text.render())
                    .ml(dense(35.))
                    .mr(dense(12.))
                    .mb(dense(4.)),
            );
        }
    }
    if d.properties.is_empty() {
        card = card.child(
            div()
                .pl(dense(35.))
                .py(dense(4.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(words::NONE_YET.text()),
        );
    }
    if !ro {
        card = card.child(
            div()
                .id("template-add")
                .flex()
                .items_center()
                .gap(dense(8.))
                .h(dense(32.))
                .mx(dense(6.))
                .mt(dense(3.))
                .pl(dense(28.))
                .rounded(radius(7.))
                .cursor_pointer()
                .text_color(c(t.ui.accent))
                .font_weight(FontWeight::MEDIUM)
                .hover(|h| h.bg(c(t.ui.bg_hover)))
                .child(ic("plus", 12., t.ui.accent))
                .child(words::ADD_PROPERTY.text())
                .on_click(command(st, "property_template.add_property", json!(null))),
        );
    }
    // where the template's sit among a model's others, which are not the
    // template's
    card.child(
        div()
            .opacity(0.55)
            .child(section(t, words::MODEL_PROPERTIES.text(), None, false))
            .child(faint_note(t, words::ADDED_ON_EACH_MODEL.text()))
            .child(section(t, words::PHYSICAL_PROPERTIES.text(), None, false))
            .child(faint_note(t, words::WORKED_OUT_FROM_THE_MODEL.text())),
    )
}

fn faint_note(t: &Theme, text: &'static str) -> Div {
    div()
        .pl(dense(35.))
        .pb(dense(4.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(text)
}

/// A section's heading in the panel, lined up with the rows' names.
fn section(t: &Theme, text: &'static str, right: Option<AnyElement>, first: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(dense(8.))
        .h(dense(28.))
        .mt(dense(if first { 0. } else { 6. }))
        .pl(dense(35.))
        .pr(dense(10.))
        .child(crate::kit::heading(t, text))
        .children(right)
}

/// A row's name: `*` after a required one; one with no name says so in the
/// warning's colour.
fn label(t: &Theme, name: &str, required: bool, unnamed: bool) -> AnyElement {
    div()
        .flex()
        .items_center()
        .min_w_0()
        .text_color(c(if unnamed {
            t.ui.warning
        } else {
            t.ui.text_muted
        }))
        .child(div().min_w_0().truncate().child(name.to_owned()))
        .children(required.then(|| {
            div()
                .flex_none()
                .ml(px(2.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("*")
        }))
        .into_any_element()
}

/// A value as the panel shows it at rest: its text, Not set where empty.
fn value_box(t: &Theme, text: &str, chevron: bool) -> AnyElement {
    let set = !text.trim().is_empty();
    div()
        .flex_1()
        .min_w_0()
        .h(dense(24.))
        .px(dense(8.))
        .flex()
        .items_center()
        .gap(dense(6.))
        .overflow_hidden()
        .rounded(radius(6.))
        .bg(c(t.ui.bg_base))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c(if set { t.ui.text } else { t.ui.text_faint }))
                .child(if set {
                    text.trim().to_owned()
                } else {
                    words::NOT_SET.text().to_owned()
                }),
        )
        .children(chevron.then(|| ic("chevron-down", 10., t.ui.text_muted)))
        .into_any_element()
}

/// What property `i` starts as, as the panel shows a value of its kind.
fn panel_value(t: &Theme, dlg: &TemplatesDialog, i: usize, p: &TemplateProperty) -> AnyElement {
    match &p.kind {
        Kind::YesNo => {
            let on = p.starts == "yes";
            let tick = div()
                .size(dense(15.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius(4.))
                .border_1()
                .border_color(c(if on { t.ui.accent } else { t.ui.border_strong }))
                .bg(c(if on { t.ui.accent } else { t.ui.bg_base }))
                .children(on.then(|| ic("check", 11., t.ui.accent_fg)));
            let says = match p.starts.as_str() {
                "yes" => None,
                "no" => Some(words::NO.text()),
                _ => Some(words::NOT_SET.text()),
            };
            div()
                .flex()
                .items_center()
                .gap(dense(8.))
                .px(dense(8.))
                .child(tick)
                .children(says.map(|w| {
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_faint))
                        .child(w)
                }))
                .into_any_element()
        }
        Kind::Choice { .. } => value_box(t, &p.starts, true),
        Kind::Number { unit } => {
            let starts = live(dlg, &TemplateField::Starts(i), &p.starts);
            let unit = live(dlg, &TemplateField::Unit(i), unit);
            let shown = match (starts.trim(), unit.trim()) {
                ("", _) => String::new(),
                (v, "") => v.to_owned(),
                (v, u) => format!("{v} {u}"),
            };
            value_box(t, &shown, false)
        }
        Kind::Text => value_box(t, &live(dlg, &TemplateField::Starts(i), &p.starts), false),
    }
}

/// A row of the panel that a click picks for the inspector.
struct Row {
    id: String,
    picked: bool,
    read_only: bool,
    /// The lock of a core one, the grip of one of the template's own.
    slot: AnyElement,
    label: AnyElement,
    value: AnyElement,
    pick: Value,
    /// One of the template's own: dragged to another's place.
    drag: Option<RowDrag>,
}

fn row(st: &Entity<AppState>, t: &Theme, r: Row) -> AnyElement {
    let group = SharedString::from(format!("{}-g", r.id));
    let grip = r.drag.is_some();
    let mut slot = div()
        .size(dense(14.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(r.slot);
    if grip && !r.picked {
        slot = slot.invisible().group_hover(group.clone(), |s| s.visible());
    } else if r.read_only && !grip && r.id.starts_with("template-prop") {
        slot = slot.invisible();
    }
    let mut pencil = div().flex_none().child(ic(
        "pencil",
        13.,
        if r.picked {
            t.ui.accent
        } else {
            t.ui.text_muted
        },
    ));
    if r.read_only {
        pencil = pencil.invisible();
    } else if !r.picked {
        pencil = pencil
            .invisible()
            .group_hover(group.clone(), |s| s.visible());
    }
    let mut el = div()
        .id(SharedString::from(r.id.clone()))
        .group(group)
        .flex()
        .items_center()
        .gap(dense(8.))
        .h(dense(32.))
        .mx(dense(6.))
        .pl(dense(6.))
        .pr(dense(8.))
        .rounded(radius(7.))
        .border_1()
        .cursor_pointer()
        .child(slot)
        .child(
            div()
                .w(dense(LABEL_W))
                .flex_none()
                .min_w_0()
                .flex()
                .items_center()
                .child(r.label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .child(r.value),
        )
        .child(pencil)
        .on_click(command(st, "property_template.pick", r.pick));
    el = if r.picked {
        el.bg(c(t.ui.accent_bg)).border_color(c(t.ui.accent))
    } else {
        el.border_color(gpui::transparent_black())
            .hover(|h| h.bg(c(t.ui.bg_hover)))
    };
    if let Some(d) = r.drag {
        let to = d.from;
        let dropper = st.clone();
        let (bg, border) = (t.ui.bg_hover, t.ui.accent);
        el = el
            .drag_over::<RowDrag>(move |s, _, _, _| s.bg(c(bg)).border_color(c(border)))
            .on_drop::<RowDrag>(move |drag, _, cx| {
                let args = json!({ "from": drag.from, "to": to });
                dropper.update(cx, |s, cx| {
                    s.run("property_template.drop", args);
                    cx.notify();
                });
            });
        let theme = t.clone();
        el = el.on_drag(d, move |d, _, _, cx| {
            let label = d.label.clone();
            let theme = theme.clone();
            gpui::AppContext::new(cx, move |_| {
                crate::drawing_panels::StyleDragGhost::new(label, &theme)
            })
        });
    }
    el.into_any_element()
}

/// A row with nothing to pick: Title, the model's name.
fn frame(t: &Theme, slot: AnyElement, label: AnyElement, value: AnyElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(dense(8.))
        .h(dense(32.))
        .mx(dense(6.))
        .pl(dense(7.))
        .pr(dense(9.))
        .child(
            div()
                .size(dense(14.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(slot),
        )
        .child(
            div()
                .w(dense(LABEL_W))
                .flex_none()
                .min_w_0()
                .flex()
                .items_center()
                .child(label),
        )
        .child(div().flex_1().min_w_0().flex().items_center().child(value))
        .text_color(c(t.ui.text))
}

/// What is wrong, said under what it is about.
fn problem_line(t: &Theme, text: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(dense(6.))
        .min_w_0()
        .text_size(px(11.5))
        .text_color(c(t.ui.warning))
        .child(ic("warn", 12., t.ui.warning))
        .child(div().min_w_0().truncate().child(text.to_owned()))
}

// ---------------------------------------------------------------- the inspector

/// The inspector: what the row picked is set to.
fn inspector(st: &Entity<AppState>, s: &AppState, dlg: &TemplatesDialog, d: &Draft) -> AnyElement {
    let t = &s.theme;
    let ro = read_only(s, d);
    let i = dlg.selected.unwrap_or_default();
    let problems = dlg.problems_of(i);
    let content = match dlg.picked {
        Some(TemplatePick::Core(ci)) => core_inspector(st, s, dlg, d, ci, ro),
        Some(TemplatePick::Property(k)) if k < d.properties.len() => {
            own_inspector(st, s, dlg, d, k, &problems, ro)
        }
        _ => div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(dense(10.))
            .text_color(c(t.ui.text_muted))
            .child(ic("arrow-left", 16., t.ui.accent))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .line_height(px(18.))
                    .child(words::CLICK_A_PROPERTY_IN_THE_PANEL.text())
                    .child(words::TO_EDIT_IT_HERE.text()),
            ),
    };
    let (pane, scroll) = crate::controls::scroll_y("templates-inspector");
    let pane = pane
        .size_full()
        .flex()
        .flex_col()
        .px(dense(16.))
        .pt(dense(14.))
        .pb(dense(16.))
        .child(content);
    div()
        .w(dense(INSPECTOR_W))
        .flex_none()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(c(t.ui.border))
        .child(crate::controls::with_thumb(pane, scroll, true, t))
        .into_any_element()
}

fn eyebrow(t: &Theme, text: &'static str) -> Div {
    div()
        .mb(dense(6.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(text)
}

/// The inspector's heading: a tile of what it is, its name, what goes at
/// its right.
fn inspector_head(
    t: &Theme,
    icon: &'static str,
    title: &str,
    warn: bool,
    right: Vec<AnyElement>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(dense(10.))
        .mb(dense(16.))
        .child(
            div()
                .size(dense(28.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius(7.))
                .bg(c(t.ui.bg_hover))
                .child(ic(icon, 14., t.ui.text)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(if warn { t.ui.warning } else { t.ui.text_strong }))
                .child(title.to_owned()),
        )
        .children(right)
}

/// One of the inspector's fields: its label over what sets it.
fn fld(t: &Theme, label: &'static str) -> Div {
    div().flex().flex_col().gap(dense(6.)).mb(dense(16.)).child(
        div()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(c(t.ui.text_muted))
            .child(label),
    )
}

fn note(t: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(11.5))
        .line_height(px(16.))
        .text_color(c(t.ui.text_muted))
        .child(text.into())
}

/// The key drawings and the PDM read a property by.
fn key_note(t: &Theme, key: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(dense(4.))
        .min_w_0()
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(words::DRAWINGS_AND_IMBREX_READ_IT_AS.text())
        .child(
            div()
                .font_family(crate::assets::MONO)
                .text_size(px(11.5))
                .text_color(c(t.ui.accent))
                .child(format!("{{{{{key}}}}}")),
        )
}

/// Required, the switch at its right, what it means under it.
fn required_row(st: &Entity<AppState>, t: &Theme, on: bool, args: Value, ro: bool) -> AnyElement {
    let st = st.clone();
    let mut sw = div().flex_none().child(crate::controls::switch(
        "template-required",
        t,
        on,
        move |_, _, cx| {
            if ro {
                return;
            }
            let args = args.clone();
            st.update(cx, |s, cx| {
                s.run("property_template.required", args);
                cx.notify();
            })
        },
    ));
    if ro {
        sw = sw.opacity(0.5);
    }
    div()
        .flex()
        .items_center()
        .gap(dense(12.))
        .px(dense(12.))
        .py(dense(10.))
        .rounded(radius(8.))
        .bg(c(t.ui.bg_base))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(t.ui.text_strong))
                        .child(words::REQUIRED.text()),
                )
                .child(note(t, words::SET_BEFORE_A_RELEASE_A_SAVE.text())),
        )
        .child(sw)
        .into_any_element()
}

/// A small square button with an icon; `run` none, greyed, its tooltip
/// saying why (`waits`).
fn icon_button(
    st: &Entity<AppState>,
    t: &Theme,
    id: String,
    icon: &'static str,
    tip: &'static str,
    run: Option<(&'static str, Value)>,
    waits: &'static str,
) -> AnyElement {
    let theme = t.clone();
    let mut b = div()
        .id(SharedString::from(id))
        .size(dense(24.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius(6.));
    let why = run.is_none().then(|| waits.to_owned());
    b = match run {
        Some((cmd, args)) => b
            .cursor_pointer()
            .hover(|h| h.bg(c(t.ui.bg_hover)))
            .child(ic(icon, 12., t.ui.text_muted))
            .on_click(command(st, cmd, args)),
        None => b.opacity(0.4).child(ic(icon, 12., t.ui.text_muted)),
    };
    b.tooltip(move |_, cx| Tooltip::why(tip, None, why.clone(), &theme, cx))
        .into_any_element()
}

/// A core property picked: only what it starts as and Required.
fn core_inspector(
    st: &Entity<AppState>,
    s: &AppState,
    dlg: &TemplatesDialog,
    d: &Draft,
    ci: usize,
    ro: bool,
) -> Div {
    let t = &s.theme;
    let (key, name) = CORE_ROWS[ci];
    let set = &d.core[ci];
    let locked = |text: &'static str| {
        div()
            .h(dense(30.))
            .px(dense(9.))
            .flex()
            .items_center()
            .rounded(radius(7.))
            .border_1()
            .border_color(c(t.ui.border))
            .child(div().flex_1().min_w_0().truncate().child(text))
            .child(ic("lock", 12., t.ui.text_muted))
    };
    div()
        .flex()
        .flex_col()
        .child(eyebrow(t, words::EDITING_A_CORE_PROPERTY.text()))
        .child(inspector_head(t, "lock", name.text(), false, vec![]))
        .child(
            div()
                .mt(dense(-4.))
                .mb(dense(16.))
                .px(dense(11.))
                .py(dense(9.))
                .rounded(radius(8.))
                .bg(c(t.ui.bg_base))
                .min_w_0()
                .text_size(px(12.))
                .line_height(px(17.))
                .child(words::A_CORE_PROPERTY_EVERY_MODEL_HAS.text()),
        )
        .child(
            fld(t, words::NAME.text())
                .child(locked(name.text()))
                .child(key_note(t, key)),
        )
        .child(fld(t, words::KIND.text()).child(locked(words::TEXT.text())))
        .child(
            fld(t, words::STARTS_AS.text())
                .child(text_box(
                    st,
                    s,
                    dlg,
                    TextBox {
                        field: TemplateField::CoreStarts(ci),
                        kept: &set.starts,
                        empty: words::NOT_SET.text(),
                        edit: json!({ "field": "starts", "core": key }),
                        id: format!("template-core-starts-{key}"),
                        read_only: ro,
                        warn: false,
                        title: false,
                        suffix: None,
                    },
                ))
                .child(note(t, words::WHAT_A_MODEL_TAKING_THE_TEMPLATE.text())),
        )
        .child(required_row(
            st,
            t,
            set.required,
            json!({ "core": key }),
            ro,
        ))
}

/// One of the template's own picked: everything it is set to.
#[allow(clippy::too_many_lines)]
fn own_inspector(
    st: &Entity<AppState>,
    s: &AppState,
    dlg: &TemplatesDialog,
    d: &Draft,
    i: usize,
    problems: &[TemplateProblem],
    ro: bool,
) -> Div {
    let t = &s.theme;
    let p = &d.properties[i];
    let problem = |spot: TemplateSpot| {
        problems
            .iter()
            .find(|x| x.spot == spot)
            .map(|x| x.text.clone())
    };
    let name = live(dlg, &TemplateField::Property(i), &p.name);
    let named = !name.trim().is_empty();
    let icon = match p.kind {
        Kind::Text => "label",
        Kind::Number { .. } => "dimension",
        Kind::Choice { .. } => "layers",
        Kind::YesNo => "checkbox",
    };
    let last = d.properties.len() - 1;
    let moves: Vec<AnyElement> = if ro {
        vec![]
    } else {
        vec![
            icon_button(
                st,
                t,
                "template-up".into(),
                "chevron-up",
                words::MOVE_UP.text(),
                (i > 0).then(|| ("property_template.move", json!({ "index": i, "by": -1 }))),
                words::IT_IS_THE_FIRST.text(),
            ),
            icon_button(
                st,
                t,
                "template-down".into(),
                "chevron-down",
                words::MOVE_DOWN.text(),
                (i < last).then(|| ("property_template.move", json!({ "index": i, "by": 1 }))),
                words::IT_IS_THE_LAST.text(),
            ),
        ]
    };
    let title = if named {
        name.trim().to_owned()
    } else {
        property_label(p)
    };
    let mut col = div()
        .flex()
        .flex_col()
        .child(eyebrow(t, words::EDITING_A_TEMPLATE_PROPERTY.text()))
        .child(inspector_head(t, icon, &title, !named, moves));
    // its name, and the key drawings read it by
    let name_problem = problem(TemplateSpot::PropertyName(i));
    let mut f = fld(t, words::NAME.text()).child(text_box(
        st,
        s,
        dlg,
        TextBox {
            field: TemplateField::Property(i),
            kept: &p.name,
            empty: words::TYPE_A_NAME.text(),
            edit: json!({ "field": "property", "index": i }),
            id: format!("template-prop-name-{i}"),
            read_only: ro,
            warn: name_problem.is_some(),
            title: false,
            suffix: None,
        },
    ));
    match (&name_problem, cad_core::properties::key_for(&name)) {
        (Some(why), _) => f = f.child(problem_line(t, &why.render())),
        (None, Some(key)) => f = f.child(key_note(t, &key)),
        (None, None) => {}
    }
    col = col.child(f);
    // its kind: one of four
    let chosen = match p.kind {
        Kind::Text => "text",
        Kind::Number { .. } => "number",
        Kind::Choice { .. } => "choice",
        Kind::YesNo => "yes_no",
    };
    let segments: Vec<Segment<&'static str>> = [
        ("text", words::TEXT.text()),
        ("number", words::NUMBER.text()),
        ("choice", words::CHOICE.text()),
        ("yes_no", words::YES_OR_NO.text()),
    ]
    .into_iter()
    .map(|(v, l)| {
        let seg = Segment::new(v, l);
        if ro { seg.waits(READ_ONLY.text()) } else { seg }
    })
    .collect();
    let kst = st.clone();
    let mut f = fld(t, words::KIND.text()).child(crate::controls::segmented(
        "template-kind",
        t,
        Tone::Subtle,
        segments,
        Some(&chosen),
        move |v, _, cx| {
            kst.update(cx, |s, cx| {
                s.run("property_template.kind", json!({ "index": i, "kind": v }));
                cx.notify();
            })
        },
    ));
    match p.kind {
        Kind::Text => f = f.child(note(t, words::ANY_TEXT_IT_MAY_NAME_VARIABLES.text())),
        Kind::YesNo => f = f.child(note(t, words::A_TICK_ON_THE_MODEL.text())),
        _ => {}
    }
    col = col.child(f);
    // a Number's unit, a Choice's list
    match &p.kind {
        Kind::Number { unit } => {
            col = col.child(
                fld(t, words::UNIT.text())
                    .child(text_box(
                        st,
                        s,
                        dlg,
                        TextBox {
                            field: TemplateField::Unit(i),
                            kept: unit,
                            empty: words::NONE.text(),
                            edit: json!({ "field": "unit", "index": i }),
                            id: format!("template-unit-{i}"),
                            read_only: ro,
                            warn: false,
                            title: false,
                            suffix: None,
                        },
                    ))
                    .child(note(t, words::SHOWN_AFTER_THE_VALUE_AS_IN.text())),
            );
        }
        Kind::Choice { choices } => {
            let mut f = fld(t, words::CHOICES.text());
            let mut list = div().flex().flex_col().gap(dense(4.));
            for (n, choice) in choices.iter().enumerate() {
                let mut r = div().flex().items_center().gap(dense(4.)).child(
                    div().flex_1().min_w_0().child(text_box(
                        st,
                        s,
                        dlg,
                        TextBox {
                            field: TemplateField::Choice(i, n),
                            kept: choice,
                            empty: words::A_CHOICE.text(),
                            edit: json!({ "field": "choice", "index": i, "choice": n }),
                            id: format!("template-choice-{i}-{n}"),
                            read_only: ro,
                            warn: false,
                            title: false,
                            suffix: None,
                        },
                    )),
                );
                if !ro {
                    r = r.child(icon_button(
                        st,
                        t,
                        format!("template-choice-x-{i}-{n}"),
                        "x",
                        words::REMOVE.text(),
                        Some((
                            "property_template.remove_choice",
                            json!({ "index": i, "choice": n }),
                        )),
                        "",
                    ));
                }
                list = list.child(r);
            }
            f = f.child(list);
            if !ro {
                f = f.child(
                    div()
                        .id("template-add-choice")
                        .flex()
                        .items_center()
                        .gap(dense(7.))
                        .h(dense(28.))
                        .px(dense(8.))
                        .rounded(radius(6.))
                        .cursor_pointer()
                        .text_color(c(t.ui.text_muted))
                        .hover(|h| h.bg(c(t.ui.bg_hover)).text_color(c(t.ui.text)))
                        .child(ic("plus", 12., t.ui.text_muted))
                        .child(words::ADD_CHOICE.text())
                        .on_click(command(
                            st,
                            "property_template.add_choice",
                            json!({ "index": i }),
                        )),
                );
            }
            if let Some(why) = problem(TemplateSpot::Choices(i)) {
                f = f.child(problem_line(t, &why.render()));
            }
            col = col.child(f);
        }
        _ => {}
    }
    // what it starts as, in its kind's own control
    let mut f = fld(t, words::STARTS_AS.text());
    let starts_problem = problem(TemplateSpot::Starts(i));
    f = match &p.kind {
        Kind::Text | Kind::Number { .. } => f.child(text_box(
            st,
            s,
            dlg,
            TextBox {
                field: TemplateField::Starts(i),
                kept: &p.starts,
                empty: words::NOT_SET.text(),
                edit: json!({ "field": "starts", "index": i }),
                id: format!("template-starts-{i}"),
                read_only: ro,
                warn: starts_problem.is_some(),
                title: false,
                suffix: match &p.kind {
                    Kind::Number { unit } if !unit.trim().is_empty() => {
                        Some(unit.trim().to_owned())
                    }
                    _ => None,
                },
            },
        )),
        Kind::Choice { .. } => {
            let open = st.clone();
            let set = !p.starts.is_empty();
            let mut b = div()
                .id(SharedString::from(format!("template-starts-{i}")))
                .h(dense(30.))
                .px(dense(9.))
                .flex()
                .items_center()
                .gap(dense(8.))
                .rounded(radius(7.))
                .bg(c(t.ui.bg_base))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(if set {
                            t.ui.text_strong
                        } else {
                            t.ui.text_faint
                        }))
                        .child(if set {
                            p.starts.clone()
                        } else {
                            words::NOT_SET.text().into()
                        }),
                )
                .child(ic("chevron-down", 10., t.ui.text_muted));
            if !ro {
                b = b
                    .cursor_pointer()
                    .hover(|h| h.bg(c(t.ui.bg_hover)))
                    .on_click(move |ev, _, cx| {
                        let at = (f32::from(ev.position().x), f32::from(ev.position().y));
                        open.update(cx, |s, cx| {
                            s.open_template_starts_menu(i, at);
                            cx.notify();
                        })
                    });
            }
            f.child(b)
        }
        Kind::YesNo => {
            let chosen = p.starts.clone();
            let segments: Vec<Segment<String>> = [
                ("", words::NOT_SET.text()),
                ("yes", words::YES.text()),
                ("no", words::NO.text()),
            ]
            .into_iter()
            .map(|(v, l)| {
                let seg = Segment::new(v.to_owned(), l);
                if ro { seg.waits(READ_ONLY.text()) } else { seg }
            })
            .collect();
            let yst = st.clone();
            f.child(crate::controls::segmented(
                "template-starts-yes-no",
                t,
                Tone::Subtle,
                segments,
                Some(&chosen),
                move |v, _, cx| {
                    yst.update(cx, |s, cx| {
                        s.run(
                            "property_template.starts",
                            json!({ "index": i, "value": v }),
                        );
                        cx.notify();
                    })
                },
            ))
        }
    };
    if let Some(why) = starts_problem {
        f = f.child(problem_line(t, &why.render()));
    }
    col = col.child(f.child(note(t, words::WHAT_A_MODEL_TAKING_THE_TEMPLATE_2.text())));
    col = col.child(required_row(st, t, p.required, json!({ "index": i }), ro));
    if !ro {
        col = col.child(
            div()
                .id("template-delete-property")
                .mt(dense(18.))
                .ml(dense(-8.))
                .h(dense(30.))
                .px(dense(8.))
                .flex()
                .items_center()
                .gap(dense(7.))
                .rounded(radius(7.))
                .cursor_pointer()
                .text_color(c(t.ui.error))
                .font_weight(FontWeight::MEDIUM)
                .hover(|h| h.bg(c(t.ui.bg_hover)))
                .child(ic("trash", 13., t.ui.error))
                .child(words::DELETE_PROPERTY.text())
                .on_click(command(
                    st,
                    "property_template.delete_property",
                    json!({ "index": i }),
                )),
        );
    }
    col
}

// ---------------------------------------------------------------- typing

/// A text the inspector or the header sets.
struct TextBox<'a> {
    field: TemplateField,
    kept: &'a str,
    /// What it says while it is empty.
    empty: &'static str,
    /// `property_template.edit`'s args: where typing starts.
    edit: Value,
    id: String,
    read_only: bool,
    /// Ringed in the warning's colour: what it holds is a problem.
    warn: bool,
    /// The template's name, at a heading's size.
    title: bool,
    /// A Number's unit after what it starts as.
    suffix: Option<String>,
}

/// A text at rest (a click types in it) or being typed.
fn text_box(st: &Entity<AppState>, s: &AppState, dlg: &TemplatesDialog, b: TextBox) -> AnyElement {
    let t = &s.theme;
    let size = if b.title { 16. } else { 12.5 };
    if !b.read_only {
        dlg.tab_order.add(
            FORM,
            b.field.clone(),
            "property_template.edit",
            b.edit.clone(),
        );
    }
    if let Some(buf) = dlg.typing_in(&b.field) {
        let f = field(st, s, dlg, buf, size).h(dense(if b.title { 34. } else { 30. }));
        let f = if b.title {
            f.flex_1().ml(dense(-8.))
        } else {
            f.w_full()
        };
        let f = match b.suffix {
            Some(u) => f.child(div().flex_none().text_color(c(t.ui.text_muted)).child(u)),
            None => f,
        };
        return f.into_any_element();
    }
    let set = !b.kept.trim().is_empty();
    let mut el = div()
        .id(SharedString::from(b.id))
        .h(dense(if b.title { 34. } else { 30. }))
        .px(dense(9.))
        .flex()
        .items_center()
        .gap(dense(6.))
        .min_w_0()
        .overflow_hidden()
        .rounded(radius(7.))
        .border_1()
        .text_size(px(size))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c(match (set, b.warn) {
                    (true, _) => t.ui.text_strong,
                    (false, true) => t.ui.warning,
                    (false, false) => t.ui.text_faint,
                }))
                .child(if set {
                    b.kept.trim().to_owned()
                } else {
                    b.empty.to_owned()
                }),
        )
        .children(
            b.suffix
                .map(|u| div().flex_none().text_color(c(t.ui.text_muted)).child(u)),
        );
    el = if b.title {
        el.flex_1()
            .ml(dense(-8.))
            .font_weight(FontWeight::SEMIBOLD)
            .border_color(if b.warn {
                c(t.ui.warning).into()
            } else {
                gpui::transparent_black()
            })
    } else {
        el.w_full()
            .bg(c(if b.read_only {
                t.ui.bg_elevated
            } else {
                t.ui.bg_base
            }))
            .border_color(if b.warn {
                c(t.ui.warning).into()
            } else if b.read_only {
                c(t.ui.border).into()
            } else {
                gpui::transparent_black()
            })
    };
    if !b.read_only {
        let border = t.ui.border;
        el = el
            .cursor(gpui::CursorStyle::IBeam)
            .hover(move |h| h.border_color(c(border)))
            .on_click(command(st, "property_template.edit", b.edit));
    }
    el.into_any_element()
}

/// A field being typed in the dialog: its text and caret, framed in the
/// accent; a press puts the caret where it lands.
fn field(
    st: &Entity<AppState>,
    s: &AppState,
    dlg: &TemplatesDialog,
    buf: &crate::text_field::TextField,
    size: f32,
) -> gpui::Stateful<Div> {
    let t = &s.theme;
    let cell = dlg.edit_box.clone();
    let probe = gpui::canvas(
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
    .size_full();
    let f = div()
        .relative()
        .min_w_0()
        .px(dense(8.))
        .flex()
        .items_center()
        .gap(dense(6.))
        .overflow_hidden()
        .rounded(radius(7.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.accent))
        .text_size(px(size))
        .text_color(c(t.ui.text_strong))
        .child(probe);
    let mouse = crate::field_mouse::Mouse::new(
        st,
        &buf.shown(),
        crate::assets::SANS,
        size,
        crate::field_mouse::buf(|s| {
            s.property_templates
                .as_mut()
                .and_then(|d| d.typing.as_mut())
                .map(|(_, b)| b)
        }),
        |_| {},
    );
    let f = f.child(
        div()
            .flex_1()
            .min_w_0()
            .child(mouse.wrap(crate::drawing_panels::typed_text(t, buf))),
    );
    mouse.on(f.id("template-field"))
}

// ---------------------------------------------------------------- the rest

/// No templates yet.
fn empty(st: &Entity<AppState>, t: &Theme) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(dense(12.))
        .child(
            div()
                .size(dense(52.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius(14.))
                .bg(c(t.ui.bg_base))
                .child(ic("tag", 22., t.ui.text_muted)),
        )
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::NO_TEMPLATES_YET.text()),
        )
        .child(
            div()
                .w(dense(400.))
                .min_w_0()
                .text_center()
                .line_height(px(19.))
                .text_color(c(t.ui.text_muted))
                .child(words::A_TEMPLATE_IS_A_NAMED_LIST.text()),
        )
        .child(crate::file_views::button(
            st,
            t,
            "templates-new-first".into(),
            words::NEW_TEMPLATE.text(),
            None,
            true,
            ("property_template.new", json!({ "shared": false })),
        ))
        .into_any_element()
}

/// What Save would do, or the problems it waits for, a click on one going
/// to it; [Cancel] [Save].
fn foot(st: &Entity<AppState>, s: &AppState, dlg: &TemplatesDialog) -> Div {
    let t = &s.theme;
    let problems = dlg.problems();
    let changes = dlg.changes();
    let mut sum = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(dense(8.))
        .overflow_hidden()
        .text_size(px(12.))
        .text_color(c(t.ui.text_muted));
    if !problems.is_empty() {
        sum = sum.child(ic("warn", 13., t.ui.warning)).child(
            div()
                .flex_none()
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(t.ui.warning))
                .child(match problems.len() {
                    n => words::fix_n_problems_to_save(&n).to_string(),
                }),
        );
        for (k, (ti, p)) in problems.iter().take(3).enumerate() {
            let d = &dlg.list[*ti];
            let at = match p.spot {
                TemplateSpot::Name => None,
                TemplateSpot::PropertyName(i)
                | TemplateSpot::Choices(i)
                | TemplateSpot::Starts(i) => Some(i),
            };
            let place = match at.and_then(|i| d.properties.get(i)) {
                Some(prop) => format!("{} › {}", d.label(), property_label(prop)),
                None => d.label(),
            };
            let args = match at {
                Some(i) => json!({ "template": ti, "index": i }),
                None => json!({ "template": ti }),
            };
            sum = sum.child(
                div()
                    .id(SharedString::from(format!("template-problem-{k}")))
                    .flex_none()
                    .max_w(dense(300.))
                    .h(dense(24.))
                    .px(dense(10.))
                    .flex()
                    .items_center()
                    .rounded(px(12.))
                    .bg(c(t.ui.bg_base))
                    .border_1()
                    .border_color(c(t.ui.warning))
                    .cursor_pointer()
                    .hover(|h| h.bg(c(t.ui.bg_hover)))
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(cad_words::app::label_value(&place, p.text.clone()).to_string()),
                    )
                    .on_click(command(st, "property_template.pick", args)),
            );
        }
    } else if let Some(why) = &dlg.error {
        sum = sum.child(ic("warn", 13., t.ui.error)).child(
            div()
                .min_w_0()
                .truncate()
                .text_color(c(t.ui.error))
                .child(crate::kit::Said::said(why)),
        );
    } else if !changes.is_empty() {
        sum = sum.child(dot(t)).child(
            div()
                .min_w_0()
                .truncate()
                .child(changes.join(cad_words::app::CLAUSE_SEPARATOR.text())),
        );
    } else {
        sum = sum.child(words::NO_CHANGES.text());
    }
    let waits =
        (!problems.is_empty()).then(|| words::WAITS_FOR_THE_PROBLEMS_TO_BE.text().to_owned());
    div()
        .flex()
        .items_center()
        .gap(dense(8.))
        .h(dense(56.))
        .px(dense(16.))
        .border_t_1()
        .border_color(c(t.ui.border))
        .child(sum)
        .child(crate::file_views::button(
            st,
            t,
            "templates-cancel".into(),
            cad_words::app::CANCEL.text(),
            Some(words::ESC.text()),
            false,
            ("property_template.cancel", json!(null)),
        ))
        .child(crate::file_views::button_waiting(
            st,
            t,
            "templates-save".into(),
            &dlg.save_label(),
            Some("↵"),
            true,
            ("property_template.save", json!(null)),
            waits,
        ))
}
