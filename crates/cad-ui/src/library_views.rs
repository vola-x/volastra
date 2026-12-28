//! The Library's pages: a page lists the organisation's property templates,
//! sheet templates or bend tables over the user's own (and the app's own
//! sheet templates), and the one picked shows beside it as it is used: a
//! property template as a model's Properties panel shows it, a sheet
//! template drawn a sheet at a time, a bend table's figures and where they
//! come from. The PDM tab draws them beside its sidebar, the Library tab
//! beside its own. State and commands: `app_library.rs`.

use crate::app_state::AppState;
use crate::app_state::library::{LibraryKind, LibraryRow, Owner};
use crate::app_state::property_templates::{
    Draft, READ_ONLY, from_shared, property_label, template_key,
};
use crate::kit::{c, command, ic};
use crate::pdm_marks::{Btn, btn, heading};
use crate::targets::Named as _;
use cad_core::properties::Kind;
use cad_drawing::standard::{Orientation, Paper};
use cad_drawing::template::{Fit, SheetRole};
use cad_theme::Theme;
use cad_words::Shown;
use cad_words::ui::library_views as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::json;

/// A page's icon, in the sidebar and on its rows.
pub fn icon(kind: LibraryKind) -> &'static str {
    match kind {
        LibraryKind::Property => "tag",
        LibraryKind::Sheet => "d-format",
        LibraryKind::Bend => "bend-data",
        LibraryKind::Entity => "sketch-entity",
        LibraryKind::Material => "dock-materials",
    }
}

/// Where a page's entries are used, under its heading.
fn page_said(kind: LibraryKind) -> &'static str {
    match kind {
        LibraryKind::Property => words::PICK_ONE_IN_A_MODELS_PROPERTIES.text(),
        LibraryKind::Sheet => words::PICK_ONE_IN_A_SHEETS_SHEET.text(),
        LibraryKind::Bend => words::PICK_ONE_IN_A_SHEET_METAL.text(),
        LibraryKind::Entity => words::PUT_ONE_IN_A_SKETCH_WITH.text(),
        LibraryKind::Material => words::APPLY_ONE_FROM_A_PARTS_MATERIALS.text(),
    }
}

/// What a read-only row of the organisation's says, and what its member can
/// do instead.
fn read_only_said(kind: LibraryKind) -> &'static str {
    match kind {
        LibraryKind::Property => READ_ONLY.text(),
        LibraryKind::Sheet => words::ONLY_AN_ADMIN_CAN_CHANGE_THE.text(),
        LibraryKind::Bend => words::ONLY_AN_ADMIN_CAN_CHANGE_THE_2.text(),
        LibraryKind::Entity => words::ONLY_AN_ADMIN_CAN_CHANGE_THE_3.text(),
        LibraryKind::Material => words::ONLY_AN_ADMIN_CAN_CHANGE_THE_4.text(),
    }
}

/// Who saved one of the organisation's, and when: "Mitch Kennedy, 2 days ago".
fn saved_said(row: &LibraryRow) -> String {
    let now = crate::pdm_time::now_ms();
    match (&row.by, row.at) {
        (Some(by), Some(at)) => {
            format!(
                "{by}, {}",
                cad_words::lowered(&crate::pdm_time::when(at, now))
            )
        }
        (None, Some(at)) => crate::pdm_time::when(at, now),
        _ => String::new(),
    }
}

/// The middle island: the page's heading, New, and its rows by whose they
/// are.
pub fn list(
    state_entity: &Entity<AppState>,
    state: &AppState,
    kind: LibraryKind,
    width: f32,
) -> Div {
    let t = &state.theme;
    let org = state.library_shows_org();
    let new = match kind {
        LibraryKind::Property | LibraryKind::Entity => Some(words::NEW_TEMPLATE.text()),
        LibraryKind::Sheet => Some(words::NEW_SHEET_TEMPLATE.text()),
        LibraryKind::Bend | LibraryKind::Material => None,
    };
    // a material or a finish, each its own button
    let looks = (kind == LibraryKind::Material).then(|| {
        use cad_core::materials::LookKind;
        let new = |look: LookKind, id: &'static str, label: &'static str| {
            let args = json!({ "kind": kind.word(), "look": look.arg() });
            btn(
                state_entity,
                t,
                id,
                label,
                Some("plus"),
                Btn::Outline,
                "library.new",
                args,
            )
        };
        [
            new(
                LookKind::Material,
                "library-new-material",
                words::NEW_MATERIAL.text(),
            ),
            new(
                LookKind::Finish,
                "library-new-finish",
                words::NEW_FINISH.text(),
            ),
        ]
    });
    let mut page = div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(18.))
        .pt(px(14.))
        .pb(px(8.))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(12.))
                .child(
                    crate::pdm_tab::header(t, kind.title(), page_said(kind).into())
                        .flex_1()
                        .min_w_0(),
                )
                .children(new.map(|label| {
                    btn(
                        state_entity,
                        t,
                        "library-new",
                        label,
                        Some("plus"),
                        Btn::Outline,
                        "library.new",
                        json!({ "kind": kind.word() }),
                    )
                }))
                .children(looks.into_iter().flatten()),
        );
    if kind == LibraryKind::Material {
        page = page.child(crate::pdm_marks::input(
            state_entity,
            state,
            crate::app_state::library::LOOK_SEARCH,
            words::SEARCH_MATERIALS_AND_FINISHES.text(),
            Some("search"),
            1,
        ));
    }
    let searched = state.library_search(kind);
    let rows = state.library_listed(kind);
    let picked = state.library_picked(kind).map(|r| r.key);
    // revisions and who saved them are the organisation's alone
    let show_rev = org && width >= 420.;
    let show_saved = org && width >= 560.;
    let cell = |w: f32, text: &'static str| {
        div()
            .w(px(w))
            .flex_none()
            .text_size(px(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(t.ui.text_muted))
            .child(text)
    };
    let mut body = div().flex().flex_col().when(!rows.is_empty(), |d| {
        d.child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .h(px(26.))
                .px(px(8.))
                .border_b_1()
                .border_color(c(t.ui.border))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_muted))
                        .child(words::NAME.text()),
                )
                // a sketch entity template's are versions
                .when(show_rev, |d| {
                    d.child(match kind {
                        LibraryKind::Entity => cell(56., words::VERSION.text()),
                        _ => cell(44., words::REV.text()),
                    })
                })
                .when(show_saved, |d| d.child(cell(170., words::SAVED.text()))),
        )
    });
    let groups = [
        (Owner::Organisation, words::ORGANISATION.text()),
        (Owner::Yours, words::YOURS.text()),
        (Owner::Cad, words::BUILT_IN.text()),
    ];
    for (owner, title) in groups {
        let of: Vec<&LibraryRow> = rows.iter().filter(|r| r.owner == owner).collect();
        // the organisation's (the PDM on) and the user's always show;
        // the app's only when it has some
        let shown = match owner {
            Owner::Organisation => org,
            Owner::Yours => true,
            Owner::Cad => !of.is_empty(),
        };
        // searched, only those with something found
        if !shown || (!searched.is_empty() && of.is_empty()) {
            continue;
        }
        body = body.child(
            div()
                .mt(px(12.))
                .mb(px(2.))
                .px(px(8.))
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_muted))
                .child(title),
        );
        if of.is_empty() {
            body = body.child(empty(state_entity, state, kind, owner));
        }
        for r in of {
            let pic = match kind {
                LibraryKind::Entity => entity_picture(state, r),
                LibraryKind::Material => look_picture(state, r, 18.),
                _ => None,
            };
            let on = picked.as_deref() == Some(&r.key);
            let line = row(state_entity, t, kind, r, pic, on, show_rev, show_saved);
            let reveal = state.library_view.reveal.clone();
            body = body.child(div().relative().child(line).when(on, |d| {
                d.child(
                    gpui::canvas(
                        move |bounds, window, _| {
                            if reveal.take() {
                                window.request_autoscroll(bounds);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
            }));
        }
    }
    if rows.is_empty() && !searched.is_empty() {
        body = body.child(
            div()
                .px(px(8.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(words::no_materials_match(&searched).to_string()),
        );
    }
    let (pane, scroll) = crate::controls::scroll_y(format!("library-list-{}", kind.word()));
    page = page.child(div().flex_1().min_h_0().flex().flex_col().child(
        crate::controls::with_thumb(pane.size_full().child(body), scroll, true, t),
    ));
    page
}

/// An empty group: the button that makes one there, opened for it (the
/// organisation's for an admin, the user's own); where none can be made
/// here, where one comes from.
fn empty(
    state_entity: &Entity<AppState>,
    state: &AppState,
    kind: LibraryKind,
    owner: Owner,
) -> AnyElement {
    let t = &state.theme;
    let shared = owner == Owner::Organisation;
    // as New Sheet Template…'s Where offers the organisation
    let may = !shared
        || match kind {
            LibraryKind::Property => state.pdm.org_admin(),
            LibraryKind::Sheet => state.pdm.worker.is_some() && state.pdm.org_admin(),
            LibraryKind::Bend | LibraryKind::Entity | LibraryKind::Material => false,
        };
    let label = match kind {
        LibraryKind::Property | LibraryKind::Entity => Some(words::NEW_TEMPLATE.text()),
        LibraryKind::Sheet => Some(words::NEW_SHEET_TEMPLATE.text()),
        LibraryKind::Bend | LibraryKind::Material => None,
    };
    if let Some(label) = label.filter(|_| may) {
        return div()
            .flex()
            .px(px(8.))
            .py(px(4.))
            .child(btn(
                state_entity,
                t,
                if shared {
                    "library-new-org"
                } else {
                    "library-new-mine"
                },
                label,
                Some("plus"),
                Btn::Outline,
                "library.new",
                json!({ "kind": kind.word(), "shared": shared }),
            ))
            .into_any_element();
    }
    let said = match (kind, owner) {
        (LibraryKind::Bend, Owner::Organisation) if state.pdm.org_admin() => {
            let org = state
                .pdm
                .org_name()
                .unwrap_or(words::THE_ORGANISATION.text());
            words::none_yet_share_in_org_from(&org).to_string()
        }
        (LibraryKind::Bend, Owner::Yours) => words::NONE_YET_ADD_TO_MY_TABLES.text().into(),
        (LibraryKind::Entity, Owner::Organisation) if state.pdm.org_admin() => {
            words::NONE_YET_SHARE_ONE_OF_YOURS.text().into()
        }
        (LibraryKind::Entity, Owner::Yours) => words::NONE_YET_SELECT_CURVES_IN_A.text().into(),
        (LibraryKind::Material, Owner::Yours) => words::NONE_YET_SAVE_ONE_FROM_A_PART.text().into(),
        (LibraryKind::Material, Owner::Organisation) if state.pdm.org_admin() => {
            words::NONE_YET_SAVE_ONE_FROM_A_PART.text().into()
        }
        _ => words::NONE_YET.text().into(),
    };
    div()
        .px(px(8.))
        .py(px(4.))
        .text_size(px(12.))
        .text_color(c(t.ui.text_faint))
        .child(said)
        .into_any_element()
}

fn row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    kind: LibraryKind,
    r: &LibraryRow,
    pic: Option<AnyElement>,
    on: bool,
    show_rev: bool,
    show_saved: bool,
) -> impl IntoElement {
    let name = r.name.clone();
    let mut el = div()
        .id(gpui::SharedString::from(format!(
            "library-{}-{}",
            kind.word(),
            r.key
        )))
        .flex()
        .items_center()
        .gap(px(12.))
        .min_h(crate::kit::dense(44.))
        .px(px(8.))
        .rounded(crate::kit::radius(7.))
        .cursor_pointer()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .size(px(28.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(crate::kit::radius(7.))
                        .bg(c(t.ui.bg_elevated))
                        // a template's curves small
                        .child(pic.unwrap_or_else(|| {
                            ic(icon(kind), 14., t.ui.text_muted).into_any_element()
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(t.ui.text_strong))
                                .child(r.name.clone()),
                        )
                        .when(!r.summary.is_empty(), |d| {
                            d.child(
                                div()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(c(t.ui.text_muted))
                                    .child(r.summary.clone()),
                            )
                        }),
                ),
        )
        .when(show_rev, |d| {
            d.child(
                div()
                    .w(px(if kind == LibraryKind::Entity {
                        56.
                    } else {
                        44.
                    }))
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(r.revision.map(|n| n.to_string()).unwrap_or_default()),
            )
        })
        .when(show_saved, |d| {
            d.child(
                div()
                    .w(px(170.))
                    .flex_none()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(saved_said(r)),
            )
        })
        .on_click(command(
            state_entity,
            "library.pick",
            json!({ "kind": kind.word(), "key": r.key }),
        ));
    el = if on {
        el.bg(c(t.ui.bg_selected))
    } else {
        el.hover(|s| s.bg(c(t.ui.bg_hover)))
    };
    el.named(move || format!("library/{name}"))
}

/// The right island: the row picked, as it is used, and what can be done
/// with it.
pub fn detail(state_entity: &Entity<AppState>, state: &AppState, kind: LibraryKind) -> AnyElement {
    let t = &state.theme;
    let Some(r) = state.library_picked(kind) else {
        return crate::pdm_tab::empty(
            t,
            match kind {
                LibraryKind::Property => words::NO_PROPERTY_TEMPLATES_YET.text(),
                LibraryKind::Sheet => words::NO_SHEET_TEMPLATES_YET.text(),
                LibraryKind::Bend => words::NO_BEND_TABLES_YET.text(),
                LibraryKind::Entity => words::NO_SKETCH_ENTITY_TEMPLATES_YET.text(),
                LibraryKind::Material => words::NO_MATERIALS_YET.text(),
            },
        );
    };
    let ro = state.library_read_only(&r);
    let args = json!({ "kind": kind.word(), "key": r.key });
    let chip = match (r.owner, r.revision) {
        (Owner::Organisation, Some(n)) if kind == LibraryKind::Entity => {
            words::version_n(&n).to_string()
        }
        (Owner::Organisation, Some(n)) => words::rev_n(&n).to_string(),
        (Owner::Organisation, None) => words::ORGANISATION.text().into(),
        (Owner::Yours, _) => words::YOURS.text().into(),
        (Owner::Cad, _) => words::BUILT_IN.text().into(),
    };
    // the chip says whose; this, who saved one of the organisation's
    let meta = match r.owner {
        // "Saved by <who>, 2 days ago"; who unknown, "Saved 2 days ago"
        Owner::Organisation => Some(saved_said(&r))
            .filter(|s| !s.is_empty())
            .map(|s| match r.by {
                Some(_) => words::saved_by_s(&s).to_string(),
                None => words::saved_s(&s).to_string(),
            }),
        Owner::Yours | Owner::Cad => None,
    };
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .px(px(18.))
        .pt(px(16.))
        .pb(px(18.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(match state.look_edit_of(&r.key) {
                    Some(_) => div()
                        .flex_1()
                        .min_w_0()
                        .child(crate::look_edit_views::name(state_entity, state)),
                    None => div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(r.name.clone()),
                })
                .child(
                    div()
                        .flex_none()
                        .h(px(20.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded(px(10.))
                        .bg(c(t.ui.bg_elevated))
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_muted))
                        .child(chip),
                ),
        )
        .children(meta.map(|meta| {
            div()
                .mt(px(-8.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(meta)
        }));
    if r.owner == Owner::Organisation && ro {
        col = col.child(
            div()
                .flex()
                .items_start()
                .gap(px(9.))
                .px(px(11.))
                .py(px(9.))
                .rounded(crate::kit::radius(8.))
                .bg(c(t.ui.bg_base))
                .child(div().mt(px(2.)).child(ic("lock", 13., t.ui.text_muted)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(c(t.ui.text))
                        .child(read_only_said(kind)),
                ),
        );
    }
    // what can be done, the first of them the one most asked for
    let mut acts: Vec<AnyElement> = vec![];
    let b = |id: &'static str,
             label: &str,
             icon: &'static str,
             kind: Btn,
             cmd: &'static str,
             args: serde_json::Value| {
        btn(state_entity, t, id, label, Some(icon), kind, cmd, args).into_any_element()
    };
    match kind {
        LibraryKind::Property => {
            if !ro {
                acts.push(b(
                    "library-open",
                    words::EDIT.text(),
                    "pencil",
                    Btn::Primary,
                    "library.open",
                    args.clone(),
                ));
            }
            let label = if r.owner == Owner::Organisation {
                words::DUPLICATE_TO_MY_TEMPLATES.text()
            } else {
                words::DUPLICATE.text()
            };
            acts.push(b(
                "library-duplicate",
                label,
                "copy",
                if ro { Btn::Primary } else { Btn::Outline },
                "library.duplicate",
                args.clone(),
            ));
        }
        LibraryKind::Sheet => {
            if r.owner == Owner::Yours || (r.owner == Owner::Organisation && !ro) {
                acts.push(b(
                    "library-open",
                    words::OPEN_TEMPLATE.text(),
                    "pencil",
                    Btn::Primary,
                    "library.open",
                    args.clone(),
                ));
            }
            // the app's own is never changed: opened, it starts one of the
            // user's from it (`template.open`'s way with them)
            if r.owner == Owner::Cad {
                acts.push(b(
                    "library-open",
                    words::NEW_SHEET_TEMPLATE_FROM_THIS.text(),
                    "plus",
                    Btn::Primary,
                    "library.open",
                    args.clone(),
                ));
            }
            if r.owner == Owner::Organisation {
                acts.push(b(
                    "library-duplicate",
                    words::SAVE_A_COPY_TO_YOURS.text(),
                    "copy",
                    if ro { Btn::Primary } else { Btn::Outline },
                    "library.duplicate",
                    args.clone(),
                ));
            }
            if r.owner == Owner::Yours {
                acts.push(b(
                    "library-reveal",
                    words::SHOW_IN_FINDER.text(),
                    "folder",
                    Btn::Outline,
                    "template.reveal",
                    json!({ "key": r.key }),
                ));
            }
        }
        LibraryKind::Bend => {
            if r.owner == Owner::Organisation {
                acts.push(b(
                    "library-duplicate",
                    words::SAVE_TO_MY_TABLES.text(),
                    "copy",
                    if ro { Btn::Primary } else { Btn::Outline },
                    "library.duplicate",
                    args.clone(),
                ));
            }
        }
        LibraryKind::Material => acts.extend(crate::look_edit_views::acts(state_entity, state, &r)),
        // a file of the user's opens, is shown in its folder and, for an
        // admin, shared; the organisation's is saved as a copy of theirs
        LibraryKind::Entity => match r.owner {
            Owner::Yours => {
                acts.push(b(
                    "library-open",
                    words::OPEN.text(),
                    "pencil",
                    Btn::Primary,
                    "library.open",
                    args.clone(),
                ));
                if state.library_shows_org() && state.pdm.org_admin() {
                    acts.push(b(
                        "library-share",
                        words::SHARE_WITH_ORGANISATION.text(),
                        "upload",
                        Btn::Outline,
                        "library.share",
                        args.clone(),
                    ));
                }
                acts.push(b(
                    "library-reveal",
                    words::SHOW_IN_FINDER.text(),
                    "folder",
                    Btn::Outline,
                    "library.reveal",
                    args.clone(),
                ));
            }
            _ => acts.push(b(
                "library-duplicate",
                words::SAVE_A_COPY_TO_YOURS.text(),
                "copy",
                Btn::Primary,
                "library.duplicate",
                args.clone(),
            )),
        },
    }
    if !acts.is_empty() {
        col = col.child(div().flex().flex_wrap().gap(px(8.)).children(acts));
    }
    col = match kind {
        LibraryKind::Property => col.children(property_card(state, &r)),
        LibraryKind::Sheet => col.children(sheet_shown(state_entity, state, &r)),
        LibraryKind::Bend => col.children(bend_shown(state, &r)),
        LibraryKind::Entity => col.children(entity_shown(state, &r)),
        LibraryKind::Material => {
            col.children(crate::look_edit_views::shown(state_entity, state, &r))
        }
    };
    let delete = match (kind, r.owner) {
        _ if state.look_edit_of(&r.key).is_some() => None,
        (_, Owner::Cad) => None,
        (_, Owner::Organisation) if ro => None,
        (LibraryKind::Property, _) => Some(words::DELETE.text()),
        (_, Owner::Organisation) => Some(words::DELETE.text()),
        // a file of one's own: the folder is the way (Show in Finder)
        (LibraryKind::Sheet | LibraryKind::Entity, _) => None,
        (LibraryKind::Bend | LibraryKind::Material, _) => Some(words::DELETE_2.text()),
    };
    if let Some(label) = delete {
        col = col.child(
            div()
                .id("library-delete")
                .flex()
                .items_center()
                .gap(px(7.))
                .h(crate::kit::dense(28.))
                .px(px(10.))
                .ml(px(-10.))
                .rounded(crate::kit::radius(7.))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(t.ui.error))
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic("trash", 13., t.ui.error))
                .child(label)
                .on_click(command(state_entity, "library.delete", args.clone()))
                .named(move || format!("button/{label}")),
        );
    }
    let (pane, scroll) = crate::controls::scroll_y(format!("library-detail-{}", kind.word()));
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(crate::controls::with_thumb(
            pane.size_full().child(col),
            scroll,
            true,
            t,
        ))
        .into_any_element()
}

/// A sketch entity template's detail: the organisation's versions, newest
/// first, with who saved each and when; a file of the user's, where it is
/// and, with Imbrex off, that a file has no versions. Where a template is
/// used, in a sentence ("3 parts: 2 at version 4, 1 at version 3"), then
/// each document with the version its sketches keep.
fn used_in(users: &[pdm_protocol::EntityTemplateUser]) -> (String, Vec<String>) {
    use pdm_protocol::ItemKind;
    if users.is_empty() {
        return (words::NOT_USED_IN_THE_NEWEST_VERSION.text().into(), vec![]);
    }
    let mut items: Vec<pdm_protocol::ItemId> = users.iter().map(|u| u.item).collect();
    items.sort_by_key(|i| i.0);
    items.dedup();
    let n = items.len();
    // the message's own choice of word: drawings, parts, or documents of both
    let kind = if users.iter().all(|u| u.kind == ItemKind::Drawing) {
        "drawing"
    } else if users.iter().all(|u| u.kind == ItemKind::Part) {
        "part"
    } else {
        "document"
    };
    let counted = words::n_documents(kind, n).to_string();
    // each version kept, newest first, with how many documents keep it
    let mut by: Vec<(u32, usize)> = vec![];
    for u in users {
        let keep = users
            .iter()
            .filter(|x| x.revision == u.revision)
            .map(|x| x.item.0)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        if !by.iter().any(|(r, _)| *r == u.revision) {
            by.push((u.revision, keep));
        }
    }
    by.sort_by(|a, b| b.0.cmp(&a.0));
    let said = match by.as_slice() {
        [(r, _)] => words::n_noun_all_at_version_r(&counted, &n, &r).to_string(),
        _ => words::counted_versions(
            &counted,
            &by.iter()
                .map(|(r, k)| words::k_at_version_r(&k, &r).to_string())
                .collect::<Vec<_>>()
                .join(cad_words::app::LIST_SEPARATOR.text()),
        )
        .to_string(),
    };
    let rows = users
        .iter()
        .map(|u| match u.count {
            0 | 1 => words::title_version_revision(&u.revision, &u.title).to_string(),
            k => words::title_version_revision_k_copies(&k, &u.revision, &u.title).to_string(),
        })
        .collect();
    (said, rows)
}

/// A sketch entity template's row's picture: the
/// organisation's at its version, a file of this computer's.
fn entity_picture(state: &AppState, r: &LibraryRow) -> Option<AnyElement> {
    use crate::app_entity_library::PictureOf;
    let of = if let Some(id) = r.key.strip_prefix("shared:") {
        let id = pdm_protocol::EntityTemplateId(uuid::Uuid::parse_str(id).ok()?);
        PictureOf::Shared(id, r.revision?)
    } else {
        PictureOf::File(std::path::PathBuf::from(r.key.strip_prefix("file:")?))
    };
    crate::sketch_pane::template_picture(state, &of, 22., 22.)
}

fn entity_shown(state: &AppState, r: &LibraryRow) -> Option<AnyElement> {
    let t = &state.theme;
    let line = |text: String, faint: bool| {
        div()
            .min_w_0()
            .text_size(px(12.))
            .line_height(px(17.))
            .text_color(c(if faint { t.ui.text_muted } else { t.ui.text }))
            .child(text)
    };
    let mut col = div().flex().flex_col().gap(px(6.));
    match r.owner {
        Owner::Organisation => {
            let id = r.key.strip_prefix("shared:")?;
            let entry = state
                .pdm
                .entity_templates
                .iter()
                .find(|t| t.id.0.to_string() == id)?;
            let now = crate::pdm_time::now_ms();
            col = col.child(sec(t, words::VERSIONS.text()));
            let versions = state
                .pdm
                .entity_versions
                .get(&entry.id)
                .filter(|v| !v.is_empty());
            match versions {
                Some(list) => {
                    for v in list {
                        let when = cad_words::lowered(&crate::pdm_time::when(v.at, now));
                        let by =
                            v.by.as_ref()
                                .map_or(String::new(), |u| words::by_name(&u.name).to_string());
                        let newest = if v.revision == entry.revision {
                            words::NEWEST.text()
                        } else {
                            ""
                        };
                        col = col.child(line(
                            words::version_revision_newest_saved_when_by(
                                &by,
                                &newest,
                                &v.revision,
                                &when,
                            )
                            .to_string(),
                            v.revision != entry.revision,
                        ));
                        if !v.changed.is_empty() {
                            col = col.child(line(v.changed.clone(), true));
                        }
                    }
                }
                None => {
                    col = col.child(line(
                        words::version_revision_newest(&entry.revision).to_string(),
                        false,
                    ));
                }
            }
            // where it is used
            if let Some(users) = state.pdm.entity_used.get(&entry.id) {
                col = col.child(sec(t, words::USED_IN.text()));
                let (said, rows) = used_in(users);
                col = col.child(line(said, users.is_empty()));
                for r in rows {
                    col = col.child(line(r, true));
                }
            }
        }
        Owner::Yours => {
            let path = r.key.strip_prefix("file:")?;
            col = col
                .child(sec(t, words::FILE.text()))
                .child(line(path.to_owned(), true));
            if !state.library_shows_org() {
                col = col.child(line(
                    words::A_FILE_ON_THIS_COMPUTER_HAS.text().to_owned(),
                    false,
                ));
            }
        }
        Owner::Cad => return None,
    }
    Some(col.into_any_element())
}

/// A section's heading in the detail.
fn sec(t: &Theme, text: &'static str) -> Div {
    div().mb(px(-6.)).child(heading(t, text))
}

/// A property template as a model's Properties panel shows it, read only:
/// its core properties, then its own under its name.
fn property_card(state: &AppState, r: &LibraryRow) -> Option<AnyElement> {
    let t = &state.theme;
    let tpl = match r.owner {
        Owner::Organisation => state
            .pdm
            .property_templates
            .iter()
            .find(|s| s.id.0.to_string() == r.key)
            .map(from_shared)?,
        _ => state
            .library
            .property_templates
            .iter()
            .find(|x| template_key(x) == Some(r.key.as_str()))?
            .clone(),
    };
    let d = Draft::of(&tpl);
    let label_w = crate::kit::dense(112.);
    let line = |label: String, required: bool, value: AnyElement| {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(crate::kit::dense(30.))
            .px(px(12.))
            .child(
                div()
                    .w(label_w)
                    .flex_none()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.5))
                    .text_color(c(t.ui.text_muted))
                    .child(if required {
                        format!("{label} *")
                    } else {
                        label
                    }),
            )
            .child(value)
    };
    let field = |text: String, set: bool, chevron: bool| {
        div()
            .flex_1()
            .min_w_0()
            .h(crate::kit::dense(24.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.bg_base))
            .text_size(px(12.5))
            .text_color(c(if set {
                t.ui.text_strong
            } else {
                t.ui.text_muted
            }))
            .child(div().flex_1().min_w_0().truncate().child(text))
            .when(chevron, |d| {
                d.child(ic("chevron-down", 9., t.ui.text_muted))
            })
            .into_any_element()
    };
    let group = |text: String| {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(crate::kit::dense(28.))
            .mt(px(4.))
            .px(px(12.))
            .child(heading(t, words::TEMPLATE_PROPERTIES.text()))
            .child(
                div()
                    .h(px(18.))
                    .px(px(7.))
                    .flex()
                    .items_center()
                    .rounded(px(9.))
                    .bg(c(t.ui.bg_elevated))
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(t.ui.text_muted))
                    .child(text),
            )
    };
    let mut card = div()
        .flex()
        .flex_col()
        .pb(px(8.))
        .rounded(crate::kit::radius(10.))
        .border_1()
        .border_color(c(t.ui.border))
        .child(
            div()
                .h(crate::kit::dense(28.))
                .mt(px(4.))
                .px(px(12.))
                .flex()
                .items_center()
                .child(heading(t, words::CORE_PROPERTIES.text())),
        )
        .child(line(
            words::TITLE.text().into(),
            false,
            div()
                .flex_1()
                .px(px(8.))
                .text_size(px(12.5))
                .text_color(c(t.ui.text_muted))
                .child(words::THE_MODELS_NAME.text())
                .into_any_element(),
        ));
    for (i, (_, name)) in crate::app_state::property_templates::CORE_ROWS
        .iter()
        .enumerate()
    {
        let s = &d.core[i];
        let set = !s.starts.trim().is_empty();
        card = card.child(line(
            (*name).text().to_owned(),
            s.required,
            field(
                if set {
                    s.starts.clone()
                } else {
                    words::NOT_SET.text().into()
                },
                set,
                false,
            ),
        ));
    }
    card = card.child(group(tpl.name.clone()));
    if d.properties.is_empty() {
        card = card.child(
            div()
                .px(px(12.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(words::NONE_YET.text()),
        );
    }
    for p in &d.properties {
        let starts = p.starts.trim();
        let set = !starts.is_empty();
        let value = match &p.kind {
            Kind::YesNo => {
                let on = starts == "yes";
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(
                        div()
                            .size(px(15.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(c(if on { t.ui.accent } else { t.ui.text_muted }))
                            .when(on, |d| {
                                d.bg(c(t.ui.accent)).child(ic("check", 10., t.ui.accent_fg))
                            }),
                    )
                    .child(match starts {
                        "yes" => words::YES.text(),
                        "no" => words::NO.text(),
                        _ => words::NOT_SET.text(),
                    })
                    .into_any_element()
            }
            Kind::Number { unit } if set && !unit.trim().is_empty() => {
                field(format!("{starts} {}", unit.trim()), true, false)
            }
            Kind::Choice { .. } => field(
                if set {
                    starts.to_owned()
                } else {
                    words::NOT_SET.text().into()
                },
                set,
                true,
            ),
            _ => field(
                if set {
                    starts.to_owned()
                } else {
                    words::NOT_SET.text().into()
                },
                set,
                false,
            ),
        };
        card = card.child(line(property_label(p), p.required, value));
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(sec(t, words::AS_A_MODEL_SHOWS_IT.text()))
            .child(card)
            .into_any_element(),
    )
}

/// A sheet's paper, way up and place, as its tab says it: "A3 landscape,
/// first".
fn fit_said(f: &Fit) -> String {
    let paper = match f.paper {
        Paper::Custom => {
            let s = f.size();
            let n =
                |v: f64| crate::drawing_edit::PAPER.number(v, cad_core::units::Quantity::Length);
            format!("{} × {}", n(s[0]), n(s[1]))
        }
        p => p.label().to_owned(),
    };
    // the message's choices
    let way = f.orientation.id();
    let role = match f.role {
        SheetRole::First => "first",
        SheetRole::Following => "following",
    };
    words::paper_way_role(&paper, role, way).to_string()
}

/// A sheet template drawn, a tab per sheet it has.
fn sheet_shown(
    state_entity: &Entity<AppState>,
    state: &AppState,
    r: &LibraryRow,
) -> Option<AnyElement> {
    let t = &state.theme;
    let e = state
        .templates
        .library
        .templates
        .iter()
        .find(|e| e.key == r.key)?;
    let fits: Vec<Fit> = if e.sheets.is_empty() {
        vec![Fit::new(
            Paper::A3,
            Orientation::Landscape,
            SheetRole::First,
        )]
    } else {
        e.sheets
            .iter()
            .map(|s| {
                let mut f = Fit::new(s.paper, s.orientation, s.role);
                f.custom = s.custom;
                f
            })
            .collect()
    };
    let k = state.library_view.sheet.min(fits.len() - 1);
    let fit = &fits[k];
    let mut d = e.make_for(words::PREVIEW.text(), "preview", fit);
    d.variables.push(cad_drawing::model::Variable {
        name: "title".into(),
        value: e.title.clone(),
        description: String::new(),
    });
    // a drawing's first sheet takes the template's first sheet and the ones
    // after it its following sheets, so a following sheet is drawn as a
    // second (as the pickers draw it)
    let shown = match fit.role {
        SheetRole::First => d.sheets.first()?.id,
        SheetRole::Following => {
            let second = d.add_sheet(fit.paper, fit.orientation, Some(e.key.clone()));
            if let Some(x) = d.sheet_mut(second) {
                x.custom = fit.custom;
            }
            second
        }
    };
    let laid = cad_drawing::layout::layout(&cad_drawing::layout::Input {
        drawing: &d,
        projections: &std::collections::BTreeMap::new(),
        ghosts: &Default::default(),
        refs: &Default::default(),
        system: cad_drawing::layout::System {
            date: String::new(),
            time: String::new(),
            file_name: String::new(),
        },
    });
    let sheet = laid.sheets.iter().find(|s| s.sheet == shown).cloned()?;
    let w = 330.0_f32;
    let h = (w * (sheet.size[1] / sheet.size[0]) as f32).min(330.);
    let w = h * (sheet.size[0] / sheet.size[1]) as f32;
    let mut out = div().flex().flex_col().gap(px(10.));
    if fits.len() > 1 {
        let segs: Vec<crate::controls::Segment<usize>> = fits
            .iter()
            .enumerate()
            .map(|(i, f)| crate::controls::Segment::new(i, fit_said(f)))
            .collect();
        let st = state_entity.clone();
        out = out.child(crate::controls::segmented(
            "library-sheets",
            t,
            crate::controls::Tone::Subtle,
            segs,
            Some(&k),
            move |i, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("library.sheet", json!({ "index": i }));
                    cx.notify();
                })
            },
        ));
    }
    Some(
        out.child(
            div()
                .flex()
                .justify_center()
                .p(px(12.))
                .rounded(crate::kit::radius(8.))
                .bg(c(t.ui.bg_base))
                .child(crate::template_views::sheet_drawn(sheet, w, h, t, true)),
        )
        .children((!e.description.is_empty()).then(|| {
            div()
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(c(t.ui.text))
                .child(e.description.clone())
        }))
        .into_any_element(),
    )
}

/// A material's or finish's sphere, as its row in a part has it.
fn look_picture(state: &AppState, r: &LibraryRow, size: f32) -> Option<AnyElement> {
    let (kind, id) = crate::app_state::library::look_of_key(&r.key)?;
    let look = state.look_library_of(&r.key).look_of(kind, id)?;
    Some(crate::part_panels::look_chip(&look, size))
}

/// A bend table's figures, how it reads between them and where they come
/// from; and how it is changed.
fn bend_shown(state: &AppState, r: &LibraryRow) -> Option<AnyElement> {
    let t = &state.theme;
    let table = match r.key.split_once(':') {
        Some(("shared", id)) => state
            .pdm
            .bend_tables
            .iter()
            .find(|x| x.id.0.to_string() == id)
            .and_then(|x| crate::sheet_tables::table_of_shared(x).ok())?,
        Some(("mine", id)) => state
            .library
            .bend_tables
            .iter()
            .find(|x| x.id == id)?
            .table
            .clone(),
        _ => return None,
    };
    let fig = |x: f64, places: usize| {
        let s = format!("{x:.places$}");
        Shown::new(if places == 3 {
            &s
        } else {
            s.trim_end_matches('0').trim_end_matches('.')
        })
        .to_string()
    };
    let cell = |text: String, strong: bool| {
        div()
            .flex_1()
            .text_size(px(12.))
            .text_color(c(if strong {
                t.ui.text_strong
            } else {
                t.ui.text_muted
            }))
            .child(text)
    };
    let mut grid = div()
        .flex()
        .flex_col()
        .py(px(4.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_base))
        .child(
            div()
                .flex()
                .gap(px(10.))
                .px(px(12.))
                .py(px(5.))
                .border_b_1()
                .border_color(c(t.ui.border))
                .child(cell(words::THICKNESS.text().into(), false))
                .child(cell("r/t".into(), false))
                .child(cell("K".into(), false)),
        );
    let one = table.rows().len() == 1;
    for row in table.rows() {
        grid = grid.child(
            div()
                .flex()
                .gap(px(10.))
                .px(px(12.))
                .py(px(5.))
                .child(cell(
                    if row.thickness == 0.0 {
                        words::ANY.text().into()
                    } else {
                        state
                            .default_units()
                            .show(row.thickness, cad_core::units::Quantity::Length)
                            .to_string()
                    },
                    true,
                ))
                .child(cell(
                    if one {
                        words::ANY.text().into()
                    } else {
                        fig(row.r_over_t, 3)
                    },
                    true,
                ))
                .child(cell(fig(row.k, 3), true)),
        );
    }
    let reads = if one {
        words::ONE_K_AT_ANY_RADIUS_AND.text()
    } else {
        match table.between() {
            cad_core::sheet_metal::Between::Straight => words::LINEAR_IN_R_T_BETWEEN_ROWS.text(),
            cad_core::sheet_metal::Between::Log => words::LINEAR_IN_LG_R_T_BETWEEN.text(),
        }
    };
    // where its figures come from, said plainly; not said, faint
    let (source, said) = match table.source().trim() {
        "" => (words::NO_SOURCE_GIVEN.text().to_owned(), false),
        s if table.strays_from_source() => (words::changed_by_hand_from(&s).to_string(), true),
        s => (words::from_s(&s).to_string(), true),
    };
    // read only, the banner says what a member does instead
    let changed = (!state.library_read_only(r)).then(|| {
        if r.owner == Owner::Organisation {
            words::TO_CHANGE_IT_EDIT_IT_IN.text()
        } else {
            words::TO_CHANGE_IT_EDIT_IT_IN_2.text()
        }
    });
    let note = |text: String| {
        div()
            .text_size(px(12.))
            .line_height(px(17.))
            .text_color(c(t.ui.text_muted))
            .child(text)
    };
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(note(source).when(said, |d| d.text_color(c(t.ui.text))))
            .child(sec(t, words::K_FACTORS.text()))
            .child(grid)
            .child(note(reads.into()))
            .children(changed.map(|x| note(x.into())))
            .into_any_element(),
    )
}

/// New Template… asking an admin whose the template is (each time): theirs, on this computer, or
/// the organisation's, in the PDM; a row each over the window, Cancel or Esc dropping it. Property
/// Templates then opens with the new one, its name waiting to be typed.
pub fn whose_dialog(st: &Entity<AppState>, s: &AppState) -> Option<AnyElement> {
    if !s.library_view.asking {
        return None;
    }
    let t = &s.theme;
    let org = s
        .pdm
        .org_name()
        .unwrap_or(words::THE_ORGANISATION_2.text())
        .to_owned();
    let row =
        |id: &'static str, icon: &'static str, title: String, note: &'static str, shared: bool| {
            let (border, bg) = (c(t.ui.accent), c(t.ui.bg_hover));
            let name = title.clone();
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(crate::kit::dense(12.))
                .px(crate::kit::dense(12.))
                .py(crate::kit::dense(10.))
                .rounded(crate::kit::radius(8.))
                .border_1()
                .border_color(c(t.ui.border))
                .cursor_pointer()
                .hover(move |x| x.border_color(border).bg(bg))
                .child(ic(icon, 20., t.ui.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(title),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(11.5))
                                .text_color(c(t.ui.text_faint))
                                .child(note),
                        ),
                )
                .on_click(command(
                    st,
                    "library.new",
                    json!({ "kind": "property", "shared": shared }),
                ))
                .named(move || format!("whose/{name}"))
        };
    let card = div()
        .id("library-whose")
        .w(crate::kit::dense(440.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(10.))
        .p(crate::kit::dense(18.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 10., 32.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(words::NEW_TEMPLATE_2.text()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(words::WHOSE_IS_IT.text()),
                ),
        )
        .child(row(
            "library-whose-mine",
            "tag",
            words::YOURS.text().into(),
            words::ONLY_ON_THIS_COMPUTER.text(),
            false,
        ))
        .child(row(
            "library-whose-org",
            "shield",
            words::org_s(&org).to_string(),
            words::EVERYONE_IN_THE_ORGANISATION_CAN_USE.text(),
            true,
        ))
        .child(
            div()
                .pt(crate::kit::dense(4.))
                .flex()
                .child(div().flex_1())
                .child(crate::file_views::button(
                    st,
                    t,
                    "library-whose-cancel".into(),
                    cad_words::app::CANCEL.text(),
                    Some(words::ESC.text()),
                    false,
                    ("library.new", json!({ "kind": "property", "cancel": true })),
                )),
        );
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(c(scrim))
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card)
            .into_any_element(),
    )
}

/// The Library tab: with the PDM off, the Library's pages beside a
/// sidebar of their own, the user's templates and tables alone; laid
/// out as the PDM tab is, its list's width the same.
pub fn tab(state_entity: &Entity<AppState>, state: &AppState, width: f32) -> AnyElement {
    let t = &state.theme;
    let kind = state.library_view.kind;
    let gap = f32::from(crate::kit::gap(6.));
    let island = || {
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .rounded(crate::kit::radius(10.))
            .bg(c(t.ui.bg_surface))
            .overflow_hidden()
    };
    let mut col = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(1.))
        .p(crate::kit::dense(6.))
        .child(
            div()
                .mt(px(6.))
                .mb(px(4.))
                .px(px(10.))
                .child(heading(t, words::LIBRARY.text())),
        );
    for k in LibraryKind::ALL {
        let on = k == kind;
        let count = state.library_rows(k).len();
        let mut r = div()
            .id(gpui::SharedString::from(format!(
                "library-tab-{}",
                k.word()
            )))
            .h(crate::kit::dense(28.))
            .px(crate::kit::dense(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(crate::kit::radius(6.))
            .text_size(px(13.))
            .text_color(c(if on { t.ui.text_strong } else { t.ui.text }))
            .cursor_pointer()
            .child(ic(
                icon(k),
                14.,
                if on { t.ui.text } else { t.ui.text_muted },
            ))
            .child(div().flex_1().min_w_0().truncate().child(k.title()))
            .when(count > 0, |d| {
                d.child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(count.to_string()),
                )
            })
            .on_click(command(
                state_entity,
                "library.show",
                json!({ "kind": k.word() }),
            ));
        r = if on {
            r.bg(c(t.ui.bg_selected)).font_weight(FontWeight::SEMIBOLD)
        } else {
            r.hover(|s| s.bg(c(t.ui.bg_hover)))
        };
        col = col.child(r.named(move || format!("library-page/{}", k.word())));
    }
    let side = div()
        .w(px(state.settings.left_pane))
        .flex_none()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_surface))
        .overflow_hidden()
        .child(col)
        .child(div().flex_1())
        // turned on, the PDM tab holds the Library, the organisation's
        // listed over the user's
        .when(!state.pdm.on(), |d| {
            d.child(
                div()
                    .px(px(16.))
                    .pt(px(10.))
                    .pb(px(12.))
                    .text_size(px(11.5))
                    .line_height(px(16.))
                    .text_color(c(t.ui.text_faint))
                    .child(words::TO_SEE_YOUR_ORGANISATIONS_TOO_TURN.text()),
            )
        });
    let sidebar = div()
        .relative()
        .flex_none()
        .flex()
        .child(side)
        .child(crate::shell::pane_edge(state_entity, state));
    // the list as wide as dragged, the one picked in what is left
    let rest = width - 2. * gap - state.settings.left_pane - gap;
    let room = rest - gap - crate::pdm_view::INSPECTOR_MIN;
    state.pdm.view.list_room.set(room);
    let list_w = state
        .settings
        .pdm_list
        .min(room)
        .max(crate::settings::PDM_LIST.0.min(rest / 2.));
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .gap(px(gap))
        .child(sidebar)
        .child(
            div()
                .relative()
                .w(px(list_w))
                .flex_none()
                .flex()
                .child(
                    island()
                        .flex_1()
                        .child(list(state_entity, state, kind, list_w)),
                )
                .child(crate::pdm_tab::list_edge(state_entity, state, list_w)),
        )
        .child(island().flex_1().child(detail(state_entity, state, kind)))
        .into_any_element()
}
