//! The views of bookmarks, the Search page and the bill of materials
//! (`pdm_browse`): each project's bookmarks nested under it in the
//! sidebar, a project's top and a bookmark's page, the Search page with
//! its filters and Smart Bookmarks, the bill of materials with its way
//! back, the item's bookmarks on the right, the Bookmark… popover and the
//! bookmark dialogs. Rows drag onto bookmarks (a link: the item stays
//! where it is). Views only: everything runs a command.

use crate::app_state::AppState;
use crate::kit::{c, command, ic};
use crate::pdm_browse::{
    self as browse, BookmarkDialog, FIND, Facet, NAME, POP_FIND, children, facet_summary,
    facet_values, mass_text, material,
};
use crate::pdm_dialogs::Dialog;
use crate::pdm_marks::{Btn, btn, heading, input, kind_icon, mono, revision, state_mark};
use crate::pdm_tab::{
    Rows, columns, empty, filters, grid, header, offline_banner, store_banner, table,
};
use crate::pdm_view::{Layout, Page, shown};
use cad_brand::pdm;
use cad_theme::Theme;
use cad_words::ui::pdm_browse_views as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use pdm_protocol::{BomVersions, BookmarkId, ItemId, ItemSummary, ProjectId, VersionId};
use serde_json::{Value, json};

/// How wide a bill of materials asks the middle island to be, room
/// allowing: its seven columns.
pub const BOM_W: f32 = 860.0;

/// A list row dragged onto a bookmark.
#[derive(Clone)]
pub struct ItemDrag {
    pub item: ItemId,
    pub title: String,
}

/// Runs `pdm.ui`'s `menu` with `args`, below where it was pressed:
/// a filter's ticks, a bill's versions.
fn menu_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: impl Into<gpui::SharedString>,
    text: String,
    active: bool,
    args: Value,
) -> gpui::Stateful<Div> {
    let st = state_entity.clone();
    div()
        .id(id.into())
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(9.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(if active { t.ui.accent } else { t.ui.border }))
        .bg(c(if active { t.ui.accent_bg } else { t.ui.bg_base }))
        .text_size(px(12.))
        .text_color(c(if active { t.ui.text_strong } else { t.ui.text }))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(text)
        .child(ic("chevron-down", 12., t.ui.text_muted))
        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            let mut a = args.clone();
            a["what"] = json!("menu");
            a["at"] = json!([f32::from(ev.position.x), f32::from(ev.position.y)]);
            st.update(cx, |s, cx| {
                s.run("pdm.ui", a);
                cx.notify();
            })
        })
}

/// The right-click menu of a row: `which` with `args`, where pressed.
fn on_right(
    state_entity: &Entity<AppState>,
    el: gpui::Stateful<Div>,
    args: Value,
) -> gpui::Stateful<Div> {
    let st = state_entity.clone();
    el.on_mouse_down(gpui::MouseButton::Right, move |ev, _, cx| {
        cx.stop_propagation();
        let mut a = args.clone();
        a["what"] = json!("menu");
        a["at"] = json!([f32::from(ev.position.x), f32::from(ev.position.y)]);
        st.update(cx, |s, cx| {
            s.run("pdm.ui", a);
            cx.notify();
        })
    })
}

/// A plain bookmark's row takes items dropped on it: linked, lit while one
/// is over it.
fn drop_target(
    state_entity: &Entity<AppState>,
    t: &Theme,
    el: gpui::Stateful<Div>,
    bookmark: BookmarkId,
) -> gpui::Stateful<Div> {
    let (bg, border) = (t.ui.accent_bg, t.ui.accent);
    let st = state_entity.clone();
    el.drag_over::<ItemDrag>(move |s, _, _, _| s.bg(c(bg)).border_color(c(border)))
        .on_drop::<ItemDrag>(move |d, _, cx| {
            let item = d.item;
            st.update(cx, |s, cx| {
                s.run(
                    "pdm.bookmark",
                    json!({ "bookmark": bookmark, "item": item, "on": true }),
                );
                cx.notify();
            })
        })
}

/// What a list row or card gets besides its click: it drags onto a
/// bookmark, and its right-click offers Open, Item Page, Bill of
/// Materials, Bookmark… and, on a bookmark's page, Remove from it.
pub(crate) fn item_row_extras(
    state_entity: &Entity<AppState>,
    state: &AppState,
    el: gpui::Stateful<Div>,
    s: &ItemSummary,
    rows: &Rows,
) -> gpui::Stateful<Div> {
    let theme = state.theme.clone();
    let mut args = json!({ "which": "item", "item": s.id });
    if let Some(b) = rows.within {
        args["bookmark"] = json!(b);
    }
    // in Recent its menu's Open opens what the row does
    if rows.opened {
        args["recent"] = json!(true);
    }
    let el = on_right(state_entity, el, args);
    el.on_drag(
        ItemDrag {
            item: s.id,
            title: s.title.clone(),
        },
        move |d, _, _, cx| {
            gpui::AppContext::new(cx, |_| {
                crate::drawing_panels::StyleDragGhost::new(d.title.clone(), &theme)
            })
        },
    )
}

/// "2 bookmarks · 5 items", or a Smart Bookmark's words.
fn bookmark_sub(state: &AppState, b: &pdm_protocol::Bookmark) -> String {
    if b.search.is_some() {
        return words::SMART_BOOKMARK.text().into();
    }
    let n = children(&state.pdm.browse.bookmarks, b.project, Some(b.id)).len();
    let items = words::n_items(&b.items.len()).to_string();
    match n {
        0 => items,
        n => words::n_bookmarks_items(&items, &n).to_string(),
    }
}

fn bookmark_icon(b: &pdm_protocol::Bookmark) -> &'static str {
    if b.search.is_some() {
        "bookmark-search"
    } else {
        "bookmark"
    }
}

/// What opening a bookmark runs: its page, or a Smart Bookmark's search.
fn open_bookmark(b: &pdm_protocol::Bookmark) -> (&'static str, Value) {
    if b.search.is_some() {
        ("pdm.search", json!({ "smart": b.id }))
    } else {
        ("pdm.show", json!({ "bookmark": b.id }))
    }
}

// ------------------------------------------------------------ the sidebar

/// A project's bookmarks under it in the sidebar, nested, Smart Bookmarks
/// after: a click opens one, its chevron opens what is inside, a
/// right-click offers New Bookmark Inside, Rename, Delete; items dropped
/// on a plain one are linked into it.
pub(crate) fn sidebar_bookmarks(
    state_entity: &Entity<AppState>,
    state: &AppState,
    project: ProjectId,
    page: &Page,
    mut col: Div,
) -> Div {
    let t = &state.theme;
    let b = &state.pdm.browse;
    // depth-first, each bookmark's open ones under it
    let mut stack: Vec<(&pdm_protocol::Bookmark, usize)> = children(&b.bookmarks, project, None)
        .into_iter()
        .rev()
        .map(|x| (x, 1))
        .collect();
    while let Some((bm, depth)) = stack.pop() {
        let kids = children(&b.bookmarks, project, Some(bm.id));
        let open = b.open.contains(&bm.id);
        let on = match page {
            Page::Bookmark { bookmark } => *bookmark == bm.id,
            Page::Search => b.smart == Some(bm.id),
            _ => false,
        };
        let chevron = div()
            .id(gpui::SharedString::from(format!(
                "pdm-bm-toggle-{}",
                bm.id.0
            )))
            .w(px(12.))
            .flex_none()
            .child(if kids.is_empty() {
                div().into_any_element()
            } else {
                ic(
                    if open {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    11.,
                    t.ui.text_faint,
                )
                .into_any_element()
            })
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(command(
                state_entity,
                "pdm.ui",
                json!({ "what": "toggle_bookmark", "bookmark": bm.id }),
            ));
        let (cmd, args) = open_bookmark(bm);
        let count = (bm.search.is_none() && !bm.items.is_empty()).then_some(bm.items.len());
        let mut r = div()
            .id(gpui::SharedString::from(format!("pdm-bm-{}", bm.id.0)))
            .h(crate::kit::dense(28.))
            .pl(crate::kit::dense(4. + depth as f32 * 14.))
            .pr(crate::kit::dense(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(crate::kit::radius(6.))
            .border_1()
            .border_color(gpui::transparent_black())
            .text_size(px(13.))
            .text_color(c(if on { t.ui.text_strong } else { t.ui.text }))
            .cursor_pointer()
            .child(chevron)
            .child(ic(
                bookmark_icon(bm),
                14.,
                if on { t.ui.text } else { t.ui.text_muted },
            ))
            .child(div().flex_1().min_w_0().truncate().child(bm.name.clone()))
            .children(count.map(|n| {
                div()
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_faint))
                    .child(n.to_string())
            }))
            .on_click(command(state_entity, cmd, args));
        r = if on {
            r.bg(c(t.ui.bg_selected)).font_weight(FontWeight::SEMIBOLD)
        } else {
            r.hover(|s| s.bg(c(t.ui.bg_hover)))
        };
        r = on_right(
            state_entity,
            r,
            json!({ "which": "bookmark", "bookmark": bm.id }),
        );
        if bm.search.is_none() {
            r = drop_target(state_entity, t, r, bm.id);
        }
        col = col.child(r);
        if open {
            for k in kids.into_iter().rev() {
                stack.push((k, depth + 1));
            }
        }
    }
    col
}

// ------------------------------------------------------------ the middle

/// Bookmarks as rows at the head of a list: a click goes in (a Smart
/// Bookmark's, its search), items drop onto plain ones.
pub(crate) fn bookmark_rows(
    state_entity: &Entity<AppState>,
    state: &AppState,
    ids: &[BookmarkId],
) -> Vec<AnyElement> {
    let t = &state.theme;
    let bms = &state.pdm.browse.bookmarks;
    ids.iter()
        .filter_map(|id| bms.iter().find(|b| b.id == *id))
        .map(|b| {
            let (cmd, args) = open_bookmark(b);
            let row = div()
                .id(gpui::SharedString::from(format!("pdm-bm-row-{}", b.id.0)))
                .h(px(48.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(crate::kit::radius(6.))
                .border_1()
                .border_color(gpui::transparent_black())
                .cursor_pointer()
                .hover(|x| x.bg(c(t.ui.bg_hover)))
                .child(
                    div()
                        .size(px(32.))
                        .flex_none()
                        .rounded(crate::kit::radius(6.))
                        .border_1()
                        .border_color(c(t.ui.border))
                        .bg(c(t.ui.bg_base))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(ic(bookmark_icon(b), 16., t.ui.text_muted)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(c(t.ui.text_strong))
                                .child(b.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(t.ui.text_faint))
                                .child(bookmark_sub(state, b)),
                        ),
                )
                .child(ic("chevron-right", 11., t.ui.text_faint))
                .on_click(command(state_entity, cmd, args));
            let row = on_right(
                state_entity,
                row,
                json!({ "which": "bookmark", "bookmark": b.id }),
            );
            let row = if b.search.is_none() {
                drop_target(state_entity, t, row, b.id)
            } else {
                row
            };
            row.into_any_element()
        })
        .collect()
}

/// The page around a list: its crumbs, its title and what it says under
/// it, a button beside, its search, the banners, the filters, then the
/// list.
fn list_frame(
    state_entity: &Entity<AppState>,
    state: &AppState,
    crumbs: Div,
    title: Div,
    search_hint: &str,
    body: AnyElement,
) -> Div {
    let mut page = div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(18.))
        .pt(px(14.))
        .pb(px(8.))
        .child(crumbs)
        .child(title)
        .child(input(
            state_entity,
            state,
            browse::LIST_SEARCH,
            search_hint,
            Some("search"),
            1,
        ));
    if let Some(b) =
        offline_banner(state_entity, state).or_else(|| store_banner(state_entity, state))
    {
        page = page.child(b);
    }
    page.child(filters(state_entity, state))
        .child(div().flex_1().min_h_0().flex().flex_col().child(body))
}

/// Crumbs: the organisation, then each place, a click going there.
fn crumbs(
    state: &AppState,
    places: Vec<(String, &'static str, Value)>,
    state_entity: &Entity<AppState>,
) -> Div {
    let t = &state.theme;
    let mut row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(state.pdm.org_name().unwrap_or_default().to_owned());
    for (n, (label, cmd, args)) in places.into_iter().enumerate() {
        row = row.child(ic("chevron-right", 10., t.ui.text_faint)).child(
            div()
                .id(gpui::SharedString::from(format!("pdm-crumb-{n}")))
                .cursor_pointer()
                .hover(|x| x.text_color(c(t.ui.text)))
                .child(label)
                .on_click(command(state_entity, cmd, args)),
        );
    }
    row
}

/// The title row: the page's name and what it holds, New Bookmark beside
/// (an editor's).
fn title_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    icon: Option<&'static str>,
    title: &str,
    sub: String,
    new_in: Option<Value>,
) -> Div {
    let t = &state.theme;
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .children(icon.map(|i| ic(i, 17., t.ui.text_muted)))
        .child(div().flex_1().min_w_0().child(header(t, title, sub)))
        .children(new_in.map(|a| {
            btn(
                state_entity,
                t,
                "pdm-new-bookmark",
                words::NEW_BOOKMARK.text(),
                Some("bookmark-plus"),
                Btn::Outline,
                "pdm.bookmark_new",
                a,
            )
        }))
}

/// What the server last said, when offline; else `normal`.
fn offline_or(state: &AppState, normal: String) -> String {
    let p = &state.pdm;
    match &p.link {
        crate::pdm_state::Link::Offline { .. }
        | crate::pdm_state::Link::Busy { .. }
        | crate::pdm_state::Link::Elsewhere { .. } => match p.last_heard {
            Some(at) => {
                words::as_the_server_last_said_at(&(crate::pdm_time::clock(at))).to_string()
            }
            None => words::AS_THE_SERVER_LAST_SAID.text().into(),
        },
        _ => normal,
    }
}

/// The list itself: a table or a grid, or what to say when it is empty.
fn list_body(
    state_entity: &Entity<AppState>,
    state: &AppState,
    items: &[&ItemSummary],
    rows: &Rows,
    loaded: bool,
    none: &str,
) -> AnyElement {
    let t = &state.theme;
    let p = &state.pdm;
    if !loaded {
        return empty(
            t,
            if p.online() {
                words::LOADING.text()
            } else {
                p.not_loaded().text()
            },
        );
    }
    if items.is_empty() && rows.bookmarks.is_empty() {
        return empty(t, none);
    }
    if p.view.layout == Layout::Grid {
        grid(state_entity, state, items, rows).into_any_element()
    } else {
        table(state_entity, state, items, rows).into_any_element()
    }
}

/// The list's own filters and search, as the project and bookmark pages
/// apply them.
fn filtered<'a>(state: &AppState, items: Vec<&'a ItemSummary>) -> Vec<&'a ItemSummary> {
    let p = &state.pdm;
    let q = p.view.text(browse::LIST_SEARCH).to_owned();
    items
        .into_iter()
        .filter(|s| {
            shown(
                s,
                crate::pdm_tab::row_state(state, s),
                &p.view.filters,
                &q,
                p.me_id(),
            )
        })
        .collect()
}

/// A project's top : its bookmarks, then the items none of them holds. A
/// search looks at every item in the project.
pub(crate) fn project_page(
    state_entity: &Entity<AppState>,
    state: &AppState,
    project: ProjectId,
    width: f32,
) -> Div {
    let p = &state.pdm;
    let all: &[ItemSummary] = p.lists.get(&project).map(Vec::as_slice).unwrap_or(&[]);
    let bms = &p.browse.bookmarks;
    let searching = !p.view.text(browse::LIST_SEARCH).trim().is_empty();
    let tops: Vec<BookmarkId> = children(bms, project, None).iter().map(|b| b.id).collect();
    let loose = browse::unbookmarked(all, bms, project);
    let n_loose = loose.len();
    let items = if searching {
        filtered(state, all.iter().collect())
    } else {
        filtered(state, loose)
    };
    let name = p.project_name(project);
    let sub = offline_or(
        state,
        if searching {
            words::n_items_found_in_the_project(&items.len()).to_string()
        } else {
            words::bookmarks_items_in_none_of_them(
                &words::n_bookmarks(&tops.len()).to_string(),
                &words::n_items(&n_loose).to_string(),
            )
            .to_string()
        },
    );
    let edits = p.role(project) >= Some(pdm_protocol::Role::Editor);
    let rows = Rows {
        bookmarks: if searching { Vec::new() } else { tops },
        show_place: searching,
        opened: false,
        within: None,
        cols: columns(width),
        width,
        then: (!searching && !items.is_empty())
            .then(|| words::in_none_of_its_bookmarks_count(&items.len()).to_string()),
    };
    let body = list_body(
        state_entity,
        state,
        &items,
        &rows,
        p.lists.contains_key(&project),
        if all.is_empty() {
            words::NO_ITEMS_YET_COMMIT_A_PART.text()
        } else if searching {
            words::NOTHING_MATCHES.text()
        } else {
            words::EVERY_ITEM_HERE_IS_IN_A.text()
        },
    );
    list_frame(
        state_entity,
        state,
        crumbs(state, Vec::new(), state_entity),
        title_row(
            state_entity,
            state,
            None,
            &name,
            sub,
            edits.then(|| json!({ "project": project })),
        ),
        &words::search_name(&name).to_string(),
        body,
    )
}

/// A bookmark's page: the bookmarks in it, then the items it links, from
/// any project (each says where it is when one is from another). A search
/// looks in every bookmark inside it too.
pub(crate) fn bookmark_page(
    state_entity: &Entity<AppState>,
    state: &AppState,
    bookmark: BookmarkId,
    width: f32,
) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let bms = &p.browse.bookmarks;
    let Some(b) = bms.iter().find(|b| b.id == bookmark) else {
        return div().size_full().flex().flex_col().child(empty(
            t,
            if p.browse.loaded {
                words::THIS_BOOKMARK_IS_GONE.text()
            } else {
                words::LOADING.text()
            },
        ));
    };
    let searching = !p.view.text(browse::LIST_SEARCH).trim().is_empty();
    let kids: Vec<BookmarkId> = children(bms, b.project, Some(b.id))
        .iter()
        .map(|x| x.id)
        .collect();
    let ids: Vec<ItemId> = if searching {
        let mut seen = std::collections::HashSet::new();
        browse::subtree(bms, b.id)
            .into_iter()
            .filter_map(|x| bms.get(x))
            .flat_map(|x| x.items.iter().copied())
            .filter(|i| seen.insert(*i))
            .collect()
    } else {
        b.items.clone()
    };
    let known: Vec<&ItemSummary> = ids.iter().filter_map(|i| p.summary(*i)).collect();
    // read by id: loaded once each is, or the server would not give it
    let loaded = ids
        .iter()
        .all(|i| p.summary(*i).is_some() || p.unseen.contains(i));
    let elsewhere = known.iter().any(|s| s.project != b.project);
    let items = filtered(state, known);
    let sub = offline_or(
        state,
        if searching {
            words::n_items_found_here_and_inside(&items.len()).to_string()
        } else {
            bookmark_sub(state, b)
        },
    );
    // the organisation, its project, the bookmarks above it
    let mut places = vec![(
        p.project_name(b.project),
        "pdm.show",
        json!({ "project": b.project }),
    )];
    for a in browse::ancestors(bms, b) {
        places.push((a.name.clone(), "pdm.show", json!({ "bookmark": a.id })));
    }
    let edits = p.role(b.project) >= Some(pdm_protocol::Role::Editor);
    let rows = Rows {
        bookmarks: if searching { Vec::new() } else { kids },
        show_place: searching || elsewhere,
        opened: false,
        within: Some(b.id),
        cols: columns(width),
        width,
        then: None,
    };
    let body = list_body(
        state_entity,
        state,
        &items,
        &rows,
        loaded,
        if searching {
            words::NOTHING_MATCHES.text()
        } else {
            words::NOTHING_IN_IT_YET_DRAG_ITEMS.text()
        },
    );
    let title = title_row(
        state_entity,
        state,
        Some("bookmark"),
        &b.name,
        sub,
        edits.then(|| json!({ "parent": b.id })),
    );
    list_frame(
        state_entity,
        state,
        crumbs(state, places, state_entity),
        title,
        &words::search_name(&b.name).to_string(),
        body,
    )
}

// ------------------------------------------------------------ search

/// The Search page: one field across every project the user is in, a row of
/// filters each a menu of ticks with counts, the results as a list's rows
/// with where each is; Save as Smart Bookmark, or, a Smart Bookmark's
/// search open and changed, Save Changes.
pub(crate) fn search_page(state_entity: &Entity<AppState>, state: &AppState, width: f32) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let b = &p.browse;
    let smart = state.pdm_smart_open();
    let (icon, title, sub, sub_col) = match smart {
        Some((bm, changed)) => (
            Some("bookmark-search"),
            bm.name.clone(),
            words::smart_bookmark_in_project_else(
                &(if changed {
                    words::CHANGED_NOT_SAVED.text()
                } else {
                    ""
                }),
                &p.project_name(bm.project),
            )
            .to_string(),
            if changed {
                t.ui.warning
            } else {
                t.ui.text_muted
            },
        ),
        None => (
            None,
            words::SEARCH.text().to_owned(),
            words::every_project_you_are_in_pdm(&(p.org_name().unwrap_or(pdm!()))).to_string(),
            t.ui.text_muted,
        ),
    };
    let save = match smart {
        Some((_, true)) => Some((words::SAVE_CHANGES.text(), json!({ "update": true }))),
        Some((_, false)) => None,
        None => Some((words::SAVE_AS_SMART_BOOKMARK.text(), json!({}))),
    };
    let head = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .children(icon.map(|i| ic(i, 17., t.ui.text_muted)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(sub_col))
                        .truncate()
                        .child(sub),
                ),
        )
        .children(save.map(|(label, a)| {
            btn(
                state_entity,
                t,
                "pdm-search-save",
                label,
                Some("bookmark-plus"),
                Btn::Outline,
                "pdm.search_save",
                a,
            )
        }));
    // the filters, each its values' menu
    let mut chips = div().flex().flex_wrap().items_center().gap(px(6.));
    let mut any = false;
    for f in Facet::ALL {
        let values = facet_values(state, f);
        let active = values.iter().any(|v| v.on);
        any |= active;
        chips = chips.child(menu_button(
            state_entity,
            t,
            format!("pdm-facet-{}", f.key()),
            cad_words::app::label_value(&f.label(), &facet_summary(&values)).to_string(),
            active,
            json!({ "which": "facet", "facet": f.key() }),
        ));
    }
    let words = !p.view.text(FIND).trim().is_empty();
    if any || words {
        chips = chips.child(btn(
            state_entity,
            t,
            "pdm-search-clear",
            words::CLEAR.text(),
            None,
            Btn::Quiet,
            "pdm.search",
            json!({ "clear": true }),
        ));
    }
    let found = b.found.as_ref();
    let items: Vec<&ItemSummary> = found.map(|f| f.items.iter().collect()).unwrap_or_default();
    let projects: std::collections::BTreeSet<ProjectId> = items.iter().map(|s| s.project).collect();
    let said = match found {
        _ if b.searching && found.is_none() => words::SEARCHING.text().to_owned(),
        None => String::new(),
        Some(f) => {
            let mut s = words::n_items(&(f.total as usize)).to_string();
            if f.total > 0 {
                s.push_str(
                    &words::in_projects(&words::n_projects(&projects.len()).to_string())
                        .to_string(),
                );
            }
            if (f.total as usize) > f.items.len() {
                s.push_str(&words::the_best_count_shown(&f.items.len()).to_string());
            }
            s
        }
    };
    let results = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.))
        .text_color(c(t.ui.text_muted))
        .child(said)
        .when(b.searching && found.is_some(), |d| {
            d.child(ic("spinner", 12., t.ui.text_faint))
        })
        .child(div().flex_1())
        .child(words::BEST_MATCH_FIRST.text());
    let rows = Rows {
        bookmarks: Vec::new(),
        show_place: true,
        opened: false,
        within: None,
        cols: columns(width),
        width,
        then: None,
    };
    let body = list_body(
        state_entity,
        state,
        &items,
        &rows,
        found.is_some(),
        if any {
            words::NOTHING_MATCHES_TAKE_A_FILTER_OFF.text()
        } else {
            words::NOTHING_MATCHES.text()
        },
    );
    let mut page = div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(18.))
        .pt(px(14.))
        .pb(px(8.))
        .child(head)
        .child(input(
            state_entity,
            state,
            FIND,
            words::TITLE_PART_NUMBER_OR_PROPERTY_IN.text(),
            Some("search"),
            1,
        ));
    if let Some(bn) =
        offline_banner(state_entity, state).or_else(|| store_banner(state_entity, state))
    {
        page = page.child(bn);
    }
    page.child(chips)
        .child(results)
        .child(div().flex_1().min_h_0().flex().flex_col().child(body))
}

// ------------------------------------------------------------ the BOM

/// What the bill's Versions say, short.
fn versions_word(v: BomVersions, committed: &str, released: &str) -> String {
    match v {
        BomVersions::Opens => words::AS_IT_OPENS_NOW.text().into(),
        BomVersions::Committed => committed.to_owned(),
        BomVersions::Released => released.to_owned(),
    }
}

/// An assembly's bill of materials in the middle island: ‹ back to where it
/// was opened from, and the path to any step, always in view; Indented or
/// Flat; which version of each line; the lines, a click showing one's item on
/// the right; what it all adds up to.
pub(crate) fn bom_page(
    state_entity: &Entity<AppState>,
    state: &AppState,
    item: ItemId,
    version: VersionId,
    width: f32,
) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let b = &p.browse;
    let s = p.summary(item);
    let title = s
        .map(|s| s.title.clone())
        .unwrap_or_else(|| words::THE_ASSEMBLY.text().into());
    let number = p
        .details
        .get(&item)
        .and_then(|d| d.version(version))
        .map(|v| v.number);
    let released = p
        .details
        .get(&item)
        .and_then(|d| d.version(version))
        .and_then(|v| v.revisions.iter().max_by_key(|r| r.at))
        .map(|r| r.label.clone());
    let vname = number
        .map(|n| format!("v{n}"))
        .unwrap_or_else(|| words::THIS_VERSION.text().into());
    let committed_word = words::as_committed_in_vname(&vname).to_string();
    let released_word = match &released {
        Some(r) => words::as_released_at_r(&r).to_string(),
        None => words::AS_RELEASED_NOT_RELEASED.text().into(),
    };
    // the way back: ‹ the step before, then the path
    let open = b.bom.as_ref();
    let place = open
        .map(|o| page_name(state, &o.from))
        .unwrap_or_else(|| words::BACK.text().into());
    let trail: Vec<(ItemId, VersionId)> = open.map(|o| o.trail.clone()).unwrap_or_default();
    let back_to = if trail.len() > 1 {
        trail
            .get(trail.len() - 2)
            .and_then(|(i, _)| p.summary(*i))
            .map(|s| s.title.clone())
            .unwrap_or_else(|| words::BACK.text().into())
    } else {
        place.clone()
    };
    let mut way = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .child(btn(
            state_entity,
            t,
            "pdm-bom-back",
            back_to.clone(),
            Some("arrow-left"),
            Btn::Outline,
            "pdm.bom_back",
            json!({}),
        ))
        .child(div().w(px(1.)).h(px(16.)).mx(px(6.)).bg(c(t.ui.border)))
        .child(
            div()
                .id("pdm-bom-crumb-place")
                .px(px(4.))
                .cursor_pointer()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .hover(|x| x.text_color(c(t.ui.text)))
                .child(place)
                .on_click(command(state_entity, "pdm.bom_back", json!({ "to": -1 }))),
        );
    for (n, (i, _)) in trail.iter().enumerate() {
        let name = p.summary(*i).map(|s| s.title.clone()).unwrap_or_default();
        let last = n + 1 == trail.len();
        way = way.child(ic("chevron-right", 10., t.ui.text_faint)).child(
            div()
                .id(gpui::SharedString::from(format!("pdm-bom-crumb-{n}")))
                .px(px(4.))
                .text_size(px(11.5))
                .text_color(c(if last {
                    t.ui.text_strong
                } else {
                    t.ui.text_muted
                }))
                .when(!last, |d| {
                    d.cursor_pointer()
                        .hover(|x| x.text_color(c(t.ui.text)))
                        .on_click(command(state_entity, "pdm.bom_back", json!({ "to": n })))
                })
                .child(name),
        );
    }
    let st = state_entity.clone();
    let shape = crate::controls::segmented(
        "pdm-bom-shape",
        t,
        crate::controls::Tone::Subtle,
        vec![
            crate::controls::Segment::new(false, words::INDENTED.text()),
            crate::controls::Segment::new(true, words::FLAT.text()),
        ],
        Some(&b.bom_flat),
        move |flat, _, cx| {
            st.update(cx, |s, cx| {
                s.run("pdm.ui", json!({ "what": "bom_flat", "value": flat }));
                cx.notify();
            })
        },
    );
    let mode = b.bom_versions;
    let controls = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.))
        .child(shape)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(words::VERSIONS.text())
                .child(menu_button(
                    state_entity,
                    t,
                    "pdm-bom-versions",
                    versions_word(mode, &committed_word, &released_word),
                    false,
                    json!({ "which": "bom_versions" }),
                )),
        );
    let note = match mode {
        BomVersions::Opens => words::EACH_LINE_AS_THE_ASSEMBLY_WOULD.text().to_owned(),
        BomVersions::Committed => words::each_line_at_the_version_vname(&vname).to_string(),
        BomVersions::Released => words::WHAT_THE_RELEASE_FROZE_EXACT_VERSIONS
            .text()
            .to_owned(),
    };
    let head = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(way)
        .child(header(
            t,
            words::BILL_OF_MATERIALS.text(),
            format!(
                "{title}{} · {vname}",
                s.and_then(|s| s.number_shown())
                    .map(|pn| format!(" · {pn}"))
                    .unwrap_or_default()
            ),
        ))
        .child(controls)
        .child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(note),
        );
    let body: AnyElement = match b.boms.get(&(version, mode)) {
        None => empty(
            t,
            if p.online() {
                words::LOADING.text()
            } else {
                p.not_loaded().text()
            },
        ),
        Some(Err(why)) => empty(t, &why.render()),
        Some(Ok(bom)) if bom.lines.is_empty() => {
            empty(t, words::IT_HOLDS_NO_IMBREX_ITEMS_YET.text())
        }
        Some(Ok(bom)) => {
            bom_table(state_entity, state, (version, mode), bom, width).into_any_element()
        }
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(18.))
        .pt(px(12.))
        .pb(px(8.))
        .child(head)
        .child(div().flex_1().min_h_0().flex().flex_col().child(body))
}

/// The name a page goes by in the way back: a project's, a bookmark's,
/// Search, Recent.
fn page_name(state: &AppState, page: &Page) -> String {
    let p = &state.pdm;
    match page {
        Page::Project { project } => p.project_name(*project),
        Page::Bookmark { bookmark } => p
            .browse
            .bookmarks
            .iter()
            .find(|b| b.id == *bookmark)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| words::BOOKMARK.text().into()),
        Page::Search => match state.pdm_smart_open() {
            Some((b, _)) => b.name.clone(),
            None => words::SEARCH.text().into(),
        },
        Page::Recent => words::RECENT.text().into(),
        Page::LockedByMe => words::LOCKED_BY_ME.text().into(),
        Page::Item { item } => p
            .summary(*item)
            .map(|s| s.title.clone())
            .unwrap_or_else(|| words::ITEM.text().into()),
        _ => words::BACK.text().into(),
    }
}

/// The bill's column heads and each line: fixed, so only those in view
/// are built.
const BOM_HEAD_H: f32 = 28.;
const BOM_LINE_H: f32 = 44.;

/// The bill's lines: number, title and part number, revision, state,
/// quantity, material, mass each; a sub-assembly folds by its chevron.
fn bom_table(
    state_entity: &Entity<AppState>,
    state: &AppState,
    key: (pdm_protocol::VersionId, pdm_protocol::BomVersions),
    bom: &pdm_protocol::Bom,
    width: f32,
) -> impl IntoElement {
    let t = &state.theme;
    let b = &state.pdm.browse;
    // worked out once while the bill and its folds stay; only the lines in
    // view built (a bill may explode to thousands)
    let shown = browse::bom_shown(b, key, bom, state.default_units());
    let (pane, scroll) = crate::controls::scroll_y("pdm-bom");
    let tops = crate::controls::tops_of(
        std::iter::once(BOM_HEAD_H).chain(std::iter::repeat_n(BOM_LINE_H, shown.rows.len())),
    );
    let (range, above, below) = crate::controls::rows_in_view(&scroll, &tops);
    let wide = width >= 760.;
    let cols = |no: AnyElement,
                title: AnyElement,
                rev: AnyElement,
                st: AnyElement,
                qty: AnyElement,
                mat: AnyElement,
                kg: AnyElement| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(div().w(px(44.)).flex_none().child(no))
            .child(div().flex_1().min_w_0().child(title))
            .child(div().w(px(70.)).flex_none().child(rev))
            .when(wide, |x| x.child(div().w(px(100.)).flex_none().child(st)))
            .child(div().w(px(40.)).flex_none().flex().justify_end().child(qty))
            .when(wide, |x| {
                x.child(div().w(px(120.)).flex_none().overflow_hidden().child(mat))
                    .child(div().w(px(64.)).flex_none().flex().justify_end().child(kg))
            })
    };
    let head = |s: &str| heading(t, s).into_any_element();
    let mut list = div()
        .flex()
        .flex_col()
        .child(div().h(px(above)).flex_none());
    if range.contains(&0) {
        list = list.child(
            div()
                .h(px(BOM_HEAD_H))
                .flex_none()
                .pl(px(26.))
                .pr(px(8.))
                .flex()
                .items_center()
                .border_b_1()
                .border_color(c(t.ui.border))
                .child(cols(
                    head(words::NO_COLUMN.text()),
                    head(words::TITLE.text()),
                    head(words::REV.text()),
                    head(words::STATE.text()),
                    head(words::QTY.text()),
                    head(words::MATERIAL.text()),
                    head(words::MASS.text()),
                )),
        );
    }
    let lines = range.start.max(1) - 1..range.end.max(1) - 1;
    for n in lines {
        let r = &shown.rows[n];
        let l = &bom.lines[r.at];
        // a virtual part's line is no item: its assembly's, which it opens
        let kept = l.virtual_part.is_some();
        let on = !kept && state.pdm.view.selected == Some(l.item);
        let st = match &l.revision {
            Some(rv) => crate::pdm_view::level_state(rv),
            None => crate::pdm_view::ItemState::Draft,
        };
        let rev = div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .when(kept, |x| x.invisible())
                    .children(l.revision.as_ref().map(|rv| revision(t, rv, 12., false)))
                    .child(mono(t, format!("v{}", l.number), 11., t.ui.text_faint)),
            )
            .children(l.newer.as_ref().map(|nw| {
                div()
                    .text_size(px(10.5))
                    .text_color(c(t.pdm.newer))
                    .child(format!("↑ {}", nw.label))
            }));
        let title = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().w(px(r.depth as f32 * 16.)).flex_none())
            .child(ic(kind_icon(l.kind), 13., t.ui.text_muted))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(c(t.ui.text_strong))
                            .truncate()
                            .child(l.title.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(mono(
                                t,
                                l.part_number.clone().unwrap_or_default(),
                                11.,
                                t.ui.text_faint,
                            ))
                            // a set of an algorithmic part's arguments: the
                            // values not their defaults
                            .children(l.set.as_ref().filter(|s| !s.label.is_empty()).map(|s| {
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(c(t.ui.text_faint))
                                    .child(s.label.clone())
                            }))
                            // which of its configurations
                            .children(l.configuration.as_ref().map(|x| {
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(c(t.ui.text_faint))
                                    .child(x.name.clone())
                            }))
                            // in its assembly's own file
                            .children(kept.then(|| {
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(c(t.ui.text_faint))
                                    .child(cad_words::ui::virtual_docs::VIRTUAL.text())
                            })),
                    ),
            );
        let chevron = div()
            .id(gpui::SharedString::from(format!("pdm-bom-fold-{n}")))
            .w(px(18.))
            .flex_none()
            .flex()
            .justify_center()
            .when(r.parent, |d| {
                d.cursor_pointer()
                    .child(ic(
                        if r.folded {
                            "chevron-right"
                        } else {
                            "chevron-down"
                        },
                        11.,
                        t.ui.text_faint,
                    ))
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(command(
                        state_entity,
                        "pdm.ui",
                        json!({ "what": "bom_fold", "line": r.no }),
                    ))
            });
        let (item, version) = (l.item, l.version);
        let st2 = state_entity.clone();
        let row = div()
            .id(gpui::SharedString::from(format!("pdm-bom-line-{n}")))
            .h(px(BOM_LINE_H))
            .flex_none()
            .pl(px(8.))
            .pr(px(8.))
            .flex()
            .items_center()
            .rounded(crate::kit::radius(6.))
            .cursor_pointer()
            .child(chevron)
            .child(cols(
                mono(t, r.no.clone(), 11.5, t.ui.text_muted).into_any_element(),
                title.into_any_element(),
                rev.into_any_element(),
                match kept {
                    true => div().into_any_element(),
                    false => state_mark(t, st, 11.5).into_any_element(),
                },
                mono(t, r.qty.to_string(), 12.5, t.ui.text_strong).into_any_element(),
                div()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .truncate()
                    .child(material(l).unwrap_or("—").to_owned())
                    .into_any_element(),
                div()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .child(
                        l.mass_kg
                            .map(|kg| mass_text(kg, state.default_units()))
                            .unwrap_or_else(|| "—".into()),
                    )
                    .into_any_element(),
            ));
        let row = if on {
            row.bg(c(t.ui.bg_selected))
        } else {
            row.hover(|x| x.bg(c(t.ui.bg_hover)))
        };
        // a line picked shows its item, at the line's version, on the right
        list = list.child(row.on_click(move |ev, _, cx| {
            st2.update(cx, |s, cx| {
                if ev.click_count() >= 2 {
                    s.run(
                        "pdm.open_version",
                        json!({ "item": item, "version": version }),
                    );
                } else {
                    s.run("pdm.ui", json!({ "what": "select", "item": item }));
                    s.run("pdm.ui", json!({ "what": "version", "version": version }));
                }
                cx.notify();
            })
        }));
    }
    let pane = pane
        .size_full()
        .child(list.child(div().h(px(below)).flex_none()));
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_1()
                .min_h_0()
                .child(crate::controls::with_thumb(pane, scroll, true, t)),
        )
        .child(
            div()
                .flex_none()
                .pt(px(8.))
                .border_t_1()
                .border_color(c(t.ui.border))
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(shown.totals.clone()),
        )
}

// ------------------------------------------------------------ the item

/// The bookmark button by an item's name, in place of the star: filled
/// with how many bookmarks hold it; a click opens Bookmark….
pub(crate) fn mark_button(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
) -> gpui::Stateful<Div> {
    let t = &state.theme;
    let marks = browse::marks_of(&state.pdm.browse.bookmarks, s.id);
    let n = marks.len();
    let tip = if n == 0 {
        words::bookmark_title(&s.title).to_string()
    } else {
        words::in_join_bookmark(
            &(marks
                .iter()
                .map(|b| b.name.as_str())
                .collect::<Vec<_>>()
                .join(cad_words::app::LIST_SEPARATOR.text())),
        )
        .to_string()
    };
    let theme = t.clone();
    let col = if n > 0 {
        t.pdm.bookmark
    } else {
        t.ui.text_muted
    };
    let st = state_entity.clone();
    let item = s.id;
    div()
        .id("pdm-mark-item")
        .h(px(28.))
        .px(px(6.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(crate::kit::radius(6.))
        .cursor_pointer()
        .hover(|x| x.bg(c(t.ui.bg_hover)))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(col))
        .child(ic(
            if n > 0 { "bookmark-fill" } else { "bookmark" },
            15.,
            col,
        ))
        .when(n > 0, |d| d.child(n.to_string()))
        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            let at = [f32::from(ev.position.x), f32::from(ev.position.y)];
            st.update(cx, |s, cx| {
                s.run("pdm.bookmark", json!({ "item": item, "at": at }));
                cx.notify();
            })
        })
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx))
}

/// The item's bookmarks as chips, a click going to one, and Bookmark… to
/// tick more.
pub(crate) fn marks_section(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let bms = &p.browse.bookmarks;
    let marks = browse::marks_of(bms, s.id);
    let mut chips = div().flex().flex_wrap().items_center().gap(px(6.));
    for (n, b) in marks.iter().enumerate() {
        // another project's bookmark says whose; nested ones what holds them
        let mut pre: Vec<String> = Vec::new();
        if b.project != s.project {
            pre.push(p.project_name(b.project));
        }
        pre.extend(browse::ancestors(bms, b).iter().map(|a| a.name.clone()));
        let pre = if pre.is_empty() {
            String::new()
        } else {
            format!("{} / ", pre.join(" / "))
        };
        chips = chips.child(
            div()
                .id(gpui::SharedString::from(format!("pdm-mark-chip-{n}")))
                .h(px(24.))
                // no wider than the row: a long name ends in …
                .max_w_full()
                .pl(px(8.))
                .pr(px(10.))
                .flex()
                .items_center()
                .gap(px(5.))
                .rounded_full()
                .border_1()
                .border_color(c(t.ui.border))
                .bg(c(t.ui.bg_base))
                .text_size(px(12.))
                .text_color(c(t.ui.text_strong))
                .cursor_pointer()
                .hover(|x| x.bg(c(t.ui.bg_hover)))
                .child(ic("bookmark", 12., t.pdm.bookmark))
                .when(!pre.is_empty(), |d| {
                    d.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(c(t.ui.text_faint))
                            .child(pre.trim_end().to_owned()),
                    )
                })
                .child(div().min_w_0().truncate().child(b.name.clone()))
                .on_click(command(
                    state_entity,
                    "pdm.show",
                    json!({ "bookmark": b.id }),
                )),
        );
    }
    let st = state_entity.clone();
    let item = s.id;
    chips = chips.child(
        div()
            .id("pdm-mark-add")
            .h(px(24.))
            .pl(px(8.))
            .pr(px(10.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded_full()
            .border_1()
            .border_dashed()
            .border_color(c(t.ui.border_strong))
            .text_size(px(12.))
            .text_color(c(t.ui.text))
            .cursor_pointer()
            .hover(|x| x.bg(c(t.ui.bg_hover)))
            .child(ic("plus", 11., t.ui.text_muted))
            .child(words::BOOKMARK_2.text())
            .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
                cx.stop_propagation();
                let at = [f32::from(ev.position.x), f32::from(ev.position.y)];
                st.update(cx, |s, cx| {
                    s.run("pdm.bookmark", json!({ "item": item, "at": at }));
                    cx.notify();
                })
            }),
    );
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(heading(
            t,
            &words::bookmarks_count(&marks.len()).to_string(),
        ))
        .child(chips)
        .when(marks.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_faint))
                    .child(
                        words::in_no_bookmark_it_shows_at(&p.project_name(s.project)).to_string(),
                    ),
            )
        })
}

// ------------------------------------------------------------ overlays

/// The Bookmark… popover: the bookmarks of the projects the user edits,
/// each ticked where the item is linked (a click links or takes it out),
/// narrowed by what is typed; New Bookmark… makes one with the item in
/// it.
pub(crate) fn bookmarks_popover(
    state_entity: &Entity<AppState>,
    state: &AppState,
    item: ItemId,
    at: (f32, f32),
) -> Option<AnyElement> {
    let t = &state.theme;
    let p = &state.pdm;
    let bms = &p.browse.bookmarks;
    let s = p.summary(item)?;
    let q = p.view.text(POP_FIND).trim().to_lowercase();
    let mut list = div().flex().flex_col().gap(px(1.));
    let mut shown_any = false;
    let mut editable: Vec<&pdm_protocol::Project> = p
        .projects
        .iter()
        .filter(|x| x.role >= pdm_protocol::Role::Editor)
        .collect();
    // its own project first
    editable.sort_by_key(|x| x.id != s.project);
    for proj in editable {
        let mut rows: Vec<(&pdm_protocol::Bookmark, usize)> = Vec::new();
        let mut stack: Vec<(&pdm_protocol::Bookmark, usize)> = children(bms, proj.id, None)
            .into_iter()
            .filter(|b| b.search.is_none())
            .rev()
            .map(|b| (b, 0))
            .collect();
        while let Some((b, d)) = stack.pop() {
            if q.is_empty() || b.name.to_lowercase().contains(&q) {
                rows.push((b, if q.is_empty() { d } else { 0 }));
            }
            for k in children(bms, proj.id, Some(b.id)).into_iter().rev() {
                stack.push((k, d + 1));
            }
        }
        if rows.is_empty() {
            continue;
        }
        shown_any = true;
        list = list.child(div().pt(px(8.)).pb(px(3.)).px(px(6.)).child(heading(
            t,
            &if proj.id == s.project {
                words::name_its_project(&proj.name).to_string()
            } else {
                proj.name.clone()
            },
        )));
        for (b, d) in rows {
            let on = b.items.contains(&item);
            let label = if q.is_empty() {
                b.name.clone()
            } else {
                browse::bookmark_label(bms, b, "")
            };
            list = list.child(
                div()
                    .id(gpui::SharedString::from(format!("pdm-pop-bm-{}", b.id.0)))
                    .h(px(28.))
                    .pl(px(6. + d as f32 * 14.))
                    .pr(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(crate::kit::radius(5.))
                    .cursor_pointer()
                    .hover(|x| x.bg(c(t.ui.bg_hover)))
                    .child(
                        div()
                            .size(px(14.))
                            .flex_none()
                            .rounded(crate::kit::radius(3.))
                            .border_1()
                            .border_color(c(if on { t.ui.accent } else { t.ui.border_strong }))
                            .bg(c(if on { t.ui.accent } else { t.ui.bg_base }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(on, |x| x.child(ic("check", 10., t.ui.accent_fg))),
                    )
                    .child(ic("bookmark", 13., t.ui.text_muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(c(t.ui.text))
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_faint))
                            .child(b.items.len().to_string()),
                    )
                    .on_click(command(
                        state_entity,
                        "pdm.bookmark",
                        json!({ "bookmark": b.id, "item": item, "on": !on }),
                    )),
            );
        }
    }
    if !shown_any {
        list = list.child(
            div()
                .p(px(8.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(if q.is_empty() {
                    words::NO_BOOKMARKS_YET.text()
                } else {
                    words::NO_BOOKMARK_IS_CALLED_THAT.text()
                }),
        );
    }
    let (pane, scroll) = crate::controls::scroll_y("pdm-pop-bookmarks");
    let pane = pane.max_h(px(320.)).child(list);
    let w = 340.;
    let left = (at.0 - w + 40.).max(8.);
    let top = at.1 + 14.;
    Some(
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(w))
            .flex()
            .flex_col()
            .rounded(crate::kit::radius(10.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.border))
            .shadow(crate::kit::float_shadow(t, 8., 24.))
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px(px(14.))
                    .pt(px(12.))
                    .pb(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(words::bookmark_title_in(&s.title).to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(c(t.ui.text_muted))
                            .child(
                                words::the_item_stays_in_project(&p.project_name(s.project))
                                    .to_string(),
                            ),
                    ),
            )
            .child(div().px(px(10.)).pb(px(4.)).child(input(
                state_entity,
                state,
                POP_FIND,
                words::FIND_A_BOOKMARK.text(),
                Some("search"),
                1,
            )))
            .child(
                div()
                    .px(px(6.))
                    .pb(px(6.))
                    .child(crate::controls::with_thumb(pane, scroll, true, t)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(c(t.ui.border))
                    .child(btn(
                        state_entity,
                        t,
                        "pdm-pop-new-bookmark",
                        words::NEW_BOOKMARK.text(),
                        Some("bookmark-plus"),
                        Btn::Outline,
                        "pdm.bookmark_new",
                        json!({ "item": item, "project": s.project }),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_faint))
                            .child(words::THE_PROJECTS_YOU_EDIT.text()),
                    )
                    .child(btn(
                        state_entity,
                        t,
                        "pdm-pop-done",
                        words::DONE.text(),
                        None,
                        Btn::Primary,
                        "pdm.dismiss",
                        json!({}),
                    )),
            )
            .into_any_element(),
    )
}

/// New Bookmark, Rename, Delete Bookmark and Save as Smart Bookmark.
pub fn bookmark_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let Some(Dialog::Bookmark(d)) = state.pdm.view.dialog.clone() else {
        return None;
    };
    let t = &state.theme;
    let p = &state.pdm;
    let bms = &p.browse.bookmarks;
    let name_of = |id: BookmarkId| {
        bms.iter()
            .find(|b| b.id == id)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| words::THE_BOOKMARK.text().into())
    };
    let (icon, title, words, go, danger, field) = match &d {
        BookmarkDialog::New {
            project, parent, ..
        } => (
            "bookmark-plus",
            words::NEW_BOOKMARK_2.text().to_owned(),
            words::in_project_items_in_it_stay(
                &(match parent {
                    Some(b) => format!("{} / {}", p.project_name(*project), name_of(*b)),
                    None => words::project_s_top(&p.project_name(*project)).to_string(),
                }),
            )
            .to_string(),
            words::MAKE.text(),
            false,
            true,
        ),
        BookmarkDialog::Rename { bookmark } => (
            "pencil",
            words::rename_bookmark(&name_of(*bookmark)).to_string(),
            String::new(),
            words::RENAME.text(),
            false,
            true,
        ),
        BookmarkDialog::Delete { bookmark } => {
            let under = browse::subtree(bms, *bookmark).len() - 1;
            (
                "trash",
                words::delete_bookmark(&name_of(*bookmark)).to_string(),
                words::too_the_items_in_it_are(
                    &(match under {
                        0 => String::new(),
                        n => words::the_n_bookmarks_inside_it_go(&n).to_string(),
                    }),
                )
                .to_string(),
                words::DELETE.text(),
                true,
                false,
            )
        }
        BookmarkDialog::SaveSearch { .. } => (
            "bookmark-search",
            words::SAVE_AS_SMART_BOOKMARK_2.text().to_owned(),
            words::IT_RUNS_THE_SEARCH_AGAIN_EACH.text().to_owned(),
            words::SAVE.text(),
            false,
            true,
        ),
    };
    let project_pick = match &d {
        BookmarkDialog::SaveSearch { project } => Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(words::IN_PROJECT.text())
                        .child(menu_button(
                            state_entity,
                            t,
                            "pdm-save-project",
                            p.project_name(*project),
                            false,
                            json!({ "which": "save_project" }),
                        )),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_faint))
                        .child(words::EVERYONE_IN_THE_PROJECT_SEES_IT.text()),
                ),
        ),
        _ => None,
    };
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
            .child(
                div()
                    .w(px(420.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(18.))
                    .rounded(crate::kit::radius(12.))
                    .bg(c(t.ui.bg_surface))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(crate::kit::float_shadow(t, 12., 36.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(ic(icon, 15., t.ui.text_muted))
                            .child(title),
                    )
                    .when(!words.is_empty(), |x| {
                        x.child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .text_color(c(t.ui.text_muted))
                                .child(words),
                        )
                    })
                    .when(field, |x| {
                        x.child(input(
                            state_entity,
                            state,
                            NAME,
                            words::ITS_NAME.text(),
                            None,
                            1,
                        ))
                    })
                    .children(project_pick)
                    .children(crate::pdm_doc_views::dialog_error(state))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(btn(
                                state_entity,
                                t,
                                "pdm-bookmark-cancel",
                                cad_words::app::CANCEL.text(),
                                None,
                                Btn::Outline,
                                "pdm.dismiss",
                                json!({}),
                            ))
                            .child(btn(
                                state_entity,
                                t,
                                "pdm-bookmark-go",
                                go,
                                None,
                                if danger { Btn::Danger } else { Btn::Primary },
                                "pdm.dialog",
                                json!({ "what": "go" }),
                            )),
                    ),
            )
            .into_any_element(),
    )
}
