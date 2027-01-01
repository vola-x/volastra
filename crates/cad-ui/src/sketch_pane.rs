//! A sketch tool's pane: bottom left of the
//! view in a part tool's card (`feature_overlay::tool_card`), its keys
//! bottom right (`feature_overlay::keys_card`), drawn from what the tool
//! says (`tools::Pane`): a box of picks for each of its inputs
//! (`pick_box`: ringed while clicks in the view go into it, a click on
//! it sending them there, each entry's × taking it out), its values (the
//! tool's own fields, typed as any sketch tool's: a click on one types
//! it, Tab the next, Enter OK), its switches, and parts under headings of
//! their own (`tools::PaneGroup`: the Bridge's Start and End, each its box,
//! one of several, its values and switches). The
//! sketch patterns and the Bridge have one; the tool's values then show
//! here, not by the pointer.

use crate::app_state::AppState;
use crate::feature_overlay::{
    Keys, card_list, keys_card, stop, tool_card, tool_section, tool_section_of,
};
use crate::kit::c;
use crate::pick_box::{PickEntry, pick_box};
use crate::sketch_edit::{Editor, geo_name, point_name};
use crate::targets::Named as _;
use cad_core::units::Quantity;
use cad_sketch::GeoId;
use cad_sketch::items::SketchItem;
use cad_sketch::tools::{Field, FieldKind, PaneBox, PaneOneOf, PaneSwitch};
use cad_theme::Theme;
use cad_words::ui::sketch_pane as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::{Value, json};

/// The pane and its keys, where the running tool has one.
pub fn pane(state: &Entity<AppState>, app: &AppState, e: &Editor) -> Vec<AnyElement> {
    let Some(p) = e.pane() else {
        return vec![];
    };
    let t = &app.theme;
    // its sections, which scroll between the header and the buttons where
    // they are taller than the view
    let mut card = div().flex().flex_col();
    // the words typed, first: the Text tool's, a
    // template's name, never under a list that can be long
    if let Some(words) = &p.text {
        card = card.child(tool_section(
            state,
            app,
            t,
            "sketch-pane-text",
            words.label,
            div().flex().flex_col().child(words_box(state, e, t, words)),
        ));
    }
    // where Save as Template keeps it
    let places = p.choices.iter().find(|ch| ch.id == "to");
    if let Some(to) = places {
        card = card.child(tool_section(
            state,
            app,
            t,
            "sketch-pane-save-to",
            to.label,
            save_to(state, app, e, to, &p),
        ));
    }
    for b in &p.boxes {
        card = card.child(tool_section_of(
            state,
            app,
            t,
            section_key(b.id),
            b.title.text(),
            (b.items.len() > TALL).then_some(b.items.len()),
            div().flex().flex_col().child(pane_box(state, e, t, b)),
        ));
    }
    let fields = e.fields();
    // the parts under headings of their own, each its box, one of several,
    // values and switches (the Bridge's Start and End)
    for g in &p.groups {
        let mut body = div().flex().flex_col().gap(crate::kit::dense(4.));
        for b in &g.boxes {
            body = body.child(pane_box(state, e, t, b));
        }
        for ch in &g.choices {
            body = body.child(one_of_row(state, t, ch));
        }
        for &i in &g.fields {
            if let Some(f) = fields.get(i) {
                body = body.child(field_row(state, e, t, i, f));
            }
        }
        for s in &g.switches {
            body = body.child(switch(state, t, s));
        }
        card = card.child(tool_section(
            state,
            app,
            t,
            group_key(g.id),
            g.title.text(),
            body,
        ));
    }
    // Insert Sketch Entity's templates
    if let Some(list) = &p.list {
        card = card.child(tool_section(
            state,
            app,
            t,
            "sketch-pane-insert",
            words::ENTITY.text(),
            entity_list(state, app, e, list),
        ));
    }
    // what is wrong, in a sentence of its own
    let warning_box = |w: &cad_words::Text| {
        div()
            .px(crate::kit::dense(8.))
            .py(crate::kit::dense(6.))
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.warning_bg))
            .text_size(px(11.5))
            .text_color(c(t.ui.text_strong))
            .min_w_0()
            .child(w.render().into_owned())
    };
    // its font and style: the family in its own letters,
    // what is wrong with it under it, its styles a menu
    let font = p.choices.iter().find(|ch| ch.id == "font");
    if let Some(font) = font {
        let mut body = div()
            .flex()
            .flex_col()
            .gap(crate::kit::dense(6.))
            .child(font_button(state, app, font, p.warning.is_some()));
        if let Some(w) = &p.warning {
            body = body.child(warning_box(w));
        }
        if let Some(style) = p.choices.iter().find(|ch| ch.id == "style") {
            body = body.child(style_row(state, app, &font.value, style));
        }
        card = card.child(tool_section(
            state,
            app,
            t,
            "sketch-pane-font",
            font.label,
            body,
        ));
    }
    // a copy of a template: where the template is kept, and what can be done
    // to it; one of the organisation's: its version, a
    // select of the others
    if let Some(kept) = p.choices.iter().find(|ch| ch.id == "template") {
        let version = p.choices.iter().find(|ch| ch.id == "version");
        card = card.child(tool_section(
            state,
            app,
            t,
            "sketch-pane-template",
            words::TEMPLATE.text(),
            template_section(state, app, e, kept, version),
        ));
    }
    // what is wrong where there is no font to say it under (a template's
    // file not written)
    if let (None, Some(w)) = (font, &p.warning) {
        card = card.child(
            div()
                .px(crate::kit::dense(12.))
                .pb(crate::kit::dense(8.))
                .child(warning_box(w)),
        );
    }
    // what OK will do (the file Save as Template writes)
    if let Some(n) = p.note.as_ref().filter(|_| places.is_none()) {
        card = card.child(
            div()
                .px(crate::kit::dense(12.))
                .pb(crate::kit::dense(8.))
                .min_w_0()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(n.render().into_owned()),
        );
    }
    // the values no part has
    let grouped = |i: usize| p.groups.iter().any(|g| g.fields.contains(&i));
    let mut values = div().flex().flex_col();
    let mut any = false;
    for (i, f) in fields.iter().enumerate().filter(|(i, _)| !grouped(*i)) {
        values = values.child(field_row(state, e, t, i, f));
        any = true;
    }
    for s in &p.switches {
        values = values.child(switch(state, t, s));
    }
    if any || !p.switches.is_empty() {
        card = card.child(tool_section(
            state,
            app,
            t,
            "sketch-pane-values",
            words::PARAMETERS.text(),
            values,
        ));
    }
    // OK waits for the first box, and for any part's box that stands for
    // nothing yet (a Bridge's end not placed)
    let ok_why = p
        .boxes
        .first()
        .filter(|b| b.items.is_empty())
        .or_else(|| {
            p.groups
                .iter()
                .flat_map(|g| &g.boxes)
                .find(|b| b.items.is_empty() && b.fallback.is_none())
        })
        .map(|b| b.waiting.to_owned());
    // what a click does, as the box taking clicks says
    // (by its id: a pattern's axis box is its centre or its direction)
    let click = match p.boxes.iter().find(|b| b.active).map(|b| (b.id, b.picks)) {
        _ if p.click.is_some() => p.click.map_or("", |m| m.text()),
        Some(("axis", picks)) if picks == cad_tools::Picks::CENTRE => words::PICK_THE_CENTRE.text(),
        Some(("axis", _)) => words::PICK_THE_DIRECTION.text(),
        Some(("origin", _)) => words::PICK_THE_POINT_IT_IS_PLACED.text(),
        Some(("curves", _)) => words::ADD_OR_TAKE_OUT_A_CURVE.text(),
        _ if p.text.is_some() => words::PLACE_THE_TEXT.text(),
        _ => words::ADD_OR_TAKE_OUT_A_CURVE.text(),
    };
    let keys: Keys = vec![
        (
            cad_words::app::OK.text(),
            Some(crate::command_bar::OK_KEYS.text().to_owned()),
        ),
        (
            cad_words::app::CANCEL.text(),
            app.key_label("sketch.cancel"),
        ),
        (click, Some(words::CLICK.text().into())),
        (
            match p.tab {
                Some(tab) if e.entry.is_none() => tab.text(),
                _ => words::NEXT_VALUE.text(),
            },
            Some(words::TAB.text().into()),
        ),
    ];
    let card = {
        let title = p.title.to_owned();
        let shell = tool_card(state, app, p.icon, title, p.editing, None).child(card_list(
            "sketch-pane-sections",
            t,
            card,
        ));
        // a panel filled in as a form has its buttons; a
        // drawing tool's OK is its keys card's
        if e.tool_kind() == Some(crate::app_state::SketchTool::SaveTemplate) {
            shell.child(buttons(state, t, ok_why.clone()))
        } else {
            shell
        }
    };
    // the font list beside the card, open
    let list = app
        .font_list
        .as_ref()
        .filter(|_| p.choices.iter().any(|ch| ch.id == "font"))
        .map(|_| {
            let current = p
                .choices
                .iter()
                .find(|ch| ch.id == "font")
                .map(|ch| ch.value.clone())
                .unwrap_or_default();
            font_list(state, app, current)
        });
    // a sketch entity selected: each change kept at once, no OK
    if e.tool_kind().is_none() {
        return std::iter::once(card_at(app, card)).chain(list).collect();
    }
    std::iter::once(card_at(app, card))
        .chain([keys_card(
            state,
            t,
            &keys,
            "sketch.tool_ok",
            "sketch.cancel",
            ok_why,
        )])
        .chain(list)
        .collect()
}

/// Save as Template's places: a row each with its icon, the one
/// picked ringed, and what it means under them.
fn save_to(
    state: &Entity<AppState>,
    app: &AppState,
    e: &Editor,
    to: &cad_sketch::tools::PaneChoice,
    p: &cad_sketch::tools::Pane,
) -> gpui::Div {
    use cad_sketch::tools::SaveTo;
    let t = &app.theme;
    let waits = app.imbrex_template_waits();
    let mut list = div()
        .flex()
        .flex_col()
        .p(px(1.))
        .gap(px(1.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base));
    for place in SaveTo::ALL {
        let (icon, label) = match place {
            // a template's own tab has no part to keep one in
            SaveTo::Part if !e.keeps_templates => continue,
            SaveTo::Part => ("part", words::THIS_PART),
            SaveTo::Folder => ("folder", words::MY_TEMPLATES),
            SaveTo::Imbrex => ("dock-pdm", words::IMBREX),
        };
        let on = to.value == place.id();
        let why = waits.clone().filter(|_| place == SaveTo::Imbrex);
        let faint = why.is_some();
        let st = state.clone();
        list = list.child(
            div()
                .id(gpui::SharedString::from(format!("save-to-{}", place.id())))
                .h(crate::kit::dense(28.))
                .px(crate::kit::dense(8.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .rounded(crate::kit::radius(5.))
                .border_1()
                .border_color(c(if on {
                    t.ui.accent
                } else {
                    cad_theme::Rgba::default()
                }))
                .when(on, |d| d.bg(c(t.ui.bg_selected)))
                .when(!on && !faint, |d| d.hover(|s| s.bg(c(t.ui.bg_hover))))
                .when(!faint, |d| d.cursor_pointer())
                .when_some(why, |d, why| {
                    let (theme, why) = (t.clone(), why.render().into_owned());
                    d.tooltip(move |_, cx| {
                        let why = Some(why.clone());
                        crate::kit::Tooltip::why(label.text(), None, why, &theme, cx)
                    })
                })
                .text_size(px(12.5))
                .text_color(c(if faint { t.ui.text_faint } else { t.ui.text }))
                .child(crate::kit::ic(
                    icon,
                    14.,
                    if faint {
                        t.ui.text_faint
                    } else {
                        t.ui.text_muted
                    },
                ))
                .child(div().flex_1().min_w_0().truncate().child(label.text()))
                .on_mouse_down(MouseButton::Left, stop)
                .on_click(move |_, _, cx| {
                    if faint {
                        return;
                    }
                    st.update(cx, |s, cx| {
                        s.run(
                            "sketch.tool_option",
                            json!({ "name": "to", "value": place.id() }),
                        );
                        cx.notify();
                    });
                })
                .named(move || format!("save-to/{}", place.id())),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(6.))
        .child(list)
        .children(p.note.as_ref().map(|n| muted(t, n.render().into_owned())))
        // someone who is signed in learns whom to ask
        .children(
            waits
                .filter(|_| app.pdm.online())
                .map(|w| muted(t, w.render().into_owned())),
        )
        .children((to.value == SaveTo::Imbrex.id()).then(|| {
            let name = p.text.as_ref().map_or("", |x| x.value.trim());
            to_imbrex(state, app, e, name, p.changed.as_ref(), true)
        }))
}

/// What saving `name` to Imbrex makes: a new template, or the next
/// version of the one there, with what it changes.
fn to_imbrex(
    state: &Entity<AppState>,
    app: &AppState,
    e: &Editor,
    name: &str,
    changed: Option<&cad_sketch::tools::PaneText>,
    may_rename: bool,
) -> gpui::Div {
    let t = &app.theme;
    let col = div().flex().flex_col().gap(crate::kit::dense(6.));
    let Some(there) = app.imbrex_template(name) else {
        return col.child(muted(t, words::EVERYONE_CAN_USE_IT.text().into()));
    };
    let next = there.revision + 1;
    let st = state.clone();
    col.child(muted(
        t,
        words::saves_version_n_of_name(&next, &there.body.name).to_string(),
    ))
    .children(may_rename.then(|| {
        div()
            .id("sketch-pane-new-template")
            .min_w_0()
            .truncate()
            .text_size(px(11.5))
            .text_color(c(t.ui.accent))
            .cursor_pointer()
            .child(words::SAVE_AS_A_NEW_TEMPLATE.text())
            .on_mouse_down(MouseButton::Left, stop)
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("part_template.new_name", Value::Null);
                    cx.notify();
                });
            })
            .named(|| "button/new-template".to_owned())
    }))
    .children(changed.map(|w| {
        div()
            .flex()
            .flex_col()
            .child(crate::kit::heading(t, w.label))
            .child(words_box(state, e, t, w))
    }))
}

/// A sentence under what it explains.
fn muted(t: &Theme, text: String) -> gpui::Div {
    div()
        .min_w_0()
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(text)
}

/// A copy's Template section: where its template is kept, said with the
/// icon the lists have for it, and what can be done.
fn template_section(
    state: &Entity<AppState>,
    app: &AppState,
    e: &Editor,
    kept: &cad_sketch::tools::PaneChoice,
    version: Option<&cad_sketch::tools::PaneChoice>,
) -> gpui::Div {
    use cad_words::ui::app_part_templates as own;
    let t = &app.theme;
    let copy = e.selected_entity().and_then(|en| match &en.source {
        cad_sketch::EntitySource::Template { key, .. } => e.model.state.templates.get(key),
        cad_sketch::EntitySource::Text { .. } => None,
    });
    let said = |icon: &'static str, text: String| {
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .text_size(px(12.5))
            .text_color(c(t.ui.text))
            .child(crate::kit::ic(icon, 14., t.ui.text_muted))
            .child(div().flex_1().min_w_0().truncate().child(text))
    };
    let body = div().flex().flex_col().gap(crate::kit::dense(6.));
    // a drawing's sketch has no part to keep a template in
    let local = || {
        e.keeps_templates.then(|| {
            wide(
                state,
                t,
                "part",
                words::MAKE_LOCAL_COPY.text(),
                "part_template.local",
                Value::Null,
            )
        })
    };
    match (kept.value.as_str(), copy) {
        ("part", Some(copy)) => {
            let n = app
                .active()
                .and_then(|d| d.part_template(&copy.uid))
                .map_or(0, |t| t.uses);
            body.child(said(
                "part",
                words::in_this_part(&crate::app_part_templates::uses(n)).to_string(),
            ))
            .child(wide(
                state,
                t,
                "sketch",
                own::EDIT_TEMPLATE.text(),
                "part_template.edit",
                json!({ "uid": copy.uid }),
            ))
            .child(wide(
                state,
                t,
                "folder",
                own::SAVE_TO_MY_TEMPLATES.text(),
                "part_template.write",
                json!({ "uid": copy.uid }),
            ))
            .children(share_part(state, app, e, &copy.name))
        }
        ("folder", _) => body
            .child(said("folder", words::FROM_MY_TEMPLATES.text().into()))
            .children(
                e.keeps_templates
                    .then(|| muted(t, words::OTHER_PARTS_CAN_USE.text().into())),
            )
            .children(local())
            .children(app.file_saved_again().map(|(path, n, _)| {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                let said = words::update_n_copies(&n).to_string();
                let does = ("part_template.update", Value::Null);
                let update = wide_as(state, t, None, said, false, does, None);
                div()
                    .flex()
                    .flex_col()
                    .gap(crate::kit::dense(6.))
                    .child(
                        muted(t, words::file_has_been_saved_again(&file).to_string())
                            .text_color(c(t.ui.text)),
                    )
                    .child(update)
            })),
        _ => body
            .children(version.map(|v| versions(state, app, v)))
            .children(local()),
    }
}

/// A button the width of its section, its icon before its words.
fn wide(
    state: &Entity<AppState>,
    t: &Theme,
    icon: &'static str,
    text: &'static str,
    command: &'static str,
    args: Value,
) -> AnyElement {
    let does = (command, args);
    wide_as(state, t, Some(icon), text.to_owned(), false, does, None)
}

/// [`wide`], filled where it is the `primary` one, greyed while it `waits`
/// (why, in its tooltip).
fn wide_as(
    state: &Entity<AppState>,
    t: &Theme,
    icon: Option<&'static str>,
    text: String,
    primary: bool,
    (command, args): (&'static str, Value),
    waits: Option<String>,
) -> AnyElement {
    let st = state.clone();
    let name = format!("button/{text}");
    let b = div()
        .id(gpui::SharedString::from(format!("sketch-pane-{command}")))
        .h(crate::kit::dense(28.))
        .px(crate::kit::dense(10.))
        .flex()
        .items_center()
        .justify_center()
        .gap(crate::kit::dense(8.))
        .rounded(crate::kit::radius(6.))
        .text_size(px(12.5))
        .children(icon.map(|i| crate::kit::ic(i, 14., t.ui.text_muted)))
        .child(div().min_w_0().truncate().child(text.clone()))
        .on_mouse_down(MouseButton::Left, stop);
    let b = if primary {
        b.bg(c(t.ui.accent))
            .text_color(c(t.ui.bg_base))
            .font_weight(gpui::FontWeight::SEMIBOLD)
    } else {
        b.border_1()
            .border_color(c(t.ui.border))
            .text_color(c(t.ui.text))
    };
    if let Some(why) = waits {
        let theme = t.clone();
        return b
            .opacity(0.4)
            .tooltip(move |_, cx| {
                crate::kit::Tooltip::why(text.clone(), None, Some(why.clone()), &theme, cx)
            })
            .named(move || name)
            .into_any_element();
    }
    let hover = c(t.ui.bg_hover);
    b.hover(move |s| if primary { s.opacity(0.9) } else { s.bg(hover) })
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                s.run(command, args.clone());
                cx.notify();
            });
        })
        .named(move || name)
        .into_any_element()
}

/// Cancel and OK under a panel's sections, always in sight; OK greyed with
/// why it waits.
fn buttons(state: &Entity<AppState>, t: &Theme, ok_why: Option<String>) -> gpui::Div {
    let button = |id: &str, text, primary, command, waits| {
        crate::file_views::button_waiting(
            state,
            t,
            id.into(),
            text,
            None,
            primary,
            (command, Value::Null),
            waits,
        )
    };
    div()
        .flex_none()
        .mt(crate::kit::dense(6.))
        .pt(crate::kit::dense(10.))
        .pb(crate::kit::dense(4.))
        .px(crate::kit::dense(10.))
        .flex()
        .justify_end()
        .gap(crate::kit::dense(8.))
        .border_t_1()
        .border_color(c(t.ui.border))
        .text_size(px(12.5))
        .text_color(c(t.ui.text))
        .child(button(
            "sketch-pane-cancel",
            cad_words::app::CANCEL.text(),
            false,
            "sketch.cancel",
            None,
        ))
        .child(button(
            "sketch-pane-ok",
            cad_words::app::OK.text(),
            true,
            "sketch.tool_ok",
            ok_why,
        ))
}

/// The most picks a box shows before it scrolls inside itself.
const TALL: usize = 5;

/// The Text tool's words: its box as a value field's,
/// the caret and the selection in it while they are typed (every key that
/// types goes there), else what is typed or what it waits for; a click types
/// them again after a field.
fn words_box(
    state: &Entity<AppState>,
    e: &Editor,
    t: &Theme,
    words: &cad_sketch::tools::PaneText,
) -> gpui::Stateful<gpui::Div> {
    // its font not on this computer: the words stand as lettered
    if let Some(why) = words.why_not.clone() {
        let theme = t.clone();
        return div()
            .id("sketch-pane-words")
            .h(crate::kit::dense(26.))
            .my(crate::kit::dense(4.))
            .px(crate::kit::dense(8.))
            .flex()
            .items_center()
            .min_w_0()
            .overflow_hidden()
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.bg_base))
            .border_1()
            .border_color(c(t.ui.border))
            .text_size(px(12.5))
            .text_color(c(t.ui.text_faint))
            .child(div().truncate().child(words.value.clone()))
            .tooltip(move |_, cx| {
                crate::kit::Tooltip::why(
                    words::THE_WORDS.text(),
                    None,
                    Some(why.clone()),
                    &theme,
                    cx,
                )
            });
    }
    let id = words.id;
    // what the box says as it is drawn, for a press to land in
    let shown = match (&e.words, e.typing_row(words.id)) {
        (Some(w), true) => w.text.clone(),
        _ => words.value.clone(),
    };
    let inner = match (&e.words, e.typing_row(words.id)) {
        // plain words, no names lit: an expression's view colours a word no
        // variable has as an error
        (Some(w), true) => crate::drawing_panels::typed_text(t, w).text_color(c(t.ui.text)),
        _ if words.value.is_empty() => div().text_color(c(t.ui.text_muted)).child(words.waiting),
        _ => div()
            .text_color(c(t.ui.text))
            .truncate()
            .child(words.value.clone()),
    };
    // a press types them, the caret where it lands, a drag selects
    // (field_mouse)
    let mouse = crate::field_mouse::Mouse::new(
        state,
        &shown,
        crate::assets::SANS,
        12.5,
        crate::field_mouse::buf(move |s| {
            let e = s.sketch_editor_mut()?;
            if !e.typing_row(id) {
                return None;
            }
            e.words.as_mut()
        }),
        move |s| s.run("sketch.type_field", json!({ "field": id })),
    );
    let el = div()
        .id(gpui::SharedString::from(format!("sketch-pane-{id}")))
        .h(crate::kit::dense(26.))
        .my(crate::kit::dense(4.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .min_w_0()
        .overflow_hidden()
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if e.typing_row(words.id) {
            t.ui.border_focus
        } else {
            t.ui.border
        }))
        .cursor(gpui::CursorStyle::IBeam)
        .text_size(px(12.5))
        .child(mouse.wrap(inner));
    mouse.on(el)
}

/// The Font row: the family drawn in its own letters, a
/// click opening the list of this computer's fonts beside the card; ringed
/// in the warning colour where it is not on this computer.
fn font_button(
    state: &Entity<AppState>,
    app: &AppState,
    font: &cad_sketch::tools::PaneChoice,
    missing: bool,
) -> AnyElement {
    let t = &app.theme;
    let st = state.clone();
    let open = app.font_list.is_some();
    let family: gpui::SharedString = font.value.clone().into();
    div()
        .id("sketch-pane-font")
        .h(crate::kit::dense(30.))
        .px(crate::kit::dense(10.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .min_w_0()
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if open {
            t.ui.border_focus
        } else if missing {
            t.ui.warning
        } else {
            t.ui.border
        }))
        .cursor_pointer()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(family)
                .text_size(px(14.))
                .text_color(c(t.ui.text_strong))
                .child(font.value.clone()),
        )
        .child(crate::kit::ic("chevron-down", 10., t.ui.text_muted))
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                s.run("sketch.font_list", json!(null));
                cx.notify();
            });
        })
        .into_any_element()
}

/// The Style row: the style picked, "" its family's
/// Regular, a click listing the family's styles in a menu; greyed with why
/// where it cannot change.
fn style_row(
    state: &Entity<AppState>,
    app: &AppState,
    family: &str,
    style: &cad_sketch::tools::PaneChoice,
) -> AnyElement {
    let t = &app.theme;
    let shown = match style.value.as_str() {
        "" => cad_drawing::fonts::listed()
            .and_then(|faces| cad_drawing::fonts::default_style(faces, family))
            .unwrap_or(words::REGULAR.text())
            .to_owned(),
        s => s.to_owned(),
    };
    let (st, family, value) = (state.clone(), family.to_owned(), style.value.clone());
    let mut button = div()
        .id("sketch-pane-style")
        .w(px(132.))
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .text_color(c(if style.why_not.is_some() {
                    t.ui.text_faint
                } else {
                    t.ui.text
                }))
                .child(shown),
        )
        .child(crate::kit::ic("chevron-down", 10., t.ui.text_muted))
        .on_mouse_down(MouseButton::Left, stop);
    match style.why_not.clone() {
        Some(why) => {
            let theme = t.clone();
            button = button.tooltip(move |_, cx| {
                crate::kit::Tooltip::why(words::STYLE.text(), None, Some(why.clone()), &theme, cx)
            });
        }
        None => {
            button = button.cursor_pointer().on_click(move |ev, _, cx| {
                let at = (f32::from(ev.position().x), f32::from(ev.position().y));
                st.update(cx, |s, cx| {
                    let entries = s.style_menu(&family, &value);
                    s.menu =
                        (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
                    cx.notify();
                });
            });
        }
    }
    div()
        .h(crate::kit::dense(30.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .child(
            div()
                .flex_1()
                .text_size(px(12.5))
                .text_color(c(t.ui.text))
                .child(style.label),
        )
        .child(button)
        .into_any_element()
}

/// The list of this computer's fonts: beside the card, its search on top
/// taking the keys, each family drawn in its own letters, only the rows
/// in sight drawn (`uniform_list`); pointing at one shows the Text tool's
/// letters in it, a click picks it.
fn font_list(state: &Entity<AppState>, app: &AppState, current: String) -> AnyElement {
    let t = &app.theme;
    let rows = app.font_rows();
    let query = app.font_query();
    // the sketch editor's, a part's or a drawing's
    let typing = app
        .pane_sketch_editor()
        .is_some_and(|e| e.searching(crate::sketch_edit::SearchOf::Font));
    let st = state.clone();
    let search = div()
        .id("sketch-font-search")
        .h(crate::kit::dense(28.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if typing {
            t.ui.border_focus
        } else {
            t.ui.border
        }))
        .cursor(gpui::CursorStyle::IBeam)
        .child(crate::kit::ic("search", 12., t.ui.text_faint))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .text_color(c(if query.is_empty() {
                    t.ui.text_faint
                } else {
                    t.ui.text
                }))
                .child(if query.is_empty() {
                    words::SEARCH_FONTS.text().to_owned()
                } else {
                    query.clone()
                }),
        )
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                s.run("sketch.font_search", json!(null));
                cx.notify();
            });
        });
    let n = rows.len();
    let (st, theme) = (state.clone(), t.clone());
    let list = gpui::uniform_list("sketch-font-rows", n, move |range, _, cx| {
        let app = st.read(cx);
        let rows = app.font_rows();
        let hover = app.font_list.as_ref().and_then(|l| l.hover.clone());
        range
            .filter_map(|i| rows.get(i).cloned().map(|r| (i, r)))
            .map(|(i, row)| font_row(&st, &theme, i, row, &current, hover.as_deref()))
            .collect::<Vec<_>>()
    })
    .h(px(360.));
    div()
        .absolute()
        .left(px(crate::sketch_docks::side_dock_room()
            + 10.
            + f32::from(crate::feature_overlay::panel_width(
                app,
                crate::settings::ToolPanel::Part,
            ))
            + 8.))
        .bottom(px(14.))
        .w(px(280.))
        .p(crate::kit::dense(6.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(4.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 8., 24.))
        .on_mouse_down(MouseButton::Left, stop)
        .child(search)
        .child(list)
        .into_any_element()
}

/// A row of the font list: a group's heading, or a family in its own
/// letters, ticked where it is the one picked.
fn font_row(
    state: &Entity<AppState>,
    t: &Theme,
    i: usize,
    row: crate::app_font_list::FontRow,
    current: &str,
    hover: Option<&str>,
) -> AnyElement {
    use crate::app_font_list::FontRow;
    let base = div()
        .id(("sketch-font-row", i))
        .w_full()
        .h(px(30.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.));
    let family = match row {
        FontRow::Group(heading) => {
            return base
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(heading)
                .into_any_element();
        }
        FontRow::Font(f) => f,
    };
    let on = family == current;
    let lit = hover == Some(family.as_str());
    let (st_hover, st_move, st_click) = (state.clone(), state.clone(), state.clone());
    let (f_hover, f_move, f_click) = (family.clone(), family.clone(), family.clone());
    base.rounded(crate::kit::radius(5.))
        .when(lit, |d| d.bg(c(t.ui.bg_hover)))
        .cursor_pointer()
        .child(
            div()
                .w(px(14.))
                .flex_none()
                .when(on, |d| d.child(crate::kit::ic("check", 12., t.ui.accent))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(gpui::SharedString::from(family.clone()))
                .text_size(px(15.))
                .text_color(c(t.ui.text_strong))
                .child(family),
        )
        .on_hover(move |inside, _, cx| {
            let family = inside.then(|| f_hover.clone());
            st_hover.update(cx, |s, cx| {
                if s.font_hover(family) {
                    cx.notify();
                }
            });
        })
        // the file read meanwhile: a pointer move shows it
        .on_mouse_move(move |_, _, cx| {
            st_move.update(cx, |s, cx| {
                if s.font_hover(Some(f_move.clone())) {
                    cx.notify();
                }
            });
        })
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(move |_, _, cx| {
            st_click.update(cx, |s, cx| {
                s.run(
                    "sketch.tool_option",
                    json!({ "name": "font", "value": f_click }),
                );
                s.run("sketch.font_list", json!({ "open": false }));
                cx.notify();
            });
        })
        .into_any_element()
}

/// Where the card goes: bottom left of the view as a part tool's
/// (`feature_overlay::tool_card_at`), right of the sketch's dock of
/// drawing tools (`sketch_docks::side_dock_room`), under Freeform's
/// selection pane (`feature_overlay::card_top`).
fn card_at(app: &AppState, card: gpui::Div) -> AnyElement {
    div()
        .absolute()
        .left(px(crate::sketch_docks::side_dock_room() + 10.))
        .top(px(crate::feature_overlay::card_top(app)))
        .bottom(px(14.))
        .flex()
        .flex_col()
        .justify_end()
        .child(card.max_h_full())
        .into_any_element()
}

/// Save to Imbrex… on a copy of the part's own template, for whoever uses
/// Imbrex; clicked, what it saves and what changed are asked there.
fn share_part(
    state: &Entity<AppState>,
    app: &AppState,
    e: &Editor,
    name: &str,
) -> Option<gpui::Div> {
    if !app.pdm.on() {
        return None;
    }
    let t = &app.theme;
    let changed = e.pane().and_then(|p| p.changed);
    let Some(changed) = changed else {
        let waits = app.imbrex_template_waits();
        return Some(div().flex().flex_col().child(wide_as(
            state,
            t,
            Some("dock-pdm"),
            words::SAVE_TO_IMBREX.text().to_owned(),
            false,
            ("part_template.share", Value::Null),
            waits.map(|w| w.render().into_owned()),
        )));
    };
    let button = |id: &str, text, primary, args| {
        let does = ("part_template.share", args);
        crate::file_views::button(state, t, id.into(), text, None, primary, does)
    };
    Some(
        to_imbrex(state, app, e, name, Some(&changed), false).child(
            div()
                .flex()
                .justify_end()
                .gap(crate::kit::dense(8.))
                .text_size(px(12.5))
                .text_color(c(t.ui.text))
                .child(button(
                    "sketch-pane-share-cancel",
                    cad_words::app::CANCEL.text(),
                    false,
                    json!({ "cancel": true }),
                ))
                .child(button(
                    "sketch-pane-share-now",
                    words::SAVE.text(),
                    true,
                    json!({ "now": true }),
                )),
        ),
    )
}

/// A copy of one of the organisation's templates: the version it is, each
/// version with what it changed, a click making this copy that one, and one
/// button bringing every copy in the part to the newest.
fn versions(
    state: &Entity<AppState>,
    app: &AppState,
    choice: &cad_sketch::tools::PaneChoice,
) -> gpui::Div {
    let t = &app.theme;
    let own: u32 = choice.value.parse().unwrap_or(0);
    let there = app.selected_shared().map(|(t, _)| t);
    let latest = there.map_or(own, |t| t.revision);
    let said = if latest > own {
        words::from_imbrex_version_own_of_n(&latest, &own).to_string()
    } else {
        words::from_imbrex_version_own(&own).to_string()
    };
    let body = div().flex().flex_col().gap(crate::kit::dense(6.)).child(
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .text_size(px(12.5))
            .text_color(c(t.ui.text))
            .child(crate::kit::ic("dock-pdm", 14., t.ui.text_muted))
            .child(div().flex_1().min_w_0().truncate().child(said)),
    );
    let Some(there) = there.filter(|_| app.pdm.on()) else {
        let why = if app.pdm.on() {
            words::IMBREX_NO_LONGER_HAS_IT
        } else {
            words::SIGN_IN_TO_IMBREX_TO_PICK
        };
        return body.child(muted(t, why.text().into()));
    };
    let list = app.pdm.entity_versions.get(&there.id);
    let list = list.map_or(&[][..], Vec::as_slice);
    let now = crate::pdm_time::now_ms();
    let mut rows = div().flex().flex_col().p(px(1.)).gap(px(1.));
    for v in list {
        let n = v.revision;
        let on = n == own;
        let st = state.clone();
        let first = (n == 1).then(|| words::FIRST_VERSION.text().to_owned());
        let changed = Some(v.changed.clone()).filter(|x| !x.is_empty()).or(first);
        rows = rows.child(
            div()
                .id(gpui::SharedString::from(format!("template-version-{n}")))
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(4.))
                .flex()
                .flex_col()
                .rounded(crate::kit::radius(5.))
                .border_1()
                .border_color(c(if on {
                    t.ui.accent
                } else {
                    cad_theme::Rgba::default()
                }))
                .when(on, |d| d.bg(c(t.ui.bg_selected)))
                .when(!on, |d| {
                    d.hover(|s| s.bg(c(t.ui.bg_hover))).cursor_pointer()
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.5))
                                .text_color(c(t.ui.text_strong))
                                .child(words::version_n(&n).to_string()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.5))
                                .text_color(c(t.ui.text_faint))
                                .child(crate::pdm_time::when(v.at, now)),
                        ),
                )
                .children(changed.map(|x| {
                    div()
                        .min_w_0()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(x)
                }))
                .on_mouse_down(MouseButton::Left, stop)
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run("sketch.template_version", json!({ "revision": n }));
                        cx.notify();
                    });
                })
                .named(move || format!("template-version/{n}")),
        );
    }
    let listed = (!list.is_empty()).then(|| {
        div()
            .max_h(crate::kit::dense(184.))
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.bg_base))
            .child(card_list("sketch-pane-versions", t, rows))
    });
    let made = list.last().and_then(|v| v.made_in.as_ref()).map(|m| {
        let said = match m.version {
            Some(n) => words::first_made_in_title_version(&n, &m.title),
            None => words::first_made_in_title(&m.title),
        };
        muted(t, said.to_string())
    });
    let (behind, _) = app.copies_behind(there);
    let update = (behind > 0).then(|| {
        let said = words::update_n_copies_to_version(&behind, &there.revision).to_string();
        let does = ("part_template.update", Value::Null);
        wide_as(state, t, None, said, true, does, None)
    });
    body.children(listed).children(made).children(update)
}

/// Insert Sketch Entity's list: its search, Text, the templates in the
/// templates folder, and Browse for a File…. A template's curves drawn
/// small, as large as fits `w` × `h` px and in its middle, in the sketch's
/// colour; none until they are read, or where they could not be (the
/// caller's icon stands in).
pub(crate) fn template_picture(
    app: &AppState,
    of: &crate::app_entity_library::PictureOf,
    w: f32,
    h: f32,
) -> Option<AnyElement> {
    let outline = app.template_pictures.get(of)?.outline.clone()?;
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in outline.iter().flatten() {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    if !(lo[0].is_finite() && lo[1].is_finite()) {
        return None;
    }
    let ink = c(app.theme.cad.sketch_under_constrained);
    Some(
        gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (bw, bh) = (f64::from(bounds.size.width), f64::from(bounds.size.height));
                let (sw, sh) = ((hi[0] - lo[0]).max(1e-9), (hi[1] - lo[1]).max(1e-9));
                let k = ((bw - 2.0) / sw).min((bh - 2.0) / sh);
                let ox = f64::from(bounds.origin.x) + (bw - sw * k) / 2.0;
                let oy = f64::from(bounds.origin.y) + (bh - sh * k) / 2.0;
                // the sketch's y goes up, the window's down
                let q = |p: [f64; 2]| {
                    gpui::point(
                        px((ox + (p[0] - lo[0]) * k) as f32),
                        px((oy + (hi[1] - p[1]) * k) as f32),
                    )
                };
                for line in &outline {
                    let mut path = gpui::PathBuilder::stroke(px(1.));
                    for (i, p) in line.iter().enumerate() {
                        if i == 0 {
                            path.move_to(q(*p));
                        } else {
                            path.line_to(q(*p));
                        }
                    }
                    if let Ok(p) = path.build() {
                        window.paint_path(p, ink);
                    }
                }
            },
        )
        .w(px(w))
        .h(px(h))
        .flex_none()
        .into_any_element(),
    )
}

fn entity_list(
    state: &Entity<AppState>,
    app: &AppState,
    e: &Editor,
    list: &cad_sketch::tools::PaneList,
) -> gpui::Div {
    let t = &app.theme;
    // the editor's, so a drawing's sketch searches as a part's does
    let query = e.entity_search.clone();
    let typing = e.searching(crate::sketch_edit::SearchOf::Entity);
    let st = state.clone();
    let search = div()
        .id("sketch-entity-search")
        .h(crate::kit::dense(28.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if typing {
            t.ui.border_focus
        } else {
            t.ui.border
        }))
        .cursor(gpui::CursorStyle::IBeam)
        .child(crate::kit::ic("search", 12., t.ui.text_faint))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .text_color(c(if query.is_empty() {
                    t.ui.text_faint
                } else {
                    t.ui.text
                }))
                .child(if query.is_empty() {
                    words::SEARCH.text().to_owned()
                } else {
                    query.clone()
                }),
        )
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                s.run("sketch.entity_search", json!(null));
                cx.notify();
            });
        });
    let group = |icon: Option<&'static str>, label: &'static str| {
        div()
            .px(crate::kit::dense(8.))
            .pt(crate::kit::dense(6.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(6.))
            .text_size(px(11.))
            .text_color(c(t.ui.text_faint))
            .children(icon.map(|i| crate::kit::ic(i, 13., t.ui.text_muted)))
            .child(label)
    };
    let row =
        |id: (&'static str, usize),
         icon: &'static str,
         pic: Option<AnyElement>,
         label: String,
         tag: Option<String>,
         on: bool,
         accent: bool,
         command: &'static str,
         args: Value| {
            let st = state.clone();
            // a script clicks it by its group and name
            let named = format!(
                "entity-row/{}/{label}",
                match id.0 {
                    "sketch-insert-shared" => "org",
                    "sketch-insert-part" => "part",
                    _ => "mine",
                }
            );
            div()
                .id(id)
                .h(px(30.))
                .px(crate::kit::dense(8.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .rounded(crate::kit::radius(5.))
                .when(on, |d| d.bg(c(t.ui.bg_selected)))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .cursor_pointer()
                .text_size(px(12.5))
                .text_color(c(if accent {
                    t.ui.accent
                } else if on {
                    t.ui.text_strong
                } else {
                    t.ui.text
                }))
                // a template's curves small, else its icon
                .child(div().w(px(24.)).flex_none().flex().justify_center().child(
                    pic.unwrap_or_else(|| {
                        crate::kit::ic(
                            icon,
                            14.,
                            if accent { t.ui.accent } else { t.ui.text_muted },
                        )
                        .into_any_element()
                    }),
                ))
                .child(div().flex_1().min_w_0().truncate().child(label))
                .children(tag.map(|tag| {
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(tag)
                }))
                .on_mouse_down(MouseButton::Left, stop)
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run(command, args.clone());
                        cx.notify();
                    });
                })
                .named(move || named.clone())
        };
    let q = query.trim().to_lowercase();
    let mut body = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .child(search);
    // the part's own, each with how often it is used
    let own: Vec<_> = app
        .active()
        .filter(|_| e.keeps_templates)
        .map(|d| d.part_templates())
        .unwrap_or_default()
        .iter()
        .filter(|t| q.is_empty() || t.name.to_lowercase().contains(&q))
        .collect();
    if !own.is_empty() {
        body = body.child(group(Some("part"), words::THIS_PART.text()));
    }
    for (i, t) in own.into_iter().enumerate() {
        body = body.child(row(
            ("sketch-insert-part", i),
            "sketch-entity",
            template_picture(
                app,
                &crate::app_entity_library::PictureOf::Part(t.uid.clone(), t.stamp.clone()),
                22.,
                16.,
            ),
            t.name.clone(),
            Some(crate::app_part_templates::uses(t.uses)),
            list.picked_part.as_deref() == Some(t.uid.as_str()),
            false,
            "sketch.insert_pick",
            json!({ "part": t.uid }),
        ));
    }
    body = body.child(group(Some("folder"), words::MY_TEMPLATES.text()));
    let listed: Vec<&std::path::PathBuf> = app
        .insert_files
        .iter()
        .filter(|p| crate::app_entity_template::template_listed(p, &query))
        .collect();
    if listed.is_empty() {
        body = body.child(
            div()
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(4.))
                .min_w_0()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(if app.insert_files.is_empty() {
                    words::SAVE_CURVES_AS_A_SKETCH_ENTITY.text()
                } else {
                    words::NO_TEMPLATES_NAME_HAS_THAT_IN.text()
                }),
        );
    }
    for (i, path) in listed.into_iter().enumerate() {
        let name = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let on = list.picked.as_deref() == Some(name.as_str());
        body = body.child(row(
            ("sketch-insert-row", i + 1),
            "sketch-entity",
            template_picture(
                app,
                &crate::app_entity_library::PictureOf::File(path.clone()),
                22.,
                16.,
            ),
            name,
            None,
            on,
            false,
            "sketch.insert_pick",
            json!({ "path": path.display().to_string() }),
        ));
    }
    body = body.child(row(
        ("sketch-insert-row", usize::MAX),
        "folder",
        None,
        words::BROWSE_FOR_A_FILE.text().into(),
        None,
        false,
        true,
        "sketch.insert_pick",
        json!({ "browse": true }),
    ));
    // the organisation's, each at its newest version
    if app.pdm.on() {
        let shared: Vec<_> = app
            .pdm
            .entity_templates
            .iter()
            .filter(|t| q.is_empty() || t.body.name.to_lowercase().contains(&q))
            .collect();
        if !shared.is_empty() {
            body = body.child(group(Some("dock-pdm"), cad_brand::PDM));
        }
        for (i, t) in shared.into_iter().enumerate() {
            let id = t.id.0.to_string();
            let on = list.picked_entry.as_deref() == Some(id.as_str());
            body = body.child(row(
                ("sketch-insert-shared", i),
                "sketch-entity",
                template_picture(
                    app,
                    &crate::app_entity_library::PictureOf::Shared(t.id, t.revision),
                    22.,
                    16.,
                ),
                t.body.name.clone(),
                Some(format!("v{}", t.revision)),
                on,
                false,
                "sketch.insert_pick",
                json!({ "entry": id }),
            ));
        }
    }
    if q.is_empty() || "text".contains(&q) {
        body = body.child(group(None, words::BUILT_IN.text())).child(row(
            ("sketch-insert-row", 0),
            "sketch-text",
            None,
            words::TEXT.text().into(),
            None,
            false,
            false,
            "sketch.text",
            json!(null),
        ));
    }
    body
}

/// A box's key in the folded sections (`AppState::folded`).
/// A box of picks (`pick_box`): ringed while clicks in the view go into it,
/// a click on it sending them there (`option("box", id)`), each entry's ×
/// taking it out (`option("remove", "id:k")`).
fn pane_box(state: &Entity<AppState>, e: &Editor, t: &Theme, b: &PaneBox) -> AnyElement {
    let id = b.id;
    // its own id, not its section's (`section_key`): one id for both, the heading took
    // the box's clicks (the Centre box never took them)
    let mut bx = pick_box(format!("sketch-pane-box-{id}"))
        .active(b.active)
        .tall(TALL)
        .empty(b.waiting, b.fallback.unwrap_or(words::NONE_YET.text()))
        .target(move |s: &mut AppState| {
            s.run("sketch.tool_option", json!({ "name": "box", "value": id }));
        });
    for (k, item) in b.items.iter().enumerate() {
        let item = *item;
        bx = bx.entry(
            PickEntry::new(id, k, name_of(e, item))
                .remove_cmd(
                    "sketch.tool_option",
                    json!({ "name": "remove", "value": format!("{id}:{k}") }),
                )
                .on_hover(move |on, s| s.sketch_hover_widget(on.then_some(item))),
        );
    }
    bx.render(state, t).into_any_element()
}

/// One of several, its label before it (`controls::segmented`): a pick runs
/// `option(id, value)`; an option that waits is greyed, saying why.
fn one_of_row(state: &Entity<AppState>, t: &Theme, ch: &PaneOneOf) -> gpui::Div {
    use crate::controls::{Segment, Tone, segmented};
    let segments = ch
        .options
        .iter()
        .map(|o| {
            let s = Segment::new(o.value, o.label);
            let s = match o.tip {
                Some(tip) => s.tip(tip),
                None => s,
            };
            match &o.why_not {
                Some(why) => s.waits(why.render().into_owned()),
                None => s,
            }
        })
        .collect();
    let (st, id) = (state.clone(), ch.id);
    div()
        .h(crate::kit::dense(32.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .text_color(c(t.ui.text))
                .child(ch.label),
        )
        .child(segmented(
            format!("sketch-pane-{id}"),
            t,
            Tone::Accent,
            segments,
            Some(&ch.value),
            move |value, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("sketch.tool_option", json!({ "name": id, "value": value }));
                    cx.notify();
                });
            },
        ))
}

/// An on/off option of the tool (`option(id, "on" | "off")`).
fn switch(state: &Entity<AppState>, t: &Theme, s: &PaneSwitch) -> gpui::Stateful<gpui::Div> {
    let (st, id) = (state.clone(), s.id);
    crate::controls::switch_row(
        format!("sketch-pane-{id}"),
        t,
        s.label,
        None,
        s.on,
        move |on, _, cx| {
            st.update(cx, |s, cx| {
                s.run(
                    "sketch.tool_option",
                    json!({ "name": id, "value": if on { "on" } else { "off" } }),
                );
                cx.notify();
            });
        },
    )
}

/// A part's heading's key, for it to fold.
fn group_key(id: &str) -> &'static str {
    match id {
        "start" => "sketch-pane-start",
        "end" => "sketch-pane-end",
        _ => "sketch-pane-part",
    }
}

fn section_key(id: &str) -> &'static str {
    match id {
        "entities" => "sketch-pane-entities",
        "curves" => "sketch-pane-curves",
        "origin" => "sketch-pane-origin",
        _ => "sketch-pane-axis",
    }
}

/// What a box shows of one of its picks: a curve by its name, a point by
/// its curve and which ("Arc2 centre"), the origin and the axes as such;
/// the model's and another sketch's as whose they are.
fn name_of(e: &Editor, item: SketchItem) -> String {
    use cad_sketch::{Geometry, PointPos};
    let shape = |geo| e.model.geometry(geo).map(|g| &g.geometry);
    let line = |geo| matches!(shape(geo), Some(Geometry::Line { .. }));
    let point = |geo| matches!(shape(geo), Some(Geometry::Point { .. }));
    let name = match item {
        SketchItem::Edge { geo } if geo == GeoId::H_AXIS => words::HORIZONTAL_AXIS.text().into(),
        SketchItem::Edge { geo } if geo == GeoId::V_AXIS => words::VERTICAL_AXIS.text().into(),
        SketchItem::Edge { geo } if e.is_other_sketch(geo) && line(geo) => {
            words::ANOTHER_SKETCHS_LINE.text().into()
        }
        SketchItem::Edge { geo } if e.is_other_sketch(geo) => {
            words::ANOTHER_SKETCHS_CURVE.text().into()
        }
        SketchItem::Edge { geo } => geo_name(&e.model, geo),
        SketchItem::Point { geo, .. } if geo.is_axis() => words::ORIGIN.text().into(),
        SketchItem::Point { geo, pos } if e.is_other_sketch(geo) => match pos {
            PointPos::Start | PointPos::End if point(geo) => {
                words::ANOTHER_SKETCHS_POINT.text().into()
            }
            PointPos::Start | PointPos::End => words::ANOTHER_SKETCHS_END.text().into(),
            _ => words::ANOTHER_SKETCHS_CENTRE.text().into(),
        },
        SketchItem::Point { geo, pos } => point_name(&e.model, geo, pos),
        SketchItem::Constraint { .. } => String::new(),
    };
    // "a model edge's centre" begins a sentence elsewhere; here, a name
    let mut chars = name.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => name,
    }
}

/// One of the tool's values: its label, and its field, the typing in it
/// where it is typed; a click types it.
fn field_row(
    state: &Entity<AppState>,
    e: &Editor,
    t: &Theme,
    index: usize,
    f: &Field,
) -> gpui::Div {
    let typing = e.entry.as_ref().filter(|en| en.field == index);
    let shown = match f.kind {
        FieldKind::Count => format!("{}", f.value.round()),
        FieldKind::Length => e.units.show(f.value, Quantity::Length).to_string(),
        FieldKind::Angle => e.units.show(f.value, Quantity::Angle).to_string(),
        FieldKind::Factor => e.units.number(f.value, Quantity::Number).to_string(),
        FieldKind::Percent => format!("{}%", e.units.number(f.value, Quantity::Number)),
    };
    let error = typing.and_then(|en| en.value.error.clone());
    div()
        .flex()
        .flex_col()
        .child(crate::expression_view::row(
            t,
            f.label.text(), // (the list goes under its box in the view)
            crate::expression_view::field(
                ("sketch-pane-field", index),
                t,
                &e.variables,
                typing.map(|en| &en.value),
                shown,
                None,
                96.,
                false,
                // a press types it, the caret where it lands
                Some(
                    crate::field_mouse::ValueCaret::new(
                        state,
                        crate::field_mouse::sketch_field_buf(index),
                    )
                    .opens(move |s| {
                        s.run("sketch.type_field", json!({ "field": index }));
                    }),
                ),
            ),
        ))
        .children(error.map(|why| {
            div()
                .pb(crate::kit::dense(4.))
                .text_size(px(11.5))
                .text_color(c(t.ui.error))
                .child(crate::kit::Said::said(&why))
        }))
}
