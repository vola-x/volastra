//! A material or finish on the Library's page: its picture, all
//! its properties, to be read or, while it is edited, changed, and its
//! versions. `look_edit` holds the edit.

use crate::app_state::AppState;
use crate::app_state::library::{LibraryRow, look_of_key, look_said};
use crate::controls::{Segment, Tone, segmented};
use crate::drawing_panels::row;
use crate::kit::{c, command, ic};
use crate::look_edit::{COLOUR, DENSITY, LookEdit, NAME};
use crate::pdm_marks::{Btn, btn, input};
use crate::targets::Named as _;
use cad_core::mass::Fill;
use cad_core::materials::{Library, LookKind, Material, Shelf, percent};
use cad_core::units::Quantity;
use cad_words::ui::look_edit as words;
use cad_words::ui::{library_views as page, look_library as said};
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::json;

/// What the buttons over it do: Save and Cancel while it is edited, else what
/// can be done with it.
pub(crate) fn acts(st: &Entity<AppState>, state: &AppState, r: &LibraryRow) -> Vec<AnyElement> {
    let t = &state.theme;
    if let Some(e) = state.look_edit_of(&r.key) {
        return edit_acts(st, state, e);
    }
    let Some((kind, id)) = look_of_key(&r.key) else {
        return vec![];
    };
    let args = json!({ "kind": "material", "key": r.key });
    let b = |id: &'static str, label: &str, icon, kind, cmd, args| {
        btn(st, t, id, label, Some(icon), kind, cmd, args).into_any_element()
    };
    let shelf = state.library.shelf_of(kind, id);
    let mut out = vec![];
    let changes = match shelf {
        Some(Shelf::Organisation) => state.look_to_org(),
        Some(Shelf::Mine) => true,
        None => false,
    };
    if changes {
        let edit = words::EDIT.text();
        out.push(b(
            "library-open",
            edit,
            "pencil",
            Btn::Primary,
            "library.open",
            args.clone(),
        ));
    }
    // one like it to change: of the organisation's, its user's own
    let first = match changes {
        true => Btn::Outline,
        false => Btn::Primary,
    };
    if shelf == Some(Shelf::Organisation) && !changes {
        let copy = page::SAVE_A_COPY_TO_YOURS.text();
        out.push(b(
            "library-duplicate",
            copy,
            "copy",
            first,
            "library.duplicate",
            args.clone(),
        ));
    } else {
        let like = json!({ "kind": "material", "look": kind.arg(), "like": r.key });
        out.push(b(
            "library-like",
            page::DUPLICATE.text(),
            "copy",
            first,
            "library.new",
            like,
        ));
    }
    if shelf == Some(Shelf::Mine)
        && let Some(org) = state.library_org().filter(|_| state.look_to_org())
    {
        let label = said::move_to_org(&org).to_string();
        out.push(b(
            "library-share",
            &label,
            "upload",
            Btn::Outline,
            "library.share",
            args,
        ));
    }
    out
}

fn edit_acts(st: &Entity<AppState>, state: &AppState, e: &LookEdit) -> Vec<AnyElement> {
    let t = &state.theme;
    let org = state.library_org().unwrap_or_default();
    let revision = state.library.revision_of(e.kind, &e.id);
    let label = match (e.to, revision) {
        _ if e.saving => words::SAVING.text().to_owned(),
        (Shelf::Organisation, Some(n)) if !e.new => words::save_as_revision(&(n + 1)).to_string(),
        (Shelf::Organisation, _) => said::save_to_org(&org).to_string(),
        (Shelf::Mine, _) if !e.new => words::SAVE.text().to_owned(),
        (Shelf::Mine, _) if org.is_empty() => said::SAVE_TO_LIBRARY.text().to_owned(),
        (Shelf::Mine, _) => said::SAVE_TO_MY_LIBRARY.text().to_owned(),
    };
    let none = json!({});
    vec![
        btn(
            st,
            t,
            "library-save",
            label,
            Some("check"),
            Btn::Primary,
            "library.save",
            none.clone(),
        )
        .into_any_element(),
        btn(
            st,
            t,
            "library-cancel",
            words::CANCEL.text(),
            None,
            Btn::Outline,
            "library.cancel",
            none,
        )
        .into_any_element(),
    ]
}

/// The name to type, in place of the heading.
pub(crate) fn name(st: &Entity<AppState>, state: &AppState) -> AnyElement {
    input(st, state, NAME, words::NAME.text(), None, 1)
        .h(px(34.))
        .w_full()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .named(|| "field/look.name".into())
        .into_any_element()
}

/// Rows on a card.
fn card(state: &AppState, rows: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(4.))
        .px(px(12.))
        .py(px(8.))
        .rounded(crate::kit::radius(8.))
        .bg(c(state.theme.ui.bg_base))
        .text_size(px(12.5))
        .children(rows)
}

pub(crate) fn shown(st: &Entity<AppState>, state: &AppState, r: &LibraryRow) -> Option<AnyElement> {
    let t = &state.theme;
    let (kind, id) = look_of_key(&r.key)?;
    let edit = state.look_edit_of(&r.key);
    let lib = state.look_library_of(&r.key);
    let look = lib.look_of(kind, id)?;
    let material = lib.material(id).filter(|_| kind == LookKind::Material);
    let mut rows = vec![];
    if let Some(e) = edit {
        rows.extend(save_to(st, state, e));
    }
    if let Some(m) = material {
        rows.extend(weight(st, state, lib, m, edit.is_some()));
    }
    match edit {
        Some(_) => rows.extend(crate::look_controls::rows(
            st,
            t,
            &look,
            "library.set",
            json!({}),
            field(st, state, COLOUR, 110., None),
            format!("library-colour/{}", r.key),
        )),
        None => rows.extend(crate::look_controls::shown(t, &look)),
    }
    let why = edit.and_then(|e| e.why.as_ref()).map(|why| {
        div()
            .text_size(px(12.))
            .line_height(px(17.))
            .text_color(c(t.ui.error))
            .child(why.to_string())
    });
    // a revision of the organisation's reaches no part by itself
    let kept = edit.filter(|e| !e.new).map(|_| {
        div()
            .text_size(px(12.))
            .line_height(px(17.))
            .text_color(c(t.ui.text_muted))
            .child(words::PARTS_KEEP_WHAT_THEY_HAVE.text())
    });
    let versions = (material.filter(|m| m.fill.is_none() && edit.is_none()))
        .map(|m| versions(st, state, &r.key, m));
    let preview = state.look_previews.get(&state.windows.current()).cloned();
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .children(preview.map(|p| {
                let edge = crate::controls::height_edge(
                    "look-preview-edge",
                    t,
                    state.look_drag.is_some(),
                    crate::settings::LOOK_PREVIEW.1,
                    "window.look_preview_height",
                    st,
                    |s, y| s.look_drag = Some((y, s.settings.look_preview)),
                );
                // the edge in the gap under it
                div().flex().flex_col().mb(px(-10.)).child(p).child(edge)
            }))
            .children(why)
            .child(card(state, rows))
            .children(kept)
            .children(versions)
            .into_any_element(),
    )
}

/// Whose library a new one goes to, where there are two.
fn save_to(st: &Entity<AppState>, state: &AppState, e: &LookEdit) -> Option<AnyElement> {
    let t = &state.theme;
    let org = state.library_org().filter(|_| state.look_to_org())?;
    let version = e.lib.base_of(&e.id).is_some() && e.kind == LookKind::Material;
    if !e.new || version {
        return None;
    }
    let st = st.clone();
    let which = segmented(
        "look-save-to",
        t,
        Tone::Subtle,
        vec![
            Segment::new(Shelf::Organisation, org.to_owned()),
            Segment::new(Shelf::Mine, said::MY_LIBRARY.text()),
        ],
        Some(&e.to),
        move |to, _, cx| {
            let to = match to {
                Shelf::Organisation => "organisation",
                Shelf::Mine => "mine",
            };
            st.update(cx, |s, cx| {
                s.run("library.set", json!({ "prop": "to", "value": to }));
                cx.notify();
            })
        },
    );
    Some(row(t, words::SAVE_TO.text(), div().flex().child(which)).into_any_element())
}

/// A field of it, `w` wide, its unit after it.
fn field(
    st: &Entity<AppState>,
    state: &AppState,
    key: &'static str,
    w: f32,
    unit: Option<String>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .w(px(w))
                .child(input(st, state, key, "", None, 1).named(move || format!("field/{key}"))),
        )
        .children(unit.map(|u| div().text_color(c(state.theme.ui.text_faint)).child(u)))
        .into_any_element()
}

/// What a body of it weighs by.
fn weight(
    st: &Entity<AppState>,
    state: &AppState,
    lib: &Library,
    m: &Material,
    edit: bool,
) -> Vec<AnyElement> {
    let t = &state.theme;
    let units = state.default_units();
    let mut out = vec![];
    // the material it is of, which a click goes to
    if let Some(base) = lib.base_of(&m.id) {
        let to = json!({ "kind": "material", "key": format!("material:{}", base.id) });
        let link = div()
            .id("look-version-of")
            .min_w_0()
            .truncate()
            .text_color(c(t.ui.accent))
            .cursor_pointer()
            .hover(|s| s.underline())
            .child(base.name.clone())
            .on_click(command(st, "library.pick", to));
        out.push(row(t, page::VERSION_OF.text(), div().flex().child(link)).into_any_element());
    }
    let mut push = |name: &str, typed: Option<AnyElement>, says: String| {
        let value = typed.filter(|_| edit).unwrap_or_else(|| {
            div()
                .truncate()
                .text_color(c(t.ui.text_strong))
                .child(says)
                .into_any_element()
        });
        out.push(row(t, name, value).into_any_element());
    };
    let of = |key, w, unit| Some(field(st, state, key, w, unit));
    let length = |x: f64| units.show(x, Quantity::Length);
    let mm = || Some(units.suffix(Quantity::Length));
    let share = || Some("%".to_owned());
    match &m.fill {
        None => {}
        Some(Fill::Share { share: s }) => {
            let says = page::percent_of_solid(percent(*s)).to_string();
            let unit = Some(
                cad_words::ui::part_panels::PERCENT_OF_SOLID
                    .text()
                    .to_owned(),
            );
            push(page::DENSITY.text(), of("look.share", 64., unit), says);
        }
        Some(Fill::Printed(p)) => {
            let walls = div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(field(st, state, "look.walls", 48., None))
                .child(div().text_color(c(t.ui.text_faint)).child("\u{d7}"))
                .child(field(st, state, "look.line", 64., mm()))
                .into_any_element();
            let says = format!("{} \u{d7} {}", p.walls, length(p.line));
            push(page::WALLS.text(), Some(walls), says);
            let infill = format!("{}%", percent(p.infill));
            push(page::INFILL.text(), of("look.infill", 64., share()), infill);
            push(
                page::TOP_LAYERS.text(),
                of("look.top", 64., None),
                p.top.to_string(),
            );
            push(
                page::BOTTOM_LAYERS.text(),
                of("look.bottom", 64., None),
                p.bottom.to_string(),
            );
            push(
                page::LAYER_HEIGHT.text(),
                of("look.layer", 64., mm()),
                length(p.layer).to_string(),
            );
        }
    }
    let label = match m.fill {
        Some(_) => page::SOLID_DENSITY.text(),
        None => page::DENSITY.text(),
    };
    let unit = Some(units.suffix(Quantity::Density));
    push(
        label,
        of(DENSITY, 110., unit),
        units.show(m.density, Quantity::Density).to_string(),
    );
    out
}

/// A solid material's versions, and what adds one.
fn versions(st: &Entity<AppState>, state: &AppState, key: &str, m: &Material) -> AnyElement {
    let t = &state.theme;
    let units = state.default_units();
    let kind = LookKind::Material;
    let lib = &state.library;
    let stood_in = lib.stood_in(kind);
    let mut list = div().flex().flex_col();
    for v in lib.versions_of(&m.id) {
        if stood_in.contains(&v.id) {
            continue;
        }
        let name = lib.version_label(&v.id).unwrap_or_else(|| v.name.clone());
        let look = crate::part_panels::look_chip(&v.look, 16.);
        let (to, id) = (format!("{}:{}", kind.arg(), v.id), v.id.clone());
        list = list.child(
            div()
                .id(gpui::SharedString::from(format!("look-version-{}", v.id)))
                .flex()
                .items_center()
                .gap(px(8.))
                .h(crate::kit::dense(30.))
                .px(px(12.))
                .rounded(crate::kit::radius(7.))
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(look)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text_strong))
                        .child(name),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(c(t.ui.text_muted))
                        .child(look_said(lib, kind, &v.id, units)),
                )
                .child(ic("chevron-right", 11., t.ui.text_faint))
                .on_click(command(
                    st,
                    "library.pick",
                    json!({ "kind": "material", "key": to }),
                ))
                .named(move || format!("look-version/{id}")),
        );
    }
    let add = |id: &'static str, label: &str, tip: &'static str, fill: &str| {
        let args = json!({ "kind": "material", "key": key, "fill": fill });
        let theme = t.clone();
        btn(
            st,
            t,
            id,
            label,
            Some("plus"),
            Btn::Outline,
            "library.version",
            args,
        )
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip, None, &theme, cx))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .text_size(px(12.5))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_muted))
                .child(words::VERSIONS.text()),
        )
        .child(list)
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(add(
                    "library-add-printed",
                    words::ADD_3D_PRINTED_VERSION.text(),
                    words::WEIGHED_BY_WALLS_AND_INFILL.text(),
                    "printed",
                ))
                .child(add(
                    "library-add-share",
                    words::ADD_LOWER_DENSITY_VERSION.text(),
                    words::WEIGHED_AS_A_SHARE.text(),
                    "share",
                )),
        )
        .into_any_element()
}
