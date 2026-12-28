//! The PDM tab: a sidebar (Search, Recent, Locked by me, Waiting for
//! my review, the release queue, the projects and their bookmarks)
//! beside a page: a project's top or a bookmark as a list or a grid
//! with their filters and search (`pdm_browse_views`), an item's page
//! (its versions as a graph and the version selected), the reviews
//! waiting. Also the PDM's marks in the status bar. Views only:
//! everything runs a command.

use crate::app_state::AppState;
use crate::kit::{TextFit as _, c, command, ic};
use crate::pdm_graph::{self, Edge, RowKind};
use crate::pdm_marks::{
    Btn, avatar, btn, btn_opens, dropdown, heading, kind_icon, lock_mark, mono, revision,
    revision_pill, sep, state_mark, thumb,
};
use crate::pdm_state::{Check, Link, StoreState};
use crate::pdm_view::{ItemState, Layout, Others, Page, Pick, ReviewTab, Versions, item_state};
use crate::targets::Named as _;
use cad_brand::pdm;
use cad_theme::Theme;
use cad_words::ui::pdm_tab as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    PathBuilder, StatefulInteractiveElement, Styled, canvas, div, point, px,
};
use pdm_protocol::{BookmarkId, ItemId, ItemSummary, Level, Release, ReleaseState, Version};
use serde_json::json;
use std::collections::BTreeSet;

/// The rows of a version list: their height, and each lane's width.
pub const ROW_H: f32 = 28.0;
/// A row of the Releases view: two lines.
const RELEASE_H: f32 = 42.0;
const LANE_W: f32 = 10.5;

// ------------------------------------------------------------ status bar

/// The PDM in the status bar: the organisation's name, or offline, or the
/// store away; a click opens Settings › the PDM.
pub fn status(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let p = &state.pdm;
    let t = &state.theme;
    // not connected: said, and a click shows the three ways in; the outputs helper shows no status bar
    if state.pdm_not_connected() {
        if p.helper {
            return None;
        }
        return Some(
            div()
                .id("pdm-status")
                .h(px(20.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(crate::kit::radius(5.))
                .border_1()
                .border_color(c(t.ui.border))
                .text_color(c(t.ui.text_muted))
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(div().size(px(6.)).rounded_full().bg(c(t.ui.text_faint)))
                .child(words::IMBREX_NOT_CONNECTED.text())
                .on_click(command(state_entity, "pdm.connect", json!({})))
                .into_any_element(),
        );
    }
    let pill = |id: &'static str,
                icon: &'static str,
                text: String,
                col: cad_theme::Rgba,
                bg: cad_theme::Rgba| {
        div()
            .id(id)
            .h(px(20.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded(crate::kit::radius(5.))
            .border_1()
            .border_color(c(col))
            .bg(c(bg))
            .text_color(c(col))
            .cursor_pointer()
            .child(ic(icon, 12., col))
            .child(text)
            .on_click(command(
                state_entity,
                "window.settings",
                json!({ "page": crate::settings::Page::Pdm.name() }),
            ))
            .into_any_element()
    };
    Some(match &p.link {
        Link::Mismatch { .. } => pill(
            "pdm-status",
            "warn",
            words::IMBREX_ANOTHER_VERSION.text().into(),
            t.ui.error,
            t.ui.error_bg,
        ),
        Link::Offline { .. } | Link::Busy { .. } | Link::Elsewhere { .. } => pill(
            "pdm-status",
            "cloud-off",
            p.trouble(&state.settings.pdm.server)
                .map_or(words::IMBREX_OFFLINE.text(), |tr| tr.short.text())
                .into(),
            t.ui.error,
            t.ui.error_bg,
        ),
        // more than one server staying up here (`pdm_servers`)
        _ if p.servers.too_many() => pill(
            "pdm-status",
            "warn",
            words::count_imbrex_servers(&p.servers.lasting().count()).to_string(),
            t.ui.warning,
            t.ui.warning_bg,
        ),
        _ if matches!(p.store, StoreState::Away(_)) => pill(
            "pdm-status",
            "warn",
            words::STORE_UNREACHABLE.text().into(),
            t.ui.warning,
            t.ui.warning_bg,
        ),
        Link::SignedOut => pill(
            "pdm-status",
            "cloud",
            words::IMBREX_SIGNED_OUT.text().into(),
            t.ui.warning,
            t.ui.warning_bg,
        ),
        // anything moving: Imbrex's mark for it, in the organisation's place
        _ if let Some(el) = crate::pdm_transfer_views::status_item(state_entity, state) => el,
        _ => div()
            .id("pdm-status")
            .flex()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .child(ic("cloud", 13., t.ui.text_muted))
            .child(
                p.org_name()
                    .map(str::to_owned)
                    .unwrap_or_else(|| pdm!().into()),
            )
            .on_click(command(
                state_entity,
                "window.settings",
                json!({ "page": crate::settings::Page::Pdm.name() }),
            ))
            .into_any_element(),
    })
}

// ------------------------------------------------------------ the tab

/// The PDM tab's page: its sidebar beside what it shows. A bookmark's
/// items, Recent and Locked by me take three islands: where, what is there, and the item picked, as its page would
/// show it. `width` is the window's.
pub fn render(state_entity: &Entity<AppState>, state: &AppState, width: f32) -> AnyElement {
    let t = &state.theme;
    // not connected: the three ways in
    if state.pdm_not_connected() {
        return crate::pdm_ways_views::front_door(state_entity, state);
    }
    // a server of another version: the whole tab says so, nothing behind
    if let Some(m) = state.pdm_mismatch_words() {
        return mismatch_page(state_entity, state, &m);
    }
    // signed out: nothing to list, and the way in
    if matches!(state.pdm.link, Link::SignedOut) {
        return signed_out_page(state_entity, state);
    }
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
    let sidebar = div()
        .relative()
        .flex_none()
        .flex()
        .child(sidebar(state_entity, state))
        .child(crate::shell::pane_edge(state_entity, state));
    let content = match state.pdm.view.page.clone() {
        Page::Item { item } => return item_page(state_entity, state, item),
        Page::Reviews => reviews_page(state_entity, state),
        Page::Queue => crate::pdm_queue_views::page(state_entity, state),
        page @ (Page::Project { .. }
        | Page::Bookmark { .. }
        | Page::Search
        | Page::Bom { .. }
        | Page::Recent
        | Page::LockedByMe
        | Page::Library { .. }) => {
            // beside the sidebar: the list as wide as dragged, the item in
            // what is left, never narrower than it can show
            let rest = width - 2. * gap - state.settings.left_pane - gap;
            let room = rest - gap - crate::pdm_view::INSPECTOR_MIN;
            state.pdm.view.list_room.set(room);
            let mut list_w = state
                .settings
                .pdm_list
                .min(room)
                .max(crate::settings::PDM_LIST.0.min(rest / 2.));
            // a bill of materials' columns want more of the room
            if matches!(page, Page::Bom { .. }) {
                list_w = list_w.max(crate::pdm_browse_views::BOM_W.min(room));
            }
            let inspector_w = rest - gap - list_w;
            let list = match page {
                Page::Project { project } => {
                    crate::pdm_browse_views::project_page(state_entity, state, project, list_w)
                }
                Page::Bookmark { bookmark } => {
                    crate::pdm_browse_views::bookmark_page(state_entity, state, bookmark, list_w)
                }
                Page::Search => crate::pdm_browse_views::search_page(state_entity, state, list_w),
                Page::Bom { item, version } => {
                    crate::pdm_browse_views::bom_page(state_entity, state, item, version, list_w)
                }
                Page::Recent => recent_page(state_entity, state, list_w),
                Page::Library { kind } => {
                    crate::library_views::list(state_entity, state, kind, list_w)
                }
                _ => locked_page(state_entity, state, list_w),
            };
            // the Library's row picked, else the item's
            let right = match page {
                Page::Library { kind } => crate::library_views::detail(state_entity, state, kind),
                _ => crate::pdm_inspector::render(state_entity, state, inspector_w),
            };
            return div()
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
                        .child(island().flex_1().child(list))
                        .child(list_edge(state_entity, state, list_w)),
                )
                .child(island().flex_1().child(right))
                .into_any_element();
        }
    };
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .gap(px(gap))
        .child(sidebar)
        .child(island().flex_1().child(content))
        .into_any_element()
}

/// The middle island's right edge: drag to resize it (the item beside takes
/// what is left), double-click for the default. It straddles the gap, as
/// the left pane's does.
pub(crate) fn list_edge(
    state_entity: &Entity<AppState>,
    state: &AppState,
    width: f32,
) -> impl IntoElement {
    let t = &state.theme;
    let on = state.list_drag.is_some();
    let down = state_entity.clone();
    div()
        .id("pdm-list-edge")
        .absolute()
        .top_0()
        .bottom_0()
        .right(px(-6.))
        .w(crate::kit::dense(6.))
        .flex()
        .justify_center()
        .cursor(gpui::CursorStyle::ResizeLeftRight)
        .group("pdm-list-edge")
        .child(
            div()
                .w(crate::kit::dense(2.))
                .h_full()
                .rounded_full()
                .bg(c(if on {
                    t.ui.accent
                } else {
                    cad_theme::Rgba::default()
                }))
                .group_hover("pdm-list-edge", |s| s.bg(c(t.ui.border_strong))),
        )
        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            down.update(cx, |s, cx| {
                if ev.click_count >= 2 {
                    s.run(
                        "window.pdm_list_width",
                        json!({ "width": crate::settings::PDM_LIST.1, "done": true }),
                    );
                } else {
                    // from the width drawn: the setting may be wider than
                    // this window leaves it
                    s.list_drag = Some((f32::from(ev.position.x), width));
                }
                cx.notify();
            })
        })
}

/// Items opened lately.
fn recent_page(state_entity: &Entity<AppState>, state: &AppState, width: f32) -> Div {
    let items: Vec<&ItemSummary> = state
        .settings
        .pdm
        .recent
        .iter()
        .filter_map(|i| state.pdm.summary(*i))
        .collect();
    list_page(
        state_entity,
        state,
        words::RECENT.text(),
        String::new(),
        items,
        true,
        // with no project yet, where a first one comes from: the button
        // itself, never a sentence naming it
        match (
            state.pdm.projects_loaded && state.pdm.projects.is_empty(),
            state.pdm.org_admin(),
        ) {
            (true, true) => words::NO_PROJECTS_YET.text(),
            (true, false) => words::YOU_ARE_IN_NO_PROJECT_YET.text(),
            _ => words::NOTHING_OPENED_YET.text(),
        },
        (state.pdm.projects_loaded
            && state.pdm.projects.is_empty()
            && state.pdm.org_admin()
            && state.pdm.online())
        .then(|| {
            btn(
                state_entity,
                &state.theme,
                "pdm-recent-new-project",
                words::NEW_PROJECT.text(),
                Some("plus"),
                Btn::Outline,
                "pdm.new_project",
                json!({ "then": "show" }),
            )
            .into_any_element()
        }),
        width,
    )
}

/// Items whose branches the user holds.
fn locked_page(state_entity: &Entity<AppState>, state: &AppState, width: f32) -> Div {
    // what the server found locked by the user, by title
    let found = state.pdm.browse.mine.as_ref();
    let items: Vec<&ItemSummary> = found.map(|f| f.items.iter().collect()).unwrap_or_default();
    let mut sub = String::new();
    if let Some(f) = found
        && f.total as usize > f.items.len()
    {
        sub = words::the_first_count_of_total(&f.items.len(), &f.total).to_string();
    }
    list_page(
        state_entity,
        state,
        words::LOCKED_BY_ME.text(),
        sub,
        items,
        false,
        words::NOTHING_LOCKED.text(),
        None,
        width,
    )
}

/// The sidebar: Search and the user's lists, then the projects and their
/// bookmarks.
fn sidebar(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    // a bill of materials lights the place it was opened from
    let page = match (&p.view.page, &p.browse.bom) {
        (Page::Bom { .. }, Some(o)) => &o.from,
        (page, _) => page,
    };
    let locked = p.browse.mine.as_ref().map_or(0, |f| f.total as usize);
    let waiting = p.reviews.waiting.len();
    let row = |id: String,
               icon: &'static str,
               label: String,
               count: Option<usize>,
               on: bool,
               depth: usize,
               args: serde_json::Value| {
        let mut r = div()
            .id(gpui::SharedString::from(id))
            .h(crate::kit::dense(28.))
            .pl(crate::kit::dense(10. + depth as f32 * 16.))
            .pr(crate::kit::dense(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(crate::kit::radius(6.))
            .text_size(px(13.))
            .text_color(c(if on { t.ui.text_strong } else { t.ui.text }))
            .cursor_pointer()
            .child(ic(icon, 14., if on { t.ui.text } else { t.ui.text_muted }))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .children(count.filter(|n| *n > 0).map(|n| {
                div()
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_faint))
                    .child(n.to_string())
            }))
            .on_click(command(state_entity, "pdm.show", args));
        r = if on {
            r.bg(c(t.ui.bg_selected)).font_weight(FontWeight::SEMIBOLD)
        } else {
            r.hover(|s| s.bg(c(t.ui.bg_hover)))
        };
        r
    };
    let mut col = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(1.))
        .p(crate::kit::dense(6.))
        .child(
            row(
                "pdm-search".into(),
                "search",
                words::SEARCH.text().into(),
                None,
                *page == Page::Search && p.browse.smart.is_none(),
                0,
                json!({ "page": "search" }),
            )
            // the keymap's key: a remapped one shows
            .children(state.key_label("pdm.find").map(|k| {
                div()
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_faint))
                    .child(k)
            })),
        )
        .child(row(
            "pdm-recent".into(),
            "clock",
            words::RECENT.text().into(),
            None,
            *page == Page::Recent,
            0,
            json!({ "page": "recent" }),
        ))
        .child(row(
            "pdm-locked".into(),
            "lock",
            words::LOCKED_BY_ME.text().into(),
            Some(locked),
            *page == Page::LockedByMe,
            0,
            json!({ "page": "locked" }),
        ))
        .child(row(
            "pdm-reviews".into(),
            "eye",
            words::WAITING_FOR_MY_REVIEW.text().into(),
            Some(waiting),
            *page == Page::Reviews,
            0,
            json!({ "page": "reviews" }),
        ))
        .child(row(
            "pdm-queue".into(),
            "queue",
            words::RELEASE_QUEUE.text().into(),
            None,
            *page == Page::Queue,
            0,
            json!({ "page": "queue" }),
        ));
    col = col.child(projects_heading(
        state_entity,
        state,
        "pdm-new-project",
        json!({ "then": "show" }),
    ));
    if !p.projects_loaded && p.online() {
        col = col.child(
            div()
                .px(px(10.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(words::LOADING.text()),
        );
    }
    for proj in &p.projects {
        let open = p.view.open_projects.contains(&proj.id);
        let on_project = matches!(page, Page::Project { project } if *project == proj.id);
        let tops = crate::pdm_browse::children(&p.browse.bookmarks, proj.id, None);
        let chevron = div()
            .id(gpui::SharedString::from(format!(
                "pdm-toggle-{}",
                proj.id.0
            )))
            .w(px(12.))
            .flex_none()
            .child(if tops.is_empty() {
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
                json!({ "what": "toggle_project", "project": proj.id }),
            ));
        let mut r = div()
            .id(gpui::SharedString::from(format!(
                "pdm-project-{}",
                proj.id.0
            )))
            .h(crate::kit::dense(28.))
            .pl(crate::kit::dense(4.))
            .pr(crate::kit::dense(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(crate::kit::radius(6.))
            .text_size(px(13.))
            .text_color(c(if on_project {
                t.ui.text_strong
            } else {
                t.ui.text
            }))
            .cursor_pointer()
            .child(chevron)
            .child(ic("folder", 14., t.ui.text_muted))
            .child(div().flex_1().min_w_0().truncate().child(proj.name.clone()))
            .on_click(command(
                state_entity,
                "pdm.show",
                json!({ "project": proj.id }),
            ));
        r = if on_project {
            r.bg(c(t.ui.bg_selected)).font_weight(FontWeight::SEMIBOLD)
        } else {
            r.hover(|s| s.bg(c(t.ui.bg_hover)))
        };
        col = col.child(r);
        if open {
            col =
                crate::pdm_browse_views::sidebar_bookmarks(state_entity, state, proj.id, page, col);
        }
    }
    if p.projects_loaded && p.projects.is_empty() {
        col = col.child(
            div()
                .px(px(10.))
                .py(px(2.))
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(c(t.ui.text_faint))
                .child(if p.org_admin() {
                    words::NO_PROJECTS_YET_2.text()
                } else {
                    words::YOU_ARE_IN_NO_PROJECT_YET.text()
                }),
        );
    }
    // the Library: the organisation's templates and bend
    // tables over the user's own
    col = col.child(
        div()
            .mt(px(12.))
            .mb(px(4.))
            .px(px(10.))
            .child(heading(t, words::LIBRARY.text())),
    );
    for kind in crate::app_state::library::LibraryKind::ALL {
        col = col.child(
            row(
                format!("pdm-library-{}", kind.word()),
                crate::library_views::icon(kind),
                kind.title().into(),
                Some(state.library_rows(kind).len()),
                *page == (Page::Library { kind }),
                0,
                json!({ "page": "library", "kind": kind.word() }),
            )
            .named(move || format!("library-page/{}", kind.word())),
        );
    }
    // the organisation's settings, for its admins, from here as from Settings
    if p.org_admin() {
        col = col
            .child(
                div()
                    .mt(px(12.))
                    .mb(px(4.))
                    .px(px(10.))
                    .child(heading(t, words::ORGANISATION.text())),
            )
            .child(
                div()
                    .id("pdm-org-settings-row")
                    .h(crate::kit::dense(28.))
                    .pl(crate::kit::dense(10.))
                    .pr(crate::kit::dense(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(crate::kit::radius(6.))
                    .text_size(px(13.))
                    .text_color(c(t.ui.text))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .child(ic("shield", 14., t.ui.text_muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(words::ORGANISATION_SETTINGS.text()),
                    )
                    .on_click(command(state_entity, "pdm.org_settings", json!({})))
                    .named(|| "button/Organisation Settings…".to_owned()),
            );
    }
    let (pane, scroll) = crate::controls::scroll_y("pdm-sidebar");
    let pane = pane.size_full().child(col);
    div()
        .w(px(state.settings.left_pane))
        .flex_none()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_surface))
        .overflow_hidden()
        .child(crate::controls::with_thumb(pane, scroll, true, t))
}

// ------------------------------------------------------------ lists

/// What a list row shows of an item.
pub(crate) fn row_state(state: &AppState, s: &ItemSummary) -> ItemState {
    let in_review = state
        .pdm
        .reviews
        .waiting
        .iter()
        .chain(state.pdm.reviews.submitted.iter())
        .any(|r| r.state == ReleaseState::InReview && r.lines.iter().any(|l| l.item == s.id));
    item_state(s, in_review)
}

/// The page's title and the words under it.
pub(crate) fn header(t: &Theme, title: &str, sub: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(title.to_owned()),
        )
        .when(!sub.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(sub),
            )
        })
}

/// The server speaks another version of the PDM's API (`pdm_version`):
/// in place of the whole tab, which side is older, what that stops, and
/// what to do; a server this computer runs is offered to run from this
/// app, its database copied first.
fn mismatch_page(
    state_entity: &Entity<AppState>,
    state: &AppState,
    m: &crate::pdm_version::Mismatch,
) -> AnyElement {
    let t = &state.theme;
    let p = &state.pdm;
    let fact = |k: &str, v: String| {
        div()
            .flex()
            .gap(px(10.))
            .text_size(px(12.))
            .child(
                div()
                    .w(px(130.))
                    .flex_none()
                    .text_color(c(t.ui.text_faint))
                    .child(k.to_owned()),
            )
            .child(div().flex_1().min_w_0().text_color(c(t.ui.text)).child(v))
    };
    let mut facts = div().flex().flex_col().gap(px(4.)).child(fact(
        words::THE_SERVER.text(),
        match &p.server_said {
            Some((version, n)) => {
                words::server_imbrex_version_api_n(&n, &state.settings.pdm.server.trim(), &version)
                    .to_string()
            }
            None => state.settings.pdm.server.trim().to_owned(),
        },
    ));
    facts = facts.child(fact(
        words::THIS_VOLASTRA.text(),
        words::api_pdm_protocol(&(pdm_protocol::PROTOCOL)).to_string(),
    ));
    let mut actions = div().flex().flex_wrap().items_center().gap(px(8.));
    // a server of this app's version runs here: the least is to use
    // it (`pdm_servers`; the same organisation's is used by itself)
    for f in state.pdm_servers_of_ours().into_iter().take(2) {
        facts = facts.child(fact(
            words::ON_THIS_COMPUTER.text(),
            words::org_at_listen_api_protocol_how(&f.how(), &f.listen, &f.org(), &f.hello.protocol)
                .to_string(),
        ));
        actions = actions.child(btn(
            state_entity,
            t,
            format!("pdm-use-{}", f.pid),
            words::use_org_s_server_at_listen(&f.listen, &f.org()).to_string(),
            Some("server"),
            Btn::Primary,
            "pdm.servers",
            json!({ "what": "use", "listen": f.listen }),
        ));
    }
    if m.update_here {
        // Set Up on This Computer's container install: updated to this
        // Volastra's image, its database copied first
        actions = actions.child(match state.here_update_waits() {
            // its dialog, closed while the update runs
            _ if state.server_job_running() => btn(
                state_entity,
                t,
                "pdm-update-local",
                words::SHOW_PROGRESS.text(),
                Some("server"),
                Btn::Primary,
                "pdm.server_job",
                json!({ "what": "open" }),
            )
            .into_any_element(),
            None => btn(
                state_entity,
                t,
                "pdm-update-local",
                words::UPDATE_SERVER.text(),
                Some("server"),
                Btn::Primary,
                "pdm.local_server",
                json!({ "run": true, "here": true, "keep_copy": true }),
            )
            .into_any_element(),
            Some(why) => crate::pdm_marks::btn_off(
                t,
                "pdm-update-local",
                words::UPDATE_SERVER.text(),
                None,
                why,
            )
            .into_any_element(),
        });
    }
    actions = actions
        .child(btn(
            state_entity,
            t,
            "pdm-check-again",
            words::CHECK_AGAIN.text(),
            None,
            Btn::Outline,
            "pdm.check_server",
            json!({}),
        ))
        .child(btn(
            state_entity,
            t,
            "pdm-mismatch-settings",
            words::IMBREX_SETTINGS.text(),
            None,
            Btn::Quiet,
            "window.settings",
            json!({ "page": crate::settings::Page::Pdm.name() }),
        ));
    let doing = match &p.check {
        Check::Checking => Some((t.ui.text_muted, words::WORKING_ON_IT.text().to_owned())),
        Check::Failed(why) => Some((t.ui.error, why.render().into_owned())),
        _ => None,
    };
    let card = div()
        .w(px(680.))
        .max_w_full()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .rounded(crate::kit::radius(12.))
        .border_1()
        .border_color(c(t.ui.error))
        .bg(c(t.ui.error_bg))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(ic("warn", 22., t.ui.error))
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(m.title.render().into_owned()),
                ),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(c(t.ui.text))
                .child(m.body.render().into_owned()),
        )
        .child(facts)
        .child(actions)
        .children(
            doing.map(|(col, words)| div().text_size(px(12.)).text_color(c(col)).child(words)),
        );
    div()
        .size_full()
        .p(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_surface))
        .child(card)
        .into_any_element()
}

/// A sidebar's Projects heading, with New Project… as a small + at its right
/// for an admin while connected (not a row at the bottom of the panel).
/// `args` go to `pdm.new_project`.
pub(crate) fn projects_heading(
    state_entity: &Entity<AppState>,
    state: &AppState,
    id: &'static str,
    args: serde_json::Value,
) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let theme = t.clone();
    div()
        .mt(px(12.))
        .mb(px(4.))
        .pl(px(10.))
        .pr(px(4.))
        .h(px(22.))
        .flex()
        .items_center()
        .justify_between()
        .child(heading(t, words::PROJECTS.text()))
        .children((p.org_admin() && p.online()).then(|| {
            div()
                .id(id)
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(5.))
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic("plus", 13., t.ui.text_muted))
                .tooltip(move |_, cx| {
                    crate::kit::Tooltip::view(words::NEW_PROJECT.text(), None, &theme, cx)
                })
                .on_click(command(state_entity, "pdm.new_project", args))
        }))
}

/// Signed out: the tab's page to sign in again, `pdm_ways_views::signed_out_door`.
fn signed_out_page(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    crate::pdm_ways_views::signed_out_door(state_entity, state)
}

/// Not connected: what is wrong and why, what still works and what
/// waits, and Try Again.
pub(crate) fn offline_banner(state_entity: &Entity<AppState>, state: &AppState) -> Option<Div> {
    let t = &state.theme;
    let trouble = state.pdm.trouble(&state.settings.pdm.server)?;
    Some(
        div()
            .flex()
            .items_start()
            .gap(px(10.))
            .p(px(12.))
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.error_bg))
            .child(ic("cloud-off", 16., t.ui.error))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(crate::kit::Said::said(&trouble.title)),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text))
                            .child(crate::kit::Said::said(&trouble.detail)),
                    )
                    // what still works, in one sentence, never a list
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_muted))
                            .child(if matches!(state.pdm.link, Link::Busy { .. }) {
                                crate::pdm_state::MEANWHILE_BUSY.text()
                            } else {
                                crate::pdm_state::MEANWHILE.text()
                            }),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(6.))
                    // another copy of the app has the files: quit it from here
                    .children(matches!(state.pdm.link, Link::Busy { .. }).then(|| {
                        btn(
                            state_entity,
                            t,
                            "pdm-quit-others",
                            if matches!(
                                state.pdm.quit_others,
                                Some(crate::pdm_others::QuitOthers::Asking(_))
                            ) {
                                words::QUITTING.text()
                            } else {
                                words::QUIT_OTHER_VOLASTRAS.text()
                            },
                            None,
                            Btn::Primary,
                            "pdm.quit_others",
                            json!({}),
                        )
                    }))
                    .child(btn(
                        state_entity,
                        t,
                        "pdm-try-again",
                        words::TRY_AGAIN.text(),
                        None,
                        Btn::Outline,
                        "pdm.check_server",
                        json!({ "connect": true }),
                    )),
            ),
    )
}

/// Quit Other Cads, asked first: who holds
/// the PDM's files and what each had unsaved, then Ask Them to Quit; one
/// still open after is most likely asking to save in its own window, and
/// only then is Force Quit offered, saying what it loses. Over Settings,
/// which offers it too.
pub fn quit_others_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    use crate::pdm_others::QuitOthers;
    let q = state.pdm.quit_others.as_ref()?;
    let t = &state.theme;
    let cads = |o: &[crate::pdm_others::Other]| o.iter().filter(|o| o.cad).count();
    let (title, words, others): (String, String, &[crate::pdm_others::Other]) = match q {
        QuitOthers::Looking => (
            words::QUIT_OTHER_VOLASTRAS_2.text().into(),
            words::LOOKING_FOR_WHAT_HOLDS_IMBREXS_FILES.text().into(),
            &[],
        ),
        QuitOthers::Ask(o) => {
            let n = cads(o);
            (
                words::quit_n_other_volastras(&n).to_string(),
                words::EACH_IS_ASKED_TO_QUIT_ONE.text().into(),
                o,
            )
        }
        QuitOthers::Asking(o) => (
            words::ASKING_THEM_TO_QUIT.text().into(),
            words::WAITING_FOR_EACH_TO_QUIT_ONE.text().into(),
            o,
        ),
        QuitOthers::Still(o) => (
            words::o_other_volastras_are_still_open(&cads(o)).to_string(),
            words::EACH_IS_PROBABLY_ASKING_IN_ITS.text().into(),
            o,
        ),
    };
    let mut list = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(6.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border));
    for o in others {
        let note = if !o.cad {
            words::NOT_VOLASTRA_LEFT_ALONE.text().to_owned()
        } else if o.unsaved.is_empty() {
            words::NOTHING_UNSAVED_AT_ITS_LAST_AUTOSAVE
                .text()
                .to_owned()
        } else {
            words::unsaved_join(&o.unsaved.join(cad_words::app::LIST_SEPARATOR.text())).to_string()
        };
        list = list.child(
            div()
                .flex()
                .flex_col()
                .px(px(6.))
                .py(px(4.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text_strong))
                        .child(o.name()),
                )
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(11.))
                        .text_color(c(if o.unsaved.is_empty() {
                            t.ui.text_faint
                        } else {
                            t.ui.warning
                        }))
                        .child(note),
                ),
        );
    }
    let cancel = btn(
        state_entity,
        t,
        "pdm-quit-others-cancel",
        cad_words::app::CANCEL.text(),
        None,
        Btn::Outline,
        "pdm.quit_others",
        json!({ "cancel": true }),
    );
    let mut foot = div().flex().items_center().gap(px(8.));
    foot = match q {
        QuitOthers::Ask(o) => foot
            .child(div().flex_1())
            .child(cancel)
            .when(cads(o) > 0, |f| {
                f.child(btn(
                    state_entity,
                    t,
                    "pdm-quit-others-go",
                    words::ASK_THEM_TO_QUIT.text(),
                    None,
                    Btn::Primary,
                    "pdm.quit_others",
                    json!({ "go": true }),
                ))
            }),
        QuitOthers::Still(_) => foot
            .child(btn(
                state_entity,
                t,
                "pdm-quit-others-force",
                words::FORCE_QUIT.text(),
                None,
                Btn::Danger,
                "pdm.quit_others",
                json!({ "force": true }),
            ))
            .child(div().flex_1())
            .child(cancel)
            .child(btn(
                state_entity,
                t,
                "pdm-quit-others-again",
                words::ASK_AGAIN.text(),
                None,
                Btn::Primary,
                "pdm.quit_others",
                json!({ "go": true }),
            )),
        QuitOthers::Looking | QuitOthers::Asking(_) => foot.child(div().flex_1()).child(cancel),
    };
    let card = div()
        .id("pdm-quit-others")
        .w(px(460.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(18.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 10., 32.))
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(c(t.ui.text))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(title),
        )
        .child(div().min_w_0().text_color(c(t.ui.text_muted)).child(words))
        .when(!others.is_empty(), |d| d.child(list))
        .child(foot);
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

/// A commit refused because its branch moved on from another of the
/// user's computers (a lock is the person's): what
/// happened, and Carry On From the latest, which keeps this computer's work
/// aside as a file.
pub fn moved_on_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let Some(crate::pdm_dialogs::Dialog::MovedOn { doc, item, branch }) = &state.pdm.view.dialog
    else {
        return None;
    };
    let t = &state.theme;
    let detail = state.pdm.details.get(item);
    let b = detail
        .and_then(|d| d.item.as_ref())
        .and_then(|i| i.branches.iter().find(|b| b.id == *branch));
    let number = |v| detail.and_then(|d| d.version(v)).map(|v| v.number);
    let latest = b.and_then(|b| number(b.head));
    let here = state.pdm_link(*doc).and_then(|l| number(l.version));
    let title = state
        .pdm
        .summary(*item)
        .map(|s| s.title.clone())
        .unwrap_or_else(|| words::IT.text().into());
    let at =
        |n: Option<u32>| n.map_or_else(|| words::ITS_LATEST.text().to_owned(), |n| format!("v{n}"));
    let on = b.and_then(|b| b.lock.as_ref()).map_or_else(
        || words::ANOTHER_OF_YOUR_COMPUTERS.text().to_owned(),
        |l| l.device.name.clone(),
    );
    let what = words::latest_was_committed_on_on_your(
        &(b.map_or(words::THE_BRANCH.text(), |b| b.name.as_str())),
        &at(here),
        &at(latest),
        &on,
    )
    .to_string();
    let card = div()
        .id("pdm-moved-on")
        .w(px(440.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(18.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 10., 32.))
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(c(t.ui.text))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(crate::kit::ic("branch", 15., t.ui.text_muted))
                .child(
                    div()
                        .min_w_0()
                        .child(words::title_moved_on_from_another_of(&title).to_string()),
                ),
        )
        .child(div().min_w_0().text_color(c(t.ui.text_muted)).child(what))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1())
                .child(btn(
                    state_entity,
                    t,
                    "pdm-moved-on-cancel",
                    cad_words::app::CANCEL.text(),
                    None,
                    Btn::Outline,
                    "pdm.dismiss",
                    json!({}),
                ))
                .child(btn(
                    state_entity,
                    t,
                    "pdm-moved-on-go",
                    words::carry_on_from_latest(&at(latest)).to_string(),
                    Some("lock"),
                    Btn::Primary,
                    "pdm.dialog",
                    json!({ "what": "go" }),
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

/// The store away: only what is cached opens; Commit and Release wait for
/// it.
pub(crate) fn store_banner(state_entity: &Entity<AppState>, state: &AppState) -> Option<Div> {
    let t = &state.theme;
    if !matches!(state.pdm.store, StoreState::Away(_)) || !state.pdm.online() {
        return None;
    }
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .p(px(12.))
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.warning_bg))
            .child(ic("warn", 15., t.ui.warning))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(words::THE_STORE_IS_NOT_REACHABLE.text()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_muted))
                            .child(words::ONLY_VERSIONS_IN_THIS_COMPUTERS_CACHE.text()),
                    ),
            )
            .child(btn(
                state_entity,
                t,
                "pdm-store-settings",
                words::STORE_SETTINGS.text(),
                None,
                Btn::Outline,
                "window.settings",
                json!({ "page": crate::settings::Page::Pdm.name() }),
            )),
    )
}

/// Whether an item's file is on this computer (in the cache): away from
/// the store, only those open.
pub(crate) fn cached(state: &AppState, s: &ItemSummary) -> bool {
    let Some(root) = state.pdm_cache_root() else {
        return false;
    };
    let dir = root.join(s.id.0.to_string());
    // a file of either engine's
    let has = |folder: std::path::PathBuf| crate::pdm_link::layout::file_in(&folder).is_file();
    has(dir.join(s.latest.0.to_string()))
        || s.main
            .as_ref()
            .is_some_and(|m| has(dir.join(m.version.0.to_string())))
        || has(dir.join("main"))
}

/// A page of items from anywhere (Recent, Locked by me).
fn list_page(
    state_entity: &Entity<AppState>,
    state: &AppState,
    title: &str,
    sub: String,
    items: Vec<&ItemSummary>,
    // Recent: the versions opened of each, in place of its revision
    opened: bool,
    none: &str,
    // what makes the first, under `none`: the button itself
    first: Option<AnyElement>,
    width: f32,
) -> Div {
    let t = &state.theme;
    let mut page = div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(18.))
        .pt(px(14.))
        .pb(px(8.))
        .child(header(t, title, sub));
    if let Some(b) =
        offline_banner(state_entity, state).or_else(|| store_banner(state_entity, state))
    {
        page = page.child(b);
    }
    let rows = Rows {
        bookmarks: Vec::new(),
        show_place: true,
        opened,
        within: None,
        cols: columns(width),
        width,
        then: None,
    };
    page.child(
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(if items.is_empty() {
                match first {
                    Some(b) => div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .child(empty(t, none))
                        .child(div().px(px(24.)).child(b))
                        .into_any_element(),
                    None => empty(t, none),
                }
            } else {
                table(state_entity, state, &items, &rows).into_any_element()
            }),
    )
}

/// What a list of items shows besides them: bookmarks first (a project's
/// top, a bookmark), where each item is (a search, Recent), the bookmark
/// the page is (a row's right-click takes the item out of it), and how
/// many of its columns fit.
pub(crate) struct Rows {
    pub bookmarks: Vec<BookmarkId>,
    pub show_place: bool,
    /// Each item's versions opened, a pill each, in place of its revision,
    /// state and lock, and a double-click opening the latest (Recent).
    pub opened: bool,
    pub within: Option<BookmarkId>,
    pub cols: usize,
    /// The page's width: how many of the grid's cards a row holds before
    /// its pane has been laid out once.
    pub width: f32,
    /// What the items after the bookmarks are, said between them (a
    /// project's top: "In none of its bookmarks · 2").
    pub then: Option<String>,
}

/// How many of the list's columns fit `width`: title and revision always,
/// then state, then lock and changed.
pub(crate) fn columns(width: f32) -> usize {
    if width >= 620. {
        5
    } else if width >= 470. {
        3
    } else {
        2
    }
}

pub(crate) fn empty(t: &Theme, text: &str) -> AnyElement {
    div()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.5))
        .text_color(c(t.ui.text_faint))
        .child(text.to_owned())
        .into_any_element()
}

/// Kind, State, Locked by, and List or Grid.
pub(crate) fn filters(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let f = &state.pdm.view.filters;
    let (kind, st, locked) = (f.kind_word(), f.state_word(), f.locked_word());
    let layout = state.pdm.view.layout;
    let stl = state_entity.clone();
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(dropdown(state_entity, t, "pdm-kind", words::kind_kind(&kind).to_string(), "kind"))
        .child(dropdown(state_entity, t, "pdm-state", words::state_st(&st).to_string(), "state"))
        .child(dropdown(
            state_entity,
            t,
            "pdm-lockedby",
            words::locked_by_locked(&locked).to_string(),
            "locked",
        ))
        .child(div().flex_1())
        .child(
            crate::controls::segmented(
                "pdm-layout",
                t,
                crate::controls::Tone::Subtle,
                vec![
                    crate::controls::Segment::new(Layout::Grid, words::GRID.text()),
                    crate::controls::Segment::new(Layout::List, words::LIST.text()),
                ],
                Some(&layout),
                move |l, _, cx| {
                    stl.update(cx, |s, cx| {
                        s.run(
                            "pdm.ui",
                            json!({ "what": "layout", "value": if l == Layout::Grid { "grid" } else { "list" } }),
                        );
                        cx.notify();
                    })
                },
            ),
        )
}

/// How tall a row of the list is (a bookmark's too), and the caption
/// between its bookmarks and its items: fixed, so only the rows in view
/// are built (`controls::rows_in_view`).
const ITEM_H: f32 = 48.;
const CAPTION_H: f32 = 38.;
const HEAD_H: f32 = 28.;

/// The list's columns, as many as fit (`n`): title, revision, state, lock
/// and changed; `opened` (Recent): the versions opened in place of the
/// revision, the state and the lock, as wide as those shown.
fn table_cols(
    n: usize,
    opened: bool,
    a: AnyElement,
    b: AnyElement,
    c2: AnyElement,
    d: AnyElement,
    e: AnyElement,
) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(div().flex_1().min_w_0().child(a))
        .child(
            div()
                .w(px(match (opened, n) {
                    (false, _) => 44.,
                    (true, 5..) => 298.,
                    (true, _) => 158.,
                }))
                .flex_none()
                .child(b),
        )
        .when(n >= 3 && !opened, |x| {
            x.child(div().w(px(104.)).flex_none().child(c2))
        })
        .when(n >= 5, |x| {
            x.when(!opened, |x| {
                x.child(div().w(px(130.)).flex_none().overflow_hidden().child(d))
            })
            .child(div().w(px(72.)).flex_none().child(e))
        })
}

/// The list: title (and part number), revision, state, lock, changed, as
/// many of them as fit; bookmarks first. A row drags onto a bookmark (a
/// link: it stays where it is); a right-click offers what it can do. Only
/// the rows in view are built: a project's list may hold thousands.
pub(crate) fn table(
    state_entity: &Entity<AppState>,
    state: &AppState,
    items: &[&ItemSummary],
    rows: &Rows,
) -> impl IntoElement {
    let t = &state.theme;
    let n = rows.cols;
    let head = |s: &str| heading(t, s).into_any_element();
    let (pane, scroll) = crate::controls::scroll_y("pdm-table");
    // the column heads, the bookmarks, what the items are, the items
    let nb = rows.bookmarks.len();
    let caption = usize::from(rows.then.is_some());
    let tops = crate::controls::tops_of(
        std::iter::once(HEAD_H)
            .chain(std::iter::repeat_n(ITEM_H, nb))
            .chain(std::iter::repeat_n(CAPTION_H, caption))
            .chain(std::iter::repeat_n(ITEM_H, items.len())),
    );
    let (range, above, below) = crate::controls::rows_in_view(&scroll, &tops);
    let mut list = div()
        .flex()
        .flex_col()
        .child(div().h(px(above)).flex_none());
    if range.contains(&0) {
        list = list.child(
            div()
                .h(px(HEAD_H))
                .flex_none()
                .px(px(8.))
                .flex()
                .items_center()
                .border_b_1()
                .border_color(c(t.ui.border))
                .child(table_cols(
                    n,
                    rows.opened,
                    head(words::TITLE.text()),
                    head(if rows.opened {
                        words::VERSIONS_OPENED.text()
                    } else {
                        words::REV.text()
                    }),
                    head(words::STATE.text()),
                    head(words::LOCK.text()),
                    head(words::CHANGED.text()),
                )),
        );
    }
    let marks = range.start.max(1).min(1 + nb)..range.end.clamp(1, 1 + nb);
    if !marks.is_empty() {
        list = list.children(crate::pdm_browse_views::bookmark_rows(
            state_entity,
            state,
            &rows.bookmarks[marks.start - 1..marks.end - 1],
        ));
    }
    if let Some(then) = &rows.then
        && range.contains(&(1 + nb))
    {
        list = list.child(
            div()
                .h(px(CAPTION_H))
                .flex_none()
                .flex()
                .items_end()
                .pb(px(6.))
                .px(px(8.))
                .child(heading(t, then)),
        );
    }
    let first = 1 + nb + caption;
    let shown = range.start.max(first) - first..range.end.max(first) - first;
    for s in &items[shown] {
        list = list.child(item_row(state_entity, state, s, rows));
    }
    let pane = pane
        .size_full()
        .child(list.child(div().h(px(below)).flex_none()));
    crate::controls::with_thumb(pane, scroll, true, t)
}

/// One item's row of the list.
fn item_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    rows: &Rows,
) -> impl IntoElement {
    let t = &state.theme;
    let me = state.pdm.me_id();
    let now = crate::pdm_time::now_ms();
    let away =
        matches!(state.pdm.store, StoreState::Away(_)) || !matches!(state.pdm.link, Link::Online);
    let n = rows.cols;
    let cols = |a, b, c2, d, e| table_cols(n, rows.opened, a, b, c2, d, e);
    let st = row_state(state, s);
    let on = state.pdm.view.selected == Some(s.id);
    // dimmed only while the server is away: its file looked for then
    // alone (up to three `stat`s a row, every render)
    let gone = away && !cached(state, s);
    let lock = s.locks.first().map(|l| {
        let mine = Some(l.user.id) == me;
        lock_mark(t, mine, &l.user.name, 11.5).into_any_element()
    });
    // in Recent, what each of them opens
    let opened = if rows.opened {
        state.pdm_opened(s)
    } else {
        Vec::new()
    };
    let rev = match &s.revision {
        _ if !opened.is_empty() => {
            crate::pdm_recent::pills(state_entity, state, s, &opened, "pdm-recent")
                .into_any_element()
        }
        Some(r) => revision(t, r, 12., false).into_any_element(),
        None => mono(t, "—", 12., t.ui.text_faint).into_any_element(),
    };
    let mut title = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(crate::pdm_marks::item_thumb(state, s, 32.))
        .child(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(13.))
                        .text_color(c(if gone {
                            t.ui.text_faint
                        } else {
                            t.ui.text_strong
                        }))
                        .child(ic(kind_icon(s.kind), 12., t.ui.text_faint))
                        .child(s.title.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(mono(
                            t,
                            s.number_shown().unwrap_or_default().to_owned(),
                            11.,
                            t.ui.text_faint,
                        ))
                        // where it is, when the rows are from many
                        // places
                        .children(rows.show_place.then(|| {
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(c(t.ui.text_faint))
                                .child(item_place(state, s, rows.within))
                        }))
                        .children(gone.then(|| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(11.))
                                .text_color(c(t.ui.warning))
                                .child(ic("cloud-off", 11., t.ui.warning))
                                .child(words::NOT_ON_THIS_COMPUTER.text())
                        })),
                ),
        );
    if gone {
        title = title.opacity(0.75);
    }
    let row = div()
        .id(gpui::SharedString::from(format!("pdm-item-{}", s.id.0)))
        .h(px(48.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(6.))
        .cursor_pointer()
        .child(cols(
            title.into_any_element(),
            rev,
            state_mark(t, st, 11.5).into_any_element(),
            lock.unwrap_or_else(|| div().into_any_element()),
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(if s.changed_at > 0 {
                    crate::pdm_time::when(s.changed_at, now)
                } else {
                    String::new()
                })
                .into_any_element(),
        ));
    let row = if on {
        row.bg(c(t.ui.bg_selected))
    } else {
        row.hover(|x| x.bg(c(t.ui.bg_hover)))
    };
    let id = s.id;
    let st2 = state_entity.clone();
    let opens = crate::pdm_recent::opens(id, opened.first());
    let row = crate::pdm_browse_views::item_row_extras(state_entity, state, row, s, rows);
    row.on_click(move |ev, _, cx| {
        st2.update(cx, |s, cx| {
            if ev.click_count() >= 2 {
                s.run("pdm.open_version", opens.clone());
            } else {
                s.run("pdm.ui", json!({ "what": "select", "item": id }));
            }
            cx.notify();
        })
    })
}

/// "Pump Line · Housing +1": an item's project and the bookmarks that link
/// it, but the one the list is (`within`).
fn item_place(state: &AppState, s: &ItemSummary, within: Option<BookmarkId>) -> String {
    let project = state.pdm.project_name(s.project);
    let mut marks = crate::pdm_browse::marks_of(&state.pdm.browse.bookmarks, s.id);
    marks.retain(|b| Some(b.id) != within);
    match marks.as_slice() {
        [] => project,
        [one] => cad_words::app::clauses(&project, &one.name).to_string(),
        [first, rest @ ..] => format!("{project} · {} +{}", first.name, rest.len()),
    }
}

/// A grid card's size and the gap between cards: fixed, so only the rows
/// of cards in view are built.
const CARD_W: f32 = 168.;
const CARD_H: f32 = 160.;
const CARD_GAP: f32 = 10.;

/// The grid: each item a card with its picture; bookmarks first, as rows.
pub(crate) fn grid(
    state_entity: &Entity<AppState>,
    state: &AppState,
    items: &[&ItemSummary],
    rows: &Rows,
) -> impl IntoElement {
    let t = &state.theme;
    let (pane, scroll) = crate::controls::scroll_y("pdm-grid");
    // as many cards to a row as its pane holds (the page's width before the
    // pane has been laid out), the bookmarks above as the list has them
    let laid = f32::from(scroll.bounds().size.width);
    let wide = if laid > 1. { laid } else { rows.width - 36. };
    let per = (((wide + CARD_GAP) / (CARD_W + CARD_GAP)).floor() as usize).max(1);
    let nb = rows.bookmarks.len();
    let lines = items.len().div_ceil(per);
    let tops = crate::controls::tops_of(
        std::iter::repeat_n(ITEM_H, nb)
            .chain(std::iter::once(6.))
            .chain(std::iter::repeat_n(CARD_H + CARD_GAP, lines)),
    );
    let (range, above, below) = crate::controls::rows_in_view(&scroll, &tops);
    let mut list = div()
        .flex()
        .flex_col()
        .child(div().h(px(above)).flex_none());
    let marks = range.start.min(nb)..range.end.min(nb);
    if !marks.is_empty() {
        list = list.children(crate::pdm_browse_views::bookmark_rows(
            state_entity,
            state,
            &rows.bookmarks[marks],
        ));
    }
    if range.contains(&nb) {
        list = list.child(div().h(px(6.)).flex_none());
    }
    let first = nb + 1;
    let shown = range.start.max(first) - first..range.end.max(first) - first;
    for line in shown {
        let mut cards = div()
            .h(px(CARD_H + CARD_GAP))
            .flex_none()
            .flex()
            .items_start()
            .gap(px(CARD_GAP));
        for s in items.iter().skip(line * per).take(per) {
            cards = cards.child(card(state_entity, state, s, rows));
        }
        list = list.child(cards);
    }
    let pane = pane
        .size_full()
        .child(list.child(div().h(px(below)).flex_none()));
    crate::controls::with_thumb(pane, scroll, true, t)
}

/// One item's card of the grid.
fn card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    rows: &Rows,
) -> impl IntoElement {
    let t = &state.theme;
    let me = state.pdm.me_id();
    let st = row_state(state, s);
    let on = state.pdm.view.selected == Some(s.id);
    let id = s.id;
    let st2 = state_entity.clone();
    let card0 = div()
        .id(gpui::SharedString::from(format!("pdm-card-{}", s.id.0)))
        .w(px(CARD_W))
        .h(px(CARD_H))
        .flex_none()
        .p(px(6.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(if on { t.ui.accent } else { t.ui.border }))
        .cursor_pointer()
        .hover(|x| x.bg(c(t.ui.bg_hover)))
        .child(
            div()
                .h(px(96.))
                .rounded(crate::kit::radius(6.))
                .bg(c(t.ui.bg_base))
                .flex()
                .items_center()
                .justify_center()
                // its committed picture, else its kind
                .child(crate::pdm_marks::item_picture(state, s, 92.)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(12.5))
                .text_color(c(t.ui.text_strong))
                .child(ic(kind_icon(s.kind), 11., t.ui.text_faint))
                .child(div().flex_1().min_w_0().truncate().child(s.title.clone()))
                .children(s.locks.first().map(|l| {
                    let mine = Some(l.user.id) == me;
                    ic(
                        "lock",
                        11.,
                        if mine {
                            t.pdm.lock_mine
                        } else {
                            t.pdm.lock_other
                        },
                    )
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(mono(
                    t,
                    s.number_shown().unwrap_or_default().to_owned(),
                    10.5,
                    t.ui.text_faint,
                ))
                .children(s.revision.as_ref().map(|r| revision(t, r, 11., false)))
                .child(state_mark(t, st, 10.5)),
        );
    crate::pdm_browse_views::item_row_extras(state_entity, state, card0, s, rows).on_click(
        move |ev, _, cx| {
            st2.update(cx, |s, cx| {
                if ev.click_count() >= 2 {
                    s.run("pdm.open_version", json!({ "item": id }));
                } else {
                    s.run("pdm.ui", json!({ "what": "select", "item": id }));
                }
                cx.notify();
            })
        },
    )
}

// ------------------------------------------------------------ an item

/// An item's page: its versions at the left, the one selected at the
/// right.
fn item_page(state_entity: &Entity<AppState>, state: &AppState, item: ItemId) -> AnyElement {
    let t = &state.theme;
    let v = &state.pdm.view;
    let selected = state.pdm_picked(item);
    let left = versions_column(state_entity, state, item);
    // two versions compared, in place of the one's details
    let compared = state.pdm_compared().and_then(|(_, from, to)| {
        let d = state.pdm.details.get(&item)?;
        Some((d.version(from)?, d.version(to)?))
    });
    let detailed = v.compare.as_ref().is_some_and(|c| c.detailed);
    let right = match (state.pdm.details.get(&item), selected, compared) {
        (_, _, Some((from, to))) => {
            crate::pdm_compare_views::compare(state_entity, state, item, from, to, detailed)
                .into_any_element()
        }
        // its versions on their way: what it opens on comes with them
        (Some(d), None, None) if d.loading && d.versions.is_empty() => {
            empty(t, words::LOADING.text())
        }
        (Some(d), Some(Pick::Version(sel)), None) => match d.version(sel) {
            Some(ver) => version_details(state_entity, state, item, ver, None).into_any_element(),
            None => select_hint(t).into_any_element(),
        },
        // a row of work: it, over what the version it stands on holds
        (Some(d), Some(Pick::Work(b)), None) => match d
            .item
            .as_ref()
            .and_then(|i| i.branches.iter().find(|x| x.id == b))
            .and_then(|x| d.version(x.head))
        {
            Some(ver) => {
                version_details(state_entity, state, item, ver, Some(b)).into_any_element()
            }
            None => select_hint(t).into_any_element(),
        },
        (None, _, _) => empty(t, words::LOADING.text()),
        _ => select_hint(t).into_any_element(),
    };
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .gap(crate::kit::gap(6.))
        // every island beside another resizes: the left
        // pane's width, shared
        .child(
            div()
                .relative()
                .flex_none()
                .flex()
                .child(left)
                .child(crate::shell::pane_edge(state_entity, state)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .rounded(crate::kit::radius(10.))
                .bg(c(t.ui.bg_surface))
                .overflow_hidden()
                .child(right),
        )
        .into_any_element()
}

/// "Branches: All | This branch" over a versions graph:
/// `what` is `branches` (the item page) or `pane_branches` (This Part).
pub(crate) fn branches_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    what: &'static str,
    only: bool,
) -> Div {
    let st = state_entity.clone();
    div()
        .px(px(10.))
        .pb(px(6.))
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(words::BRANCHES.text())
        .child(crate::controls::segmented(
            gpui::SharedString::from(format!("pdm-{what}")),
            t,
            crate::controls::Tone::Subtle,
            vec![
                crate::controls::Segment::new(false, words::ALL.text()),
                crate::controls::Segment::new(true, words::THIS_BRANCH.text()),
            ],
            Some(&only),
            move |o, _, cx| {
                st.update(cx, |s, cx| {
                    s.run(
                        "pdm.ui",
                        json!({ "what": what, "value": if o { "current" } else { "all" } }),
                    );
                    cx.notify();
                })
            },
        ))
}

/// A right-click on a row of the versions graph: its branch's menu
/// (`pdm.ui` `menu` `branch`: Delete Branch…).
fn branch_menu(
    state_entity: &Entity<AppState>,
    item: ItemId,
    branch: Option<pdm_protocol::BranchId>,
) -> impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    let st = state_entity.clone();
    move |ev, _, cx| {
        let Some(branch) = branch else {
            return;
        };
        cx.stop_propagation();
        let at = [f32::from(ev.position.x), f32::from(ev.position.y)];
        st.update(cx, |s, cx| {
            s.run(
                "pdm.ui",
                json!({ "what": "menu", "which": "branch", "item": item, "branch": branch, "at": at }),
            );
            cx.notify();
        })
    }
}

fn select_hint(t: &Theme) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .child(ic("history", 22., t.ui.text_faint))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_muted))
                .child(words::SELECT_A_VERSION.text()),
        )
}

/// The item page's left column: the item, All versions or Revisions, and
/// the graph.
fn versions_column(state_entity: &Entity<AppState>, state: &AppState, item: ItemId) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let s = p.summary(item).cloned();
    let mode = p.view.versions;
    let others = p.view.others;
    let st = state_entity.clone();
    let tabs = crate::controls::segmented(
        "pdm-versions-mode",
        t,
        crate::controls::Tone::Pane,
        vec![
            crate::controls::Segment::new(Versions::All, words::ALL_VERSIONS.text()),
            crate::controls::Segment::new(Versions::Revisions, words::REVISIONS.text()),
            crate::controls::Segment::new(Versions::Releases, words::RELEASES.text()),
        ],
        Some(&mode),
        move |m, _, cx| {
            st.update(cx, |s, cx| {
                s.run("pdm.ui", json!({ "what": "versions", "value": m.as_str() }));
                cx.notify();
            })
        },
    )
    .flex_1();
    let mut col = div()
        .w(px(state.settings.left_pane.max(300.)))
        .flex_none()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_surface))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .pt(px(10.))
                .pb(px(8.))
                .child(btn(
                    state_entity,
                    t,
                    "pdm-back",
                    "",
                    Some("arrow-left"),
                    Btn::Quiet,
                    "pdm.ui",
                    json!({ "what": "back" }),
                ))
                .child(thumb(
                    t,
                    s.as_ref().map_or(pdm_protocol::ItemKind::Part, |s| s.kind),
                    34.,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .truncate()
                                .child(s.as_ref().map(|s| s.title.clone()).unwrap_or_default()),
                        )
                        .child(identity_line(state, item, 11.)),
                ),
        )
        .child(div().px(px(8.)).pb(px(6.)).flex().child(tabs));
    // only one branch and where it came from; one of
    // another item's is none of this one's
    let only = p.view.branches.filter(|b| {
        p.details
            .get(&item)
            .and_then(|d| d.item.as_ref())
            .is_some_and(|i| i.branches.iter().any(|x| x.id == *b))
    });
    col = col.child(branches_row(state_entity, t, "branches", only.is_some()));
    if mode == Versions::Revisions {
        let st = state_entity.clone();
        col = col.child(
            div()
                .px(px(10.))
                .pb(px(6.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(words::OTHERS.text())
                .child(crate::controls::segmented(
                    "pdm-others",
                    t,
                    crate::controls::Tone::Subtle,
                    vec![
                        crate::controls::Segment::new(Others::Folded, words::FOLDED.text()),
                        crate::controls::Segment::new(Others::Dimmed, words::DIMMED.text()),
                    ],
                    Some(&others),
                    move |o, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run(
                                "pdm.ui",
                                json!({ "what": "others", "value": if o == Others::Dimmed { "dimmed" } else { "folded" } }),
                            );
                            cx.notify();
                        })
                    },
                )),
        );
    }
    col = col.child(div().h(px(1.)).bg(c(t.ui.border)));
    let list = version_list(
        state_entity,
        state,
        item,
        mode,
        others,
        Selection::On(state.pdm_picked(item)),
        "version",
        false,
        None,
        only,
        p.view.release,
    );
    let (pane, scroll) = crate::controls::scroll_y("pdm-versions");
    let pane = pane.size_full().p(px(6.)).child(list);
    col.child(crate::controls::with_thumb(pane, scroll, true, t))
}

/// "PL-1001 · B · ○ Draft": what an item is now.
pub(crate) fn identity_line(state: &AppState, item: ItemId, size: f32) -> Div {
    let t = &state.theme;
    let s = state.pdm.summary(item);
    let mut d = div().flex().items_center().gap(px(5.));
    if let Some(s) = s {
        if let Some(pn) = s.number_shown() {
            d = d
                .child(mono(t, pn.to_owned(), size, t.ui.text_faint))
                .child(sep(t));
        }
        if let Some(r) = &s.revision {
            d = d.child(revision(t, r, size, false)).child(sep(t));
        }
        d = d.child(state_mark(t, row_state(state, s), size));
    }
    d
}

/// Whether a versions graph selects, and what (one graph everywhere,
/// selecting where a pick changes what shows).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Selection {
    /// This Part: what shows is the document's own, so a click selects
    /// nothing; a double-click opens, and a release's row still reads what
    /// changed since the one before.
    Off,
    /// The PDM's tab: every row selects, work not committed too, and
    /// this is the one selected.
    On(Option<Pick>),
}

/// An item's versions as a graph: the item page's, the
/// right island's and This Part's, `what` naming its rows' ids.
#[allow(clippy::too_many_arguments)]
pub(crate) fn version_list(
    state_entity: &Entity<AppState>,
    state: &AppState,
    item: ItemId,
    mode: Versions,
    others: Others,
    selection: Selection,
    what: &'static str,
    compact: bool,
    focus: Option<cad_core::ids::DocId>,
    only: Option<pdm_protocol::BranchId>,
    release: Option<pdm_protocol::ReleaseId>,
) -> AnyElement {
    let t = &state.theme;
    let p = &state.pdm;
    let Some(d) = p.details.get(&item) else {
        return empty(
            t,
            if p.online() {
                words::LOADING.text()
            } else {
                words::NOT_LOADED.text()
            },
        );
    };
    let Some(it) = d.item.as_ref() else {
        return empty(t, words::LOADING.text());
    };
    // working copies with changes (the user's work, not committed), and
    // what is marked Open: everything open here, or (This Part) its own
    // document alone, so the one in front is plain
    let working = state.pdm_working_of(item);
    // comparing on the item's page: the version compared with
    let compared_with = state
        .pdm_compared()
        .filter(|c| c.0 == item && what == "version")
        .map(|c| c.1);
    let (open_versions, open_work) = state.pdm_open_of(item, focus);
    let selects = matches!(selection, Selection::On(_));
    let (selected, selected_work) = match selection {
        Selection::On(Some(Pick::Version(v))) => (Some(v), None),
        Selection::On(Some(Pick::Work(b))) => (None, Some(b)),
        _ => (None, None),
    };
    let g = pdm_graph::layout(&pdm_graph::Input {
        versions: &d.versions,
        branches: &it.branches,
        working: &working,
        me: p.me_id(),
        mode,
        others,
        unfolded: &p.view.unfolded,
        early: p.view.early_shown.contains(&item),
        keep: if compact { 7 } else { 10 },
        only,
    });
    let now = crate::pdm_time::now_ms();
    let gutter = 8. + g.lanes as f32 * LANE_W + 6.;
    let lane_x = move |lane: usize| -> f32 { 8. + lane as f32 * LANE_W + LANE_W / 2. };
    let me = p.me_id();
    // each branch its lane's colour, in the order branches began (the
    // lanes told apart)
    let lane_rgba = |lane: usize| t.pdm.branches[lane % t.pdm.branches.len()];
    // the release selected in the Releases view: the one picked, else the
    // selected version's newest
    let picked = release.filter(|r| {
        selected
            .and_then(|v| d.version(v))
            .is_some_and(|v| v.revisions.iter().any(|x| x.release == *r))
    });
    let selected_release = picked.or_else(|| {
        selected
            .and_then(|v| d.version(v))
            .and_then(crate::pdm_releases::newest)
            .map(|r| r.release)
    });
    // the rows open here, ringed in the graph and labelled Open
    let open_rows: Vec<bool> = g
        .rows
        .iter()
        .map(|r| match &r.kind {
            RowKind::Work { branch, .. } => open_work.contains(branch),
            RowKind::Version { id, .. } => open_versions.contains(id),
            _ => false,
        })
        .collect();
    let mut rows = div().relative().flex().flex_col();
    for (n, row) in g.rows.iter().enumerate() {
        let el: AnyElement = match &row.kind {
            RowKind::Work {
                branch,
                lock,
                mine,
                started,
            } => {
                // a branch begun goes by its name, so it is seen to be there;
                // what it is in its tooltip
                let b = it.branches.iter().find(|b| b.id == *branch);
                // words short enough to show beside the branch's pill and
                // Open in the narrow list (the pane's, the item page's)
                let first = |n: &str| n.split_whitespace().next().unwrap_or(n).to_owned();
                let who = match (mine, lock) {
                    _ if *started && b.is_none() => words::A_NEW_BRANCH.text().to_owned(),
                    _ if *started && !*mine => words::NOTHING_YET.text().to_owned(),
                    (false, Some(l)) => words::name_s_work(&first(&l.user.name)).to_string(),
                    _ => words::YOUR_WORK.text().to_owned(),
                };
                let on = selected_work == Some(*branch);
                // what it is, and since when it is locked (the row has no
                // room for the time)
                // a colleague's with nothing committed opens as the version
                // it started from: never as if it held their work
                let empty = !d.versions.iter().any(|v| v.branch == *branch);
                let from = b.and_then(|b| b.from).and_then(|f| d.version(f));
                let tip = match (started, lock) {
                    (false, Some(l)) if empty && !*mine && from.is_some() => from.map(|v| {
                        words::locked_by_name_since_nothing_committed_opens_v(
                            &v.number,
                            &l.user.name,
                            &crate::pdm_time::when(l.taken_at, now),
                        )
                        .to_string()
                    }),
                    (true, _) => Some(match from {
                        Some(v) => {
                            words::started_from_v_number_nothing_committed(&v.number).to_string()
                        }
                        None => words::NOTHING_COMMITTED_ON_IT_YET.text().to_owned(),
                    }),
                    (false, Some(l)) => Some(
                        words::not_committed_locked_by_clone_since(
                            &l.user.name,
                            // the message's choice
                            if Some(l.user.id) == me { "yes" } else { "no" },
                            &(crate::pdm_time::when(l.taken_at, now)),
                        )
                        .to_string(),
                    ),
                    (false, None) => Some(words::NOT_COMMITTED.text().to_owned()),
                };
                let theme = t.clone();
                // someone else's opens too, its last commit to look at; one just begun is not the server's yet
                let opens = *mine || b.is_some();
                let (st, branch_id) = (state_entity.clone(), *branch);
                div()
                    .id(gpui::SharedString::from(format!(
                        "pdm-{what}-work-{}",
                        branch.0
                    )))
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        branch_menu(state_entity, item, Some(*branch)),
                    )
                    // a double-click opens it, as a version's row opens
                    // that version; where the graph selects, a click
                    // selects any, as a click does a version's
                    .when(opens || selects, |r| {
                        r.rounded(crate::kit::radius(6.))
                            .cursor_pointer()
                            .when(!on, |r| r.hover(|x| x.bg(c(t.ui.bg_hover))))
                            .on_click(move |ev, _, cx| {
                                st.update(cx, |s, cx| {
                                    if ev.click_count() >= 2 {
                                        if opens {
                                            s.run(
                                                "pdm.open_branch_head",
                                                json!({ "item": item, "line": { "branch": branch_id } }),
                                            );
                                        }
                                    } else if selects {
                                        s.run(
                                            "pdm.ui",
                                            json!({ "what": what, "work": branch_id }),
                                        );
                                    }
                                    cx.notify();
                                })
                            })
                    })
                    .when(on, |r| r.bg(c(t.ui.bg_selected)))
                    .h(px(ROW_H))
                    .pl(px(gutter + 30.))
                    .pr(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    // its branch always, in its lane's colour, as a branch's
                    // latest version has it: which work it is must be plain
                    .children(b.map(|b| {
                        crate::pdm_marks::branch_pill_saying(
                            t,
                            format!("pdm-{what}-work-branch-{n}"),
                            &b.name,
                            lane_rgba(row.lane),
                            11.,
                            words::name_work_on_it_not_committed(&b.name).to_string(),
                        )
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .italic()
                            .text_size(px(12.5))
                            .text_color(c(if on { t.ui.text_strong } else { t.ui.text_muted }))
                            .child(who),
                    )
                    // the user's own lock its icon alone (the words say whose
                    // work), and no time, so the branch's name keeps its room
                    .children(lock.as_ref().map(|l| {
                        let mine = Some(l.user.id) == me;
                        if mine {
                            div().flex_none().child(ic("lock", 11., t.pdm.lock_mine))
                        } else {
                            lock_mark(t, mine, &l.user.name, 11.)
                        }
                    }))
                    .children(
                        (lock.is_none() && !*started)
                            .then(|| div().flex_none().child(ic("lock", 11., t.pdm.lock_mine))),
                    )
                    .children(open_rows[n].then(|| {
                        open_mark(t, lane_rgba(row.lane), format!("pdm-{what}-open-{n}"))
                    }))
                    .when_some(tip, |r, tip| {
                        r.tooltip(move |_, cx| {
                            crate::kit::Tooltip::view(tip.clone(), None, &theme, cx)
                        })
                    })
                    .into_any_element()
            }
            RowKind::Version {
                id,
                number,
                revision: rev,
                dim,
                head_of,
            } => {
                let v = d.version(*id);
                // the branch whose latest version it is, by its name
                let head = head_of.and_then(|b| it.branches.iter().find(|x| x.id == b));
                let on = selected == Some(*id);
                let msg = v.map(|v| v.message.clone()).unwrap_or_default();
                let at = v
                    .map(|v| crate::pdm_time::when(v.created_at, now))
                    .unwrap_or_default();
                let id = *id;
                let st = state_entity.clone();
                let menu = branch_menu(state_entity, item, v.map(|v| v.branch));
                let mut r = div()
                    .id(gpui::SharedString::from(format!("pdm-{what}-{}", id.0)))
                    .on_mouse_down(gpui::MouseButton::Right, menu)
                    .h(px(ROW_H))
                    .pl(px(gutter))
                    .pr(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded(crate::kit::radius(6.))
                    .cursor_pointer()
                    .child(
                        div()
                            .w(px(26.))
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(c(t.ui.text_muted))
                            .child(format!("v{number}")),
                    )
                    .children(rev.as_ref().map(|r| revision_pill(t, r, 11.)))
                    .children(head.map(|b| {
                        crate::pdm_marks::branch_pill(
                            t,
                            format!("pdm-{what}-branch-{n}"),
                            &b.name,
                            lane_rgba(row.lane),
                            11.,
                        )
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(match head {
                                // less beside Open, so the time keeps its
                                // place in the narrow list
                                Some(_) if open_rows[n] => 40.,
                                Some(_) => crate::pdm_marks::BRANCH_PILL_ROOM,
                                None => 0.,
                            }))
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(c(if on { t.ui.text_strong } else { t.ui.text }))
                            .child(msg),
                    )
                    .children(
                        open_rows[n].then(|| {
                            open_mark(t, lane_rgba(row.lane), format!("pdm-{what}-open-{n}"))
                        }),
                    )
                    .children((compared_with == Some(id)).then(|| compared_label(t)))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_faint))
                            .child(at),
                    )
                    .on_click(move |ev, _, cx| {
                        st.update(cx, |s, cx| {
                            // ⌥-click while comparing: the one compared with
                            if ev.modifiers().alt && compared_with.is_some() {
                                s.run("pdm.ui", json!({ "what": "compare_from", "version": id }));
                            } else if ev.click_count() >= 2 {
                                s.run("pdm.open_version", json!({ "item": item, "version": id }));
                            } else if selects {
                                s.run("pdm.ui", json!({ "what": what, "version": id }));
                            }
                            cx.notify();
                        })
                    });
                if *dim {
                    r = r.opacity(0.45);
                }
                r = if on {
                    r.bg(c(t.ui.bg_selected))
                } else {
                    r.hover(|x| x.bg(c(t.ui.bg_hover)))
                };
                r.into_any_element()
            }
            RowKind::Fold {
                count,
                branches,
                first,
            } => {
                let first = *first;
                div()
                    .id(gpui::SharedString::from(format!("pdm-fold-{}", first.0)))
                    .h(px(ROW_H - 6.))
                    .pl(px(gutter))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_faint))
                    .hover(|x| x.text_color(c(t.ui.text_muted)))
                    .child(ic("chevron-right", 11., t.ui.text_faint))
                    .child(words::count_versions_on_branches(&branches, &count).to_string())
                    .on_click(command(
                        state_entity,
                        "pdm.ui",
                        json!({ "what": "unfold", "version": first }),
                    ))
                    .into_any_element()
            }
            // the Releases view: the release, the version
            // it released and its branch; under it what it is compared
            // with, what changed once both are read, and whether it is
            // built on that one
            RowKind::Release {
                revision: rev,
                version,
                number,
                of_lane,
            } => {
                let id = *version;
                let rel = rev.release;
                let on = selected == Some(id) && selected_release == Some(rel);
                let branch = d
                    .version(id)
                    .and_then(|v| it.branches.iter().find(|b| b.id == v.branch))
                    .map(|b| b.name.clone())
                    .unwrap_or_default();
                let before = crate::pdm_releases::before(&d.versions, rel);
                let under = match before {
                    None => div().truncate().child(words::THE_FIRST_RELEASE.text()),
                    Some(b) => {
                        let label = b.revision.label.clone();
                        let counts = p
                            .compared
                            .counts
                            .get(&(b.version.id, id))
                            .map(|&(a, ch, r)| {
                                let said: Vec<String> = [
                                    (a > 0).then(|| words::n_added(&a)),
                                    (ch > 0).then(|| words::n_changed(&ch)),
                                    (r > 0).then(|| words::n_removed(&r)),
                                ]
                                .into_iter()
                                .flatten()
                                .map(|w| w.to_string())
                                .collect();
                                if said.is_empty() {
                                    words::NO_FEATURE_CHANGED.text().to_owned()
                                } else {
                                    said.join(cad_words::app::LIST_SEPARATOR.text())
                                }
                            })
                            // an algorithmic part's script, line by line
                            .or_else(|| {
                                p.compared
                                    .scripts
                                    .get(&(b.version.id, id))
                                    .map(|d| cad_words::lowered(&d.words()))
                            });
                        let built = crate::pdm_releases::built_on(&d.versions, id, b.version.id);
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(div().min_w_0().truncate().child(match counts {
                                Some(c0) => words::vs_label_c0(&c0, &label).to_string(),
                                None => words::vs_label(&label).to_string(),
                            }))
                            .when(!built, |x| {
                                x.child(
                                    div()
                                        .flex_none()
                                        .grows_to_text()
                                        .text_color(c(t.ui.warning))
                                        .child(words::not_built_on_label(&label).to_string()),
                                )
                            })
                    }
                };
                let st = state_entity.clone();
                let mut r = div()
                    .id(gpui::SharedString::from(format!(
                        "pdm-{what}-release-{}",
                        rel.0
                    )))
                    .h(px(RELEASE_H))
                    .pl(px(gutter))
                    .pr(px(8.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(2.))
                    .rounded(crate::kit::radius(6.))
                    .cursor_pointer()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(revision_pill(t, rev, 11.))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.5))
                                    .text_color(c(if on { t.ui.text_strong } else { t.ui.text }))
                                    .child(words::from_v_number(&number).to_string()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .size(px(6.))
                                            .flex_none()
                                            .rounded_full()
                                            .bg(c(lane_rgba(*of_lane))),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(11.))
                                            .text_color(c(t.ui.text_muted))
                                            .child(branch),
                                    ),
                            )
                            .children((compared_with == Some(id)).then(|| compared_label(t)))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(c(t.ui.text_faint))
                                    .child(crate::pdm_time::when(rev.at, now)),
                            ),
                    )
                    .child(
                        under
                            .overflow_hidden()
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_muted)),
                    )
                    .on_click(move |ev, _, cx| {
                        st.update(cx, |s, cx| {
                            if ev.modifiers().alt && compared_with.is_some() {
                                s.run("pdm.ui", json!({ "what": "compare_from", "version": id }));
                            } else if ev.click_count() >= 2 {
                                s.run("pdm.open_version", json!({ "item": item, "version": id }));
                            } else if selects {
                                s.run(
                                    "pdm.ui",
                                    json!({ "what": what, "version": id, "release": rel }),
                                );
                            } else {
                                s.run("pdm.ui", json!({ "what": "read_release", "release": rel }));
                            }
                            cx.notify();
                        })
                    });
                r = if on {
                    r.bg(c(t.ui.bg_selected))
                } else {
                    r.hover(|x| x.bg(c(t.ui.bg_hover)))
                };
                r.into_any_element()
            }
            RowKind::Early { from, to } => div()
                .id(gpui::SharedString::from(format!("pdm-early-{}", item.0)))
                .h(px(ROW_H - 6.))
                .pl(px(gutter))
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .hover(|x| x.text_color(c(t.ui.text_muted)))
                .child(ic("chevron-right", 11., t.ui.text_faint))
                .child(words::v_from_v_to(&from, &to).to_string())
                .on_click(command(
                    state_entity,
                    "pdm.ui",
                    json!({ "what": "early", "item": item }),
                ))
                .into_any_element(),
        };
        rows = rows.child(el);
    }
    // row heights: folds are shorter
    let heights: Vec<f32> = g
        .rows
        .iter()
        .map(|r| match r.kind {
            RowKind::Fold { .. } | RowKind::Early { .. } => ROW_H - 6.,
            RowKind::Release { .. } => RELEASE_H,
            _ => ROW_H,
        })
        .collect();
    let line = c(t.ui.text_faint);
    let lane_cols: Vec<gpui::Hsla> = t.pdm.branches.iter().map(|x| c(*x)).collect();
    let prod = c(t.pdm.production);
    let surface = c(t.ui.bg_surface);
    // a release's ring: its level's colour, grey once obsolete
    let ring_of = {
        let (prod, proto, gone) = (prod, c(t.pdm.prototype), c(t.pdm.obsolete));
        move |r: &pdm_protocol::Revision| match (r.obsolete, r.level) {
            (true, _) => gone,
            (_, Level::Production) => prod,
            (_, Level::Prototype) => proto,
        }
    };
    let graph = g.clone();
    let painter = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let ox = f32::from(b.origin.x);
            let oy = f32::from(b.origin.y);
            let mut tops = Vec::with_capacity(heights.len());
            let mut y = 0.0;
            for h in &heights {
                tops.push(y);
                y += h;
            }
            // a dot level with its row's text: a release's with its first line
            let cy = |r: usize| {
                oy + tops[r]
                    + if heights[r] == RELEASE_H {
                        12.5
                    } else {
                        heights[r] / 2.
                    }
            };
            let x = |l: usize| ox + lane_x(l);
            let col_of = |l: usize| lane_cols[l % lane_cols.len()];
            for e in &graph.edges {
                match *e {
                    Edge::Straight {
                        lane,
                        a,
                        b: bb,
                        dashed,
                    } => {
                        let mut pb = PathBuilder::stroke(px(1.4));
                        if dashed {
                            pb = pb.dash_array(&[px(2.5), px(2.5)]);
                        }
                        pb.move_to(point(px(x(lane)), px(cy(a))));
                        pb.line_to(point(px(x(lane)), px(cy(bb))));
                        if let Ok(p) = pb.build() {
                            window.paint_path(p, col_of(lane));
                        }
                    }
                    Edge::Fork {
                        from_row,
                        from_lane,
                        row,
                        lane,
                        dashed,
                    } => {
                        let (x0, y0) = (x(lane), cy(row));
                        let (x1, y1) = (x(from_lane), cy(from_row));
                        let mid = y1 - (ROW_H * 0.5).min((y1 - y0).abs() / 2.);
                        let mut pb = PathBuilder::stroke(px(1.4));
                        if dashed {
                            pb = pb.dash_array(&[px(2.5), px(2.5)]);
                        }
                        pb.move_to(point(px(x0), px(y0)));
                        pb.line_to(point(px(x0), px(mid - ROW_H * 0.35)));
                        pb.cubic_bezier_to(
                            point(px(x1), px(y1)),
                            point(px(x0), px(mid)),
                            point(px(x1), px(mid)),
                        );
                        if let Ok(p) = pb.build() {
                            window.paint_path(p, col_of(lane));
                        }
                    }
                    // from the version merged up into the one that merged it,
                    // in the colour of the branch it came from
                    Edge::Merge {
                        from_row,
                        from_lane,
                        row,
                        lane,
                    } => {
                        let (x0, y0) = (x(from_lane), cy(from_row));
                        let (x1, y1) = (x(lane), cy(row));
                        let mid = y1 + (ROW_H * 0.5).min((y0 - y1).abs() / 2.);
                        let mut pb = PathBuilder::stroke(px(1.4));
                        pb.move_to(point(px(x0), px(y0)));
                        pb.line_to(point(px(x0), px((mid + ROW_H * 0.35).min(y0))));
                        pb.cubic_bezier_to(
                            point(px(x1), px(y1)),
                            point(px(x0), px(mid)),
                            point(px(x1), px(mid)),
                        );
                        if let Ok(p) = pb.build() {
                            window.paint_path(p, col_of(from_lane));
                        }
                    }
                    // the Releases view's line, in production green
                    Edge::Stream { a, b: bb } => {
                        let mut pb = PathBuilder::stroke(px(1.4));
                        pb.move_to(point(px(x(0)), px(cy(a))));
                        pb.line_to(point(px(x(0)), px(cy(bb))));
                        if let Ok(p) = pb.build() {
                            window.paint_path(p, prod);
                        }
                    }
                }
            }
            let circle = |window: &mut gpui::Window,
                          cx0: f32,
                          cy0: f32,
                          r: f32,
                          fill: Option<gpui::Hsla>,
                          ring: Option<(gpui::Hsla, f32, bool)>| {
                let at = |a: f32, rr: f32| point(px(cx0 + rr * a.cos()), px(cy0 + rr * a.sin()));
                if let Some(f) = fill {
                    let mut pb = PathBuilder::fill();
                    pb.move_to(at(0., r));
                    for k in 1..=24 {
                        pb.line_to(at(k as f32 / 24. * std::f32::consts::TAU, r));
                    }
                    pb.close();
                    if let Ok(p) = pb.build() {
                        window.paint_path(p, f);
                    }
                }
                if let Some((col, w, dashed)) = ring {
                    let mut pb = PathBuilder::stroke(px(w));
                    if dashed {
                        pb = pb.dash_array(&[px(1.6), px(1.6)]);
                    }
                    pb.move_to(at(0., r));
                    for k in 1..=32 {
                        pb.line_to(at(k as f32 / 32. * std::f32::consts::TAU, r));
                    }
                    if let Ok(p) = pb.build() {
                        window.paint_path(p, col);
                    }
                }
            };
            for (n, r) in graph.rows.iter().enumerate() {
                let (cx0, cy0) = (x(r.lane), cy(n));
                match &r.kind {
                    RowKind::Work { .. } => circle(
                        window,
                        cx0,
                        cy0,
                        3.8,
                        None,
                        Some((col_of(r.lane), 1.2, true)),
                    ),
                    // released: its dot ringed in its release's colour
                    RowKind::Version { revision: rev, .. } => {
                        circle(window, cx0, cy0, 2.6, Some(col_of(r.lane)), None);
                        if let Some(rv) = rev {
                            circle(window, cx0, cy0, 5.0, None, Some((ring_of(rv), 1.4, false)));
                        }
                    }
                    RowKind::Fold { .. } | RowKind::Early { .. } => {
                        circle(window, cx0, cy0, 1.6, Some(line), None)
                    }
                    // the ring on the line, the dot its version's branch's
                    RowKind::Release {
                        revision: rv,
                        of_lane,
                        ..
                    } => {
                        circle(
                            window,
                            cx0,
                            cy0,
                            5.0,
                            Some(surface),
                            Some((ring_of(rv), 1.4, false)),
                        );
                        circle(window, cx0, cy0, 2.6, Some(col_of(*of_lane)), None);
                    }
                }
                // what is open here: a ring round its dot, as its row's
                // eye says
                if open_rows[n] {
                    circle(
                        window,
                        cx0,
                        cy0,
                        7.2,
                        None,
                        Some((col_of(r.lane), 1.3, false)),
                    );
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .bottom_0()
    .w(px(gutter));
    rows.child(painter).into_any_element()
}

/// "Open" beside a row of the versions graph that is open in a tab here,
/// in its branch's colour.
/// The version a compare is with, marked in the graph.
fn compared_label(t: &Theme) -> Div {
    div()
        .flex_none()
        .px(px(5.))
        .h(px(16.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(4.))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .text_size(px(10.5))
        .text_color(c(t.ui.text_muted))
        .child(words::COMPARED.text())
}

/// An eye beside a row of the versions graph that is open in a tab here, in
/// its branch's colour (an icon, not a word, so the release tags stand out);
/// its tooltip says so.
fn open_mark(t: &Theme, lane: cad_theme::Rgba, id: String) -> gpui::Stateful<Div> {
    // said in a word, not an eye alone: which row is open must be plain
    let theme = t.clone();
    div()
        .id(gpui::SharedString::from(id))
        .flex_none()
        .h(px(16.))
        .px(px(5.))
        .flex()
        .items_center()
        .gap(px(3.))
        .rounded(crate::kit::radius(4.))
        .border_1()
        .border_color(c(lane.with_alpha(0.5)))
        .child(ic("eye", 11., lane))
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(c(lane))
                .child(words::OPEN.text()),
        )
        .tooltip(move |_, cx| {
            crate::kit::Tooltip::view(words::OPEN_IN_A_TAB_HERE.text(), None, &theme, cx)
        })
}

/// The release a version shows: the one picked in the Releases view, else
/// its newest.
fn shown_revision<'a>(state: &AppState, v: &'a Version) -> Option<&'a pdm_protocol::Revision> {
    state
        .pdm
        .view
        .release
        .and_then(|r| v.revisions.iter().find(|x| x.release == r))
        .or_else(|| crate::pdm_releases::newest(v))
}

/// A version's message (`title` px), then "v3 · B ● Production · its
/// branch", then who made it and when (and who approved its release).
/// A row of work's picture, `size` across: the work here's own once a save
/// drew it (`pdm_marks::item_picture`), else the version it stands on,
/// `on`.
pub(crate) fn work_picture(
    state: &AppState,
    item: ItemId,
    branch: pdm_protocol::BranchId,
    on: &Version,
    size: f32,
) -> AnyElement {
    let s = state.pdm.summary(item);
    match s.filter(|s| state.pdm_work_here(s).is_some_and(|w| w.branch == branch)) {
        Some(s) => crate::pdm_marks::item_picture(state, s, size),
        None => crate::pdm_marks::version_picture(
            state,
            item,
            on.id,
            s.map_or(pdm_protocol::ItemKind::Part, |s| s.kind),
            size,
        ),
    }
}

pub(crate) fn version_heading(state: &AppState, item: ItemId, v: &Version, title: f32) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let d = p.details.get(&item);
    let rev = shown_revision(state, v);
    let branch_name = d
        .and_then(|d| d.item.as_ref())
        .and_then(|i| i.branches.iter().find(|b| b.id == v.branch))
        .map(|b| b.name.clone())
        .unwrap_or_default();
    let mut where_line = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(c(t.ui.text_muted));
    where_line = where_line.child(format!("v{}", v.number)).child(sep(t));
    if let Some(r) = rev {
        where_line = where_line
            .child(revision_pill(t, r, 11.))
            .child(state_mark(t, crate::pdm_view::level_state(r), 12.))
            .child(sep(t));
    }
    where_line = where_line.child(branch_name);
    let approvals = p
        .reviews
        .done
        .iter()
        .chain(p.reviews.submitted.iter())
        .find(|r| Some(r.id) == rev.map(|r| r.release))
        .map(|r| {
            r.approvals
                .iter()
                .map(|a| a.by.name.clone())
                .collect::<Vec<_>>()
                .join(cad_words::app::LIST_SEPARATOR.text())
        })
        .filter(|s| !s.is_empty());
    let by = format!(
        "{} · {}{}",
        v.created_by.name,
        crate::pdm_time::date(v.created_at),
        approvals
            .map(|a| words::approved_by_a(&a).to_string())
            .unwrap_or_default()
    );
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(title))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(if v.message.is_empty() {
                    format!("v{}", v.number)
                } else {
                    v.message.clone()
                }),
        )
        .child(where_line)
        .child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(by),
        )
}

/// A row of work picked: whose it is, its branch, that it
/// is not committed and the version it stands on, and since when it is
/// locked, as `version_heading` has a version.
pub(crate) fn work_heading(
    state: &AppState,
    item: ItemId,
    branch: pdm_protocol::BranchId,
    title: f32,
) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let d = p.details.get(&item);
    let b = d
        .and_then(|d| d.item.as_ref())
        .and_then(|i| i.branches.iter().find(|b| b.id == branch));
    let me = p.me_id();
    let now = crate::pdm_time::now_ms();
    let working = state.pdm_working_of(item).contains(&branch);
    let committed = d.is_some_and(|d| d.versions.iter().any(|v| v.branch == branch));
    let lock = b.and_then(|b| b.lock.as_ref());
    let mine = working || lock.is_some_and(|l| Some(l.user.id) == me);
    let words = match lock {
        _ if mine => words::YOUR_WORK.text().to_owned(),
        Some(l) => words::name_s_work(&l.user.name).to_string(),
        None => words::NOTHING_COMMITTED_YET.text().to_owned(),
    };
    // where it stands: its branch's latest, or (nothing on it yet) the
    // version it began at
    let stands = b.and_then(|b| d?.version(b.head)).map(|v| {
        if committed {
            words::on_v_number(&v.number).to_string()
        } else {
            words::started_from_v_number(&v.number).to_string()
        }
    });
    let mut where_line = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(c(t.ui.text_muted))
        .child(words::NOT_COMMITTED.text());
    if let Some(w) = stands {
        where_line = where_line.child(sep(t)).child(w);
    }
    if let Some(b) = b {
        where_line = where_line.child(sep(t)).child(b.name.clone());
    }
    let by = lock.map(|l| {
        words::locked_by_clone_since_now(
            &l.user.name,
            // the message's choice
            if Some(l.user.id) == me { "yes" } else { "no" },
            &(crate::pdm_time::when(l.taken_at, now)),
        )
        .to_string()
    });
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(title))
                .font_weight(FontWeight::SEMIBOLD)
                .italic()
                .text_color(c(t.ui.text_strong))
                .child(words),
        )
        .child(where_line)
        .children(by.map(|by| {
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(by)
        }))
}

/// What can be done with a row of work: the user's own opens (Opened when
/// it is open here, the click showing it); anyone else's, the version it
/// stands on.
pub(crate) fn work_actions(
    state_entity: &Entity<AppState>,
    state: &AppState,
    item: ItemId,
    branch: pdm_protocol::BranchId,
    primary: bool,
) -> Vec<AnyElement> {
    let t = &state.theme;
    let p = &state.pdm;
    let d = p.details.get(&item);
    let b = d
        .and_then(|d| d.item.as_ref())
        .and_then(|i| i.branches.iter().find(|b| b.id == branch));
    let kind = if primary { Btn::Primary } else { Btn::Outline };
    let mine = state.pdm_working_of(item).contains(&branch)
        || b.and_then(|b| b.lock.as_ref())
            .is_some_and(|l| Some(l.user.id) == p.me_id());
    if mine {
        let open = state.pdm_open_of(item, None).1.contains(&branch);
        return vec![
            btn(
                state_entity,
                t,
                "pdm-open-work",
                if open {
                    words::OPENED.text()
                } else {
                    words::OPEN.text()
                },
                Some("open"),
                kind,
                "pdm.open_branch_head",
                json!({ "item": item, "line": { "branch": branch } }),
            )
            .into_any_element(),
        ];
    }
    b.and_then(|b| d?.version(b.head))
        .map(|v| {
            btn(
                state_entity,
                t,
                "pdm-open-version",
                words::open_v_number(&v.number).to_string(),
                Some("open"),
                kind,
                "pdm.open_version",
                json!({ "item": item, "version": v.id }),
            )
            .into_any_element()
        })
        .into_iter()
        .collect()
}

/// What can be done with a version: Open it (`primary`: the main button),
/// compare it, branch from it, copy it, release it, make its release
/// obsolete.
pub(crate) fn version_actions(
    state_entity: &Entity<AppState>,
    state: &AppState,
    item: ItemId,
    v: &Version,
    primary: bool,
) -> Vec<AnyElement> {
    let t = &state.theme;
    let d = state.pdm.details.get(&item);
    let rev = shown_revision(state, v);
    let compares: Vec<(&'static str, String, Vec<pdm_protocol::VersionId>)> = {
        let before = d
            .zip(rev)
            .and_then(|(d, r)| crate::pdm_releases::before(&d.versions, r.release));
        let parent = v.parent.and_then(|id| d.and_then(|d| d.version(id)));
        match (before, parent) {
            (Some(b), parent) => {
                let mut out = vec![(
                    "pdm-compare-release",
                    words::compare_with_label(&b.revision.label).to_string(),
                    vec![b.version.id, v.id],
                )];
                out.extend(parent.map(|pv| {
                    (
                        "pdm-compare",
                        words::compare_with_v_number(&pv.number).to_string(),
                        vec![pv.id, v.id],
                    )
                }));
                out
            }
            (None, _) if d.is_some_and(|d| d.versions.len() > 1) => {
                // named, wherever its button is drawn
                let this = vec![v.id];
                vec![("pdm-compare", words::COMPARE.text().to_owned(), this)]
            }
            _ => vec![],
        }
    };
    // named by the user: it asks for the name
    let branch_from = match rev {
        Some(r) => words::new_branch_from_label(&r.label).to_string(),
        None => words::new_branch_from_v_number(&v.number).to_string(),
    };
    let mut out = vec![
        btn(
            state_entity,
            t,
            "pdm-open-version",
            words::open_v_number(&v.number).to_string(),
            Some("open"),
            if primary { Btn::Primary } else { Btn::Outline },
            "pdm.open_version",
            json!({ "item": item, "version": v.id }),
        )
        .into_any_element(),
    ];
    // what changed since the one before, or with any other; a release
    // offers the release before and the version it came from
    out.extend(compares.into_iter().map(|(id, label, versions)| {
        btn(
            state_entity,
            t,
            id,
            label,
            Some("compare"),
            Btn::Outline,
            "pdm.compare_versions",
            json!({ "item": item, "versions": versions }),
        )
        .into_any_element()
    }));
    out.push(
        btn_opens(
            state_entity,
            t,
            "pdm-branch-from",
            branch_from,
            Some("branch"),
            Btn::Outline,
            "pdm.branch",
            json!({ "item": item, "from": v.id }),
        )
        .into_any_element(),
    );
    out.push(
        btn(
            state_entity,
            t,
            "pdm-copy-as-new",
            words::COPY_AS_NEW_ITEM.text(),
            Some("copy"),
            Btn::Outline,
            "pdm.copy_as_new",
            json!({ "item": item, "version": v.id }),
        )
        .into_any_element(),
    );
    // released from its page too: a prototype on to production
    out.extend(
        crate::pdm_release::release_offer(&v.revisions).map(|(label, level)| {
            let mut a = json!({ "item": item, "version": v.id });
            if let Some(l) = level {
                a["level"] = json!(l.as_str());
            }
            btn(
                state_entity,
                t,
                "pdm-release-version",
                label,
                None,
                Btn::Outline,
                "pdm.release",
                a,
            )
            .into_any_element()
        }),
    );
    // its newest revision not obsolete yet: made obsolete, asking why
    out.extend(
        v.revisions
            .iter()
            .filter(|r| !r.obsolete)
            .max_by_key(|r| r.at)
            .map(|r| {
                btn(
                    state_entity,
                    t,
                    "pdm-make-obsolete",
                    words::make_label_obsolete(&r.label).to_string(),
                    Some("ban"),
                    Btn::Outline,
                    "pdm.make_obsolete",
                    json!({ "item": item, "revision": r.label, "level": r.level.as_str() }),
                )
                .into_any_element()
            }),
    );
    out
}

/// A version's properties, from its file (`note`: and why they cannot be
/// edited here).
pub(crate) fn version_properties(state: &AppState, v: &Version, note: bool) -> Div {
    let t = &state.theme;
    let prop = |k: &str, val: String| {
        div()
            .flex()
            .gap(px(10.))
            .h(px(22.))
            .items_center()
            .text_size(px(12.))
            .child(
                div()
                    .w(px(90.))
                    .flex_none()
                    .text_color(c(t.ui.text_faint))
                    .child(k.to_owned()),
            )
            .child(div().flex_1().min_w_0().text_color(c(t.ui.text)).child(val))
    };
    let m = &v.manifest;
    let mut props = div()
        .flex()
        .flex_col()
        .child(prop(words::TITLE.text(), m.title.clone()))
        .child(prop(
            words::PART_NUMBER.text(),
            pdm_protocol::number_shown(m.part_number.as_deref(), &m.configurations)
                .unwrap_or("—")
                .to_owned(),
        ));
    for (k, val) in &m.properties {
        let mut k = k.clone();
        if let Some(f) = k.get_mut(..1) {
            f.make_ascii_uppercase();
        }
        props = props.child(prop(&k, val.clone()));
    }
    if let Some(kg) = m.mass_kg {
        props = props.child(prop(
            words::MASS.text(),
            words::units_computed(
                state
                    .default_units()
                    .show(kg, cad_core::units::Quantity::Mass),
            )
            .to_string(),
        ));
    }
    props = props.child(prop(
        words::CREATED.text(),
        cad_words::app::clauses(&v.created_by.name, &crate::pdm_time::date(v.created_at))
            .to_string(),
    ));
    if note {
        props = props.child(
            div()
                .mt(px(6.))
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(words::EDIT_THEM_IN_THE_PART_WHILE.text()),
        );
    }
    props
}

/// Where an item is used, each row its user (`reveal`: a click shows it in
/// the PDM tab's list, else opens its page); and how many there are.
pub(crate) fn where_used(
    state_entity: &Entity<AppState>,
    state: &AppState,
    item: ItemId,
    reveal: bool,
) -> (Div, usize) {
    let t = &state.theme;
    let d = state.pdm.details.get(&item);
    let uses = d.map(|d| d.uses.clone()).unwrap_or_default();
    let mut used = div().flex().flex_col().gap(px(2.));
    if uses.is_empty() {
        used = used.child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(words::USED_NOWHERE_YET.text()),
        );
    }
    for u in &uses {
        let how = match u.reference.follows {
            Some(pdm_protocol::Follow::Main) => ("follow", words::FOLLOWS_MAIN.text().to_owned()),
            Some(pdm_protocol::Follow::Branch(_)) => {
                ("follow", words::FOLLOWS_A_BRANCH.text().to_owned())
            }
            None => {
                let label = d
                    .and_then(|d| d.version(u.reference.version))
                    .and_then(|x| x.revisions.iter().max_by_key(|r| r.at))
                    .map(|r| words::uses_label(&r.label).to_string())
                    .or_else(|| {
                        d.and_then(|d| d.version(u.reference.version))
                            .map(|x| words::uses_v_number(&x.number).to_string())
                    })
                    .unwrap_or_else(|| "pinned".into());
                ("pin", label)
            }
        };
        // which of its configurations: "80 mm ×2 · follows main"
        let how = match crate::pdm_refs::used_configurations(state, item, u) {
            Some(which) => (how.0, cad_words::app::clauses(&which, &(how.1)).to_string()),
            None => how,
        };
        let how = match crate::pdm_interfaces::used_words(u) {
            Some(which) => ("sketch", which),
            None => how,
        };
        let uid = u.item;
        used = used.child(
            div()
                .id(gpui::SharedString::from(format!("pdm-used-{}", u.branch.0)))
                .h(px(26.))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .text_size(px(12.))
                .hover(|x| x.bg(c(t.ui.bg_hover)))
                .child(ic(kind_icon(u.kind), 12., t.ui.text_faint))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text))
                        .child(u.title.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_muted))
                        .child(ic(how.0, 11., t.ui.text_faint))
                        .child(how.1),
                )
                .on_click(if reveal {
                    command(
                        state_entity,
                        "pdm.ui",
                        json!({ "what": "reveal", "item": uid }),
                    )
                } else {
                    command(state_entity, "pdm.open_item", json!({ "item": uid }))
                }),
        );
    }
    (used, uses.len())
}

/// The version selected on an item's page: its header and actions, its
/// properties, where it is used, its drawings, its release's files.
/// A version's page beside the graph; `work`, a row of work picked: its
/// picture, words and buttons over what `v`, the version it stands on,
/// holds.
fn version_details(
    state_entity: &Entity<AppState>,
    state: &AppState,
    item: ItemId,
    v: &Version,
    work: Option<pdm_protocol::BranchId>,
) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let s = p.summary(item);
    let project = s.map(|s| s.project);
    let crumbs = {
        let mut c0 = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(11.5))
            .text_color(c(t.ui.text_muted));
        if let Some(pid) = project {
            c0 = c0.child(
                div()
                    .id("pdm-crumb-project")
                    .cursor_pointer()
                    .hover(|x| x.text_color(c(t.ui.text)))
                    .child(p.project_name(pid))
                    .on_click(command(state_entity, "pdm.show", json!({ "project": pid }))),
            );
            // the first of its project's bookmarks holding it
            if let Some(b) = crate::pdm_browse::marks_of(&p.browse.bookmarks, item)
                .into_iter()
                .find(|b| b.project == pid)
            {
                c0 = c0.child(ic("chevron-right", 10., t.ui.text_faint)).child(
                    div()
                        .id("pdm-crumb-bookmark")
                        .cursor_pointer()
                        .hover(|x| x.text_color(c(t.ui.text)))
                        .child(b.name.clone())
                        .on_click(command(
                            state_entity,
                            "pdm.show",
                            json!({ "bookmark": b.id }),
                        )),
                );
            }
        }
        c0.child(ic("chevron-right", 10., t.ui.text_faint))
            .child(s.map(|s| s.title.clone()).unwrap_or_default())
            .child(ic("chevron-right", 10., t.ui.text_faint))
            .child(div().text_color(c(t.ui.text)).child(match work {
                Some(_) => words::NOT_COMMITTED.text().to_owned(),
                None => format!("v{}", v.number),
            }))
    };
    // the picture beside one column: the message the whole width, then
    // the buttons, wrapping when the island is narrow (beside the
    // buttons the message had a word's width)
    let header = div()
        .flex()
        .items_start()
        .gap(px(16.))
        .child(
            div()
                .size(px(128.))
                .flex_none()
                .rounded(crate::kit::radius(8.))
                .overflow_hidden()
                .bg(c(t.ui.bg_base))
                .border_1()
                .border_color(c(t.ui.border))
                .flex()
                .items_center()
                .justify_center()
                // this version's own picture, or the work's
                .child(match work {
                    Some(b) => work_picture(state, item, b, v, 126.),
                    None => crate::pdm_marks::version_picture(
                        state,
                        item,
                        v.id,
                        s.map_or(pdm_protocol::ItemKind::Part, |s| s.kind),
                        126.,
                    ),
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(match work {
                    Some(b) => work_heading(state, item, b, 17.),
                    None => version_heading(state, item, v, 17.),
                })
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .children(match work {
                            Some(b) => work_actions(state_entity, state, item, b, true),
                            None => version_actions(state_entity, state, item, v, true),
                        }),
                ),
        );
    let card = |title: &str, body: AnyElement, action: Option<AnyElement>| {
        div()
            .flex()
            .flex_col()
            .rounded(crate::kit::radius(8.))
            .border_1()
            .border_color(c(t.ui.border))
            .child(
                div()
                    .h(px(36.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(c(t.ui.border))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(title.to_owned()),
                    )
                    .children(action),
            )
            .child(div().p(px(12.)).child(body))
    };
    let props = version_properties(state, v, true);
    // a row of work's are the version it stands on's until it is committed
    let props_title = match work {
        Some(_) => words::properties_v_number(&v.number).to_string(),
        None => words::PROPERTIES.text().to_owned(),
    };
    // where used, and what it contains
    let (used, n_used) = where_used(state_entity, state, item, false);
    let contains = v.manifest.references.len();
    // a release's files: work is released by no one
    let files =
        crate::pdm_queue_views::files_card(state_entity, state, item, v).filter(|_| work.is_none());
    let body = div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(crumbs)
        .child(header)
        .child(
            div()
                .flex()
                .gap(px(14.))
                .items_start()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .child(card(&props_title, props.into_any_element(), None))
                        .children(files.map(|f| card(&f.0, f.1, None))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .child(card(
                            words::WHERE_USED.text(),
                            used.into_any_element(),
                            Some(
                                div()
                                    .text_size(px(11.))
                                    .text_color(c(t.ui.text_faint))
                                    .child(
                                        words::where_used_n_used_contains_contains(
                                            &contains, &n_used,
                                        )
                                        .to_string(),
                                    )
                                    .into_any_element(),
                            ),
                        )),
                ),
        );
    let (pane, scroll) = crate::controls::scroll_y("pdm-version");
    let pane = pane.size_full().p(px(20.)).child(body);
    div()
        .size_full()
        .child(crate::controls::with_thumb(pane, scroll, true, t))
}

// ------------------------------------------------------------ reviews

/// What waits for the user's approval, done by them, or submitted by
/// them.
fn reviews_page(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let r = &state.pdm.reviews;
    let tab = state.pdm.view.review_tab;
    let list: &[Release] = match tab {
        ReviewTab::Waiting => &r.waiting,
        ReviewTab::Done => &r.done,
        ReviewTab::Submitted => &r.submitted,
    };
    let st = state_entity.clone();
    let tabs = crate::controls::segmented(
        "pdm-review-tabs",
        t,
        crate::controls::Tone::Subtle,
        vec![
            crate::controls::Segment::new(
                ReviewTab::Waiting,
                words::waiting_count(&r.waiting.len()).to_string(),
            ),
            crate::controls::Segment::new(ReviewTab::Done, words::DONE_BY_ME.text()),
            crate::controls::Segment::new(ReviewTab::Submitted, words::SUBMITTED_BY_ME.text()),
        ],
        Some(&tab),
        move |v, _, cx| {
            st.update(cx, |s, cx| {
                s.run(
                    "pdm.ui",
                    json!({ "what": "review_tab", "value": match v {
                        ReviewTab::Waiting => "waiting",
                        ReviewTab::Done => "done",
                        ReviewTab::Submitted => "submitted",
                    } }),
                );
                cx.notify();
            })
        },
    );
    let sub = match (tab, r.waiting.len()) {
        (ReviewTab::Waiting, 0) => String::new(),
        (ReviewTab::Waiting, 1) => words::A_RELEASE_ASKS_FOR_YOUR_APPROVAL.text().to_owned(),
        (ReviewTab::Waiting, n) => words::n_releases_ask_for_your_approval(&n).to_string(),
        (ReviewTab::Done | ReviewTab::Submitted, _) => String::new(),
    };
    let mut cards = div().flex().flex_col().gap(px(12.)).max_w(px(980.));
    if list.is_empty() {
        cards = cards.child(
            div()
                .text_size(px(12.5))
                .text_color(c(t.ui.text_faint))
                .child(words::NOTHING_HERE.text()),
        );
    }
    for rel in list {
        cards = cards.child(crate::pdm_release_views::review_card(
            state_entity,
            state,
            rel,
            tab == ReviewTab::Waiting,
        ));
    }
    let (pane, scroll) = crate::controls::scroll_y("pdm-reviews");
    let pane = pane.size_full().child(cards);
    let title = match tab {
        ReviewTab::Waiting => words::WAITING_FOR_MY_REVIEW.text(),
        ReviewTab::Done => words::DONE_BY_ME.text(),
        ReviewTab::Submitted => words::SUBMITTED_BY_ME.text(),
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(14.))
        .p(px(20.))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .child(header(t, title, sub))
                .child(tabs),
        )
        .children(offline_banner(state_entity, state).or_else(|| store_banner(state_entity, state)))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .child(crate::controls::with_thumb(pane, scroll, true, t)),
        )
}

/// Who: the avatar and name, as a review card says it.
pub(crate) fn person(t: &Theme, name: &str, words: String) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(avatar(t, name, 18.))
        .child(words)
}

/// "Pump Assembly → B": a release named by its top item and revision.
pub(crate) fn release_name(r: &Release) -> String {
    // the line used by no other line: the release's top
    let used: BTreeSet<ItemId> = r.uses.iter().map(|u| u.uses).collect();
    let top = r
        .lines
        .iter()
        .find(|l| !used.contains(&l.item))
        .or(r.lines.first());
    match top {
        Some(l) => format!("{} → {}", l.title, l.revision),
        None => words::A_RELEASE.text().into(),
    }
}

/// A release's level as words.
pub(crate) fn level_word(l: Level) -> &'static str {
    match l {
        Level::Production => words::PRODUCTION.text(),
        Level::Prototype => words::PROTOTYPE.text(),
    }
}
