//! The organisation's settings tab: its sidebar (Members, Approval and
//! revisions, the projects), the members table, the approval and
//! revision cards, a project's page with its overrides, and the Invite,
//! New Project and Add Member dialogs. Views only; the state and
//! commands are `pdm_admin`.

use crate::app_state::AppState;
use crate::kit::{c, command, ic};
use crate::pdm_admin::{AdminDialog, AdminPage, ProjectTab, org_role, overrides_count};
use crate::pdm_dialogs::Dialog;
use crate::pdm_marks::{Btn, avatar, btn, btn_off, heading, input, level_color, mono};
use cad_theme::Theme;
use cad_words::ui::pdm_admin_views as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use pdm_protocol::lifecycle::{Level, RevisionScheme, RevisionStyle};
use pdm_protocol::{ItemKind, ProjectId, Role};
use serde_json::{Value, json};

pub fn render(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let a = &state.pdm.admin;
    let content = if !state.pdm.org_admin() {
        empty(t, words::ONLY_AN_ADMIN_SEES_THE_ORGANISATIONS.text())
    } else {
        match a.page {
            AdminPage::Members => members_page(state_entity, state),
            AdminPage::Approval => approval_page(state_entity, state, None),
            AdminPage::Devices => devices_page(state_entity, state),
            AdminPage::Server => server_page(state_entity, state),
            AdminPage::Project(p) => project_page(state_entity, state, p),
        }
    };
    let (pane, scroll) = crate::controls::scroll_y("admin-content");
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .gap(crate::kit::gap(6.))
        // its edge drags the left pane's width, as the PDM tab's
        // sidebar's does
        .child(
            div()
                .relative()
                .flex_none()
                .flex()
                .child(sidebar(state_entity, state))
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
                .child(crate::controls::with_thumb(
                    pane.size_full().child(content),
                    scroll,
                    true,
                    t,
                )),
        )
        .into_any_element()
}

fn empty(t: &Theme, text: &str) -> AnyElement {
    div()
        .p(px(24.))
        .text_size(px(12.5))
        .text_color(c(t.ui.text_faint))
        .child(text.to_owned())
        .into_any_element()
}

/// Initials in a square: the organisation's mark.
fn org_mark(t: &Theme, name: &str) -> Div {
    let initials: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    div()
        .size(px(30.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.bg_selected))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.text_strong))
        .child(initials)
}

fn sidebar(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let a = &p.admin;
    let org = p
        .org_name()
        .unwrap_or(words::THE_ORGANISATION.text())
        .to_owned();
    let row = |id: String,
               icon: &'static str,
               label: String,
               meta: Option<String>,
               on: bool,
               args: Value| {
        let mut r = div()
            .id(gpui::SharedString::from(id))
            .h(crate::kit::dense(28.))
            .px(crate::kit::dense(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(crate::kit::radius(6.))
            .text_size(px(13.))
            .text_color(c(if on { t.ui.text_strong } else { t.ui.text }))
            .cursor_pointer()
            .child(ic(icon, 14., if on { t.ui.text } else { t.ui.text_muted }))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .children(meta.map(|m| {
                div()
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_faint))
                    .child(m)
            }))
            .on_click(command(state_entity, "pdm.ui", args));
        r = if on {
            r.bg(c(t.ui.bg_selected)).font_weight(FontWeight::SEMIBOLD)
        } else {
            r.hover(|s| s.bg(c(t.ui.bg_hover)))
        };
        r
    };
    let count = a.members.as_ref().map(|m| m.len().to_string());
    let mut col = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(1.))
        .p(crate::kit::dense(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(6.))
                .py(px(8.))
                .child(org_mark(t, &org))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(org.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(t.ui.text_faint))
                                .child(if p.org_admin() {
                                    words::ORGANISATION_YOU_ARE_AN_ADMIN.text()
                                } else {
                                    words::ORGANISATION.text()
                                }),
                        ),
                ),
        )
        .child(
            div()
                .mt(px(10.))
                .mb(px(4.))
                .px(px(10.))
                .child(heading(t, words::ORGANISATION.text())),
        )
        .child(row(
            "admin-members".into(),
            "users",
            words::MEMBERS.text().into(),
            count,
            a.page == AdminPage::Members,
            json!({ "what": "admin_page", "page": "members" }),
        ))
        .child(row(
            "admin-approval".into(),
            "check-circle",
            words::APPROVAL_AND_REVISIONS.text().into(),
            None,
            a.page == AdminPage::Approval,
            json!({ "what": "admin_page", "page": "approval" }),
        ))
        .child(row(
            "admin-devices".into(),
            "devices",
            words::DEVICES.text().into(),
            a.members.as_ref().map(|m| {
                m.iter()
                    .map(|x| x.computers.len())
                    .sum::<usize>()
                    .to_string()
            }),
            a.page == AdminPage::Devices,
            json!({ "what": "admin_page", "page": "devices" }),
        ))
        .child(row(
            "admin-server".into(),
            "server",
            words::SERVER.text().into(),
            None,
            a.page == AdminPage::Server,
            json!({ "what": "admin_page", "page": "server" }),
        ))
        .child(crate::pdm_tab::projects_heading(
            state_entity,
            state,
            "admin-new-project",
            json!({}),
        ));
    for proj in &p.projects {
        let n = a
            .projects
            .get(&proj.id)
            .and_then(|v| v.overrides.as_ref())
            .map(overrides_count)
            .unwrap_or(0);
        col = col.child(row(
            format!("admin-project-{}", proj.id.0),
            "folder",
            proj.name.clone(),
            (n > 0).then(|| words::overrides_n(&n).to_string()),
            a.page == AdminPage::Project(proj.id),
            json!({ "what": "admin_page", "page": "project", "project": proj.id }),
        ));
    }
    let (pane, scroll) = crate::controls::scroll_y("admin-sidebar");
    div()
        .w(px(state.settings.left_pane))
        .flex_none()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_surface))
        .overflow_hidden()
        .child(crate::controls::with_thumb(
            pane.size_full().child(col),
            scroll,
            true,
            t,
        ))
}

fn title(t: &Theme, text: String, sub: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(text),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(sub),
        )
}

pub(crate) fn role_word(r: Role) -> &'static str {
    match r {
        Role::Viewer => words::VIEWER.text(),
        Role::Editor => words::EDITOR.text(),
        Role::Approver => words::APPROVER.text(),
        Role::Admin => words::ADMIN.text(),
    }
}

/// A drop-down's face that opens a menu with arguments of its own.
fn menu_face(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: String,
    text: String,
    width: f32,
    args: Value,
) -> impl IntoElement {
    let st = state_entity.clone();
    div()
        .id(gpui::SharedString::from(id))
        .w(px(width))
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(8.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border))
        .bg(c(t.ui.bg_base))
        .text_size(px(12.))
        .text_color(c(t.ui.text))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(div().flex_1().min_w_0().truncate().child(text))
        .child(ic("chevron-down", 12., t.ui.text_muted))
        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            let mut a = args.clone();
            if let Some(m) = a.as_object_mut() {
                m.insert("what".into(), json!("menu"));
                m.insert(
                    "at".into(),
                    json!([f32::from(ev.position.x), f32::from(ev.position.y)]),
                );
            }
            st.update(cx, |s, cx| {
                s.run("pdm.ui", a);
                cx.notify();
            })
        })
}

/// When someone was last heard from, as the table says it.
fn seen(at: Option<i64>, now: i64) -> String {
    match at {
        None => words::NEVER_INVITED.text().into(),
        Some(ms) if now - ms < 3 * 60_000 => words::NOW.text().into(),
        Some(ms) => words::seen_when(&crate::pdm_time::when(ms, now)).to_string(),
    }
}

/// A column's head, sentence case.
fn header_cell(t: &Theme, text: &str, w: Option<f32>) -> Div {
    let d = heading(t, text);
    match w {
        Some(w) => d.w(px(w)).flex_none(),
        None => d.flex_1().min_w_0(),
    }
}

fn members_page(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let p = &state.pdm;
    let a = &p.admin;
    let org = p
        .org_name()
        .unwrap_or(words::THE_ORGANISATION_2.text())
        .to_owned();
    let Some(members) = &a.members else {
        return empty(t, words::LOADING.text());
    };
    let q = p.view.text("admin.search").trim().to_lowercase();
    let shown: Vec<_> = members
        .iter()
        .filter(|m| {
            q.is_empty()
                || m.user.name.to_lowercase().contains(&q)
                || m.user.email.to_lowercase().contains(&q)
        })
        .collect();
    let now = crate::pdm_time::now_ms();
    let all = p.projects.len();
    let mut table = div().flex().flex_col().child(
        div()
            .h(px(30.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(c(t.ui.border))
            .child(header_cell(t, words::NAME.text(), Some(230.)))
            .child(header_cell(t, words::EMAIL.text(), Some(230.)))
            .child(header_cell(t, words::ROLE.text(), Some(130.)))
            .child(header_cell(t, words::PROJECTS.text(), None))
            .child(header_cell(t, words::LAST_SEEN.text(), Some(110.)))
            .child(div().w(px(24.)).flex_none()),
    );
    for m in shown {
        let role = org_role(m);
        let projects = if m.user.admin || (all > 0 && m.projects.len() == all) {
            words::ALL_PROJECTS.text().to_owned()
        } else if m.projects.is_empty() {
            words::NO_PROJECT_YET.text().to_owned()
        } else {
            m.projects
                .iter()
                .map(|x| p.project_name(x.project))
                .collect::<Vec<_>>()
                .join(cad_words::app::LIST_SEPARATOR.text())
        };
        let uid = m.user.id;
        let row = div()
            .id(gpui::SharedString::from(format!("admin-member-{}", uid.0)))
            .h(px(40.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(c(t.ui.border))
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .child(
                div()
                    .w(px(230.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(avatar(t, &m.user.name, 24.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(c(t.ui.text_strong))
                            .child(m.user.name.clone()),
                    ),
            )
            .child(
                div()
                    .w(px(230.))
                    .flex_none()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(m.user.email.clone()),
            )
            .child(
                div().w(px(130.)).flex_none().child(menu_face(
                    state_entity,
                    t,
                    format!("admin-role-{}", uid.0),
                    role.map(role_word)
                        .unwrap_or(words::SEVERAL.text())
                        .to_owned(),
                    112.,
                    json!({ "which": "admin_role", "user": uid, "now": role.map(Role::as_str) }),
                )),
            )
            .child(
                div()
                    .id(gpui::SharedString::from(format!(
                        "admin-projects-{}",
                        uid.0
                    )))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .child(projects),
            )
            .child(
                div()
                    .w(px(110.))
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(c(if m.last_seen.is_none() {
                        t.ui.text_faint
                    } else {
                        t.ui.text_muted
                    }))
                    .child(seen(m.last_seen, now)),
            )
            // its menu adds the person to projects: none for an admin, who
            // is in every one, nor with no project yet (a "…" that opened
            // nothing)
            .child(div().w(px(24.)).flex_none().children(
                (!m.user.admin && !state.pdm.projects.is_empty()).then(|| {
                    menu_more(
                        state_entity,
                        t,
                        format!("admin-more-{}", uid.0),
                        json!({ "which": "admin_projects", "user": uid }),
                    )
                }),
            ));
        table = table.child(row);
    }
    let n = members.len();
    let people = words::n_people_in_words(&n).to_string();
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .p(px(20.))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .child(title(
                    t,
                    words::MEMBERS.text().into(),
                    words::people_in_org_a_role_set(&org, &people).to_string(),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().w(px(220.)).child(input(
                            state_entity,
                            state,
                            "admin.search",
                            words::SEARCH_MEMBERS.text(),
                            Some("search"),
                            1,
                        )))
                        .child(btn(
                            state_entity,
                            t,
                            "admin-invite",
                            words::INVITE.text(),
                            Some("plus"),
                            Btn::Primary,
                            "pdm.invite",
                            json!({}),
                        )),
                ),
        )
        .child(table)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text))
                        .child(words::ROLES.text()),
                )
                .child(roles_legend(t)),
        )
        .into_any_element()
}

/// The Server page: the server's card, led by where it runs (its figure, On this computer or In the
/// cloud, Running), then its address, version and files; for the local Imbrex server, a Warning
/// Zone with Stop Server… and Delete Server…. Not built and not drawn: Update Now and backups, Open
/// in DigitalOcean and Use a Domain….
fn server_page(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    use crate::pdm_state::Link;
    use crate::pdm_ways::Host;
    use crate::pdm_ways_views::{
        Card, Cell, cell_words, chip, icon_button, server_card, warning_zone,
    };
    let t = &state.theme;
    let p = &state.pdm;
    let st = &state.settings.pdm;
    let host = state.pdm_host();
    let url = crate::pdm_state::server_url(&st.server);
    let address = url
        .split("://")
        .nth(1)
        .unwrap_or(&url)
        .trim_end_matches('/')
        .to_owned();
    let copied = state.just_copied("server-address");
    let running = matches!(p.link, Link::Online);
    let files = if p.served() {
        words::ON_THE_SERVER.text().to_owned()
    } else {
        p.hello
            .as_ref()
            .map(|h| h.store_location.trim().to_owned())
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| words::A_FOLDER_EACH_COMPUTER_REACHES.text().to_owned())
    };
    let card = server_card(
        t,
        Card {
            host,
            org: p.org_name().unwrap_or_default().to_owned(),
            sub: match host {
                Host::Local => words::ONLY_REACHABLE_WHILE_THIS_COMPUTER_IS.text().into(),
                Host::Network => words::ONLY_REACHABLE_WHILE_THE_COMPUTER_IT.text().into(),
                Host::Cloud => String::new(),
            },
            sub_mono: false,
            chip: running.then(|| {
                chip(words::RUNNING.text(), t.ui.success, t.ui.success_bg).into_any_element()
            }),
            right: None,
            cells: vec![
                Cell {
                    name: words::ADDRESS.text().into(),
                    value: div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().min_w_0().truncate().child(mono(
                            t,
                            address.clone(),
                            13.,
                            t.ui.text_strong,
                        )))
                        .child(icon_button(
                            state_entity,
                            t,
                            "admin-server-copy",
                            if copied { "check" } else { "copy" },
                            words::COPY_SERVER_ADDRESS.text(),
                            (
                                "edit.copy_value",
                                json!({ "text": address, "key": "server-address" }),
                            ),
                        ))
                        .into_any_element(),
                    line: None,
                },
                Cell {
                    name: words::VERSION.text().into(),
                    value: cell_words(
                        t,
                        p.server_said.as_ref().map_or_else(
                            || words::NOT_KNOWN_YET.text().to_owned(),
                            |(v, _)| format!("{} {}", cad_brand::PDM, crate::pdm_version::shown(v)),
                        ),
                    ),
                    line: p.server_standing().map(|s| s.said().text().to_owned()),
                },
                // the container engine a local server runs in, else where its
                // files are
                if state.pdm_local_in_use() && !st.local_engine.trim().is_empty() {
                    Cell {
                        name: words::RUNS_IN.text().into(),
                        value: cell_words(t, st.local_engine.clone()),
                        line: None,
                    }
                } else {
                    Cell {
                        name: words::FILES.text().into(),
                        value: cell_words(t, files),
                        line: None,
                    }
                },
            ],
            line: None,
            dim: !running,
            big: true,
        },
    );
    let mut page = div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(16.))
        .p(px(20.))
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::SERVER.text()),
        )
        .children(
            crate::pdm_settings_view::update_banner(state_entity, state)
                .map(|b| div().max_w(px(860.)).child(b)),
        )
        .child(div().max_w(px(860.)).child(card))
        .children(duplicates(state_entity, state));
    // the local Imbrex server, the one Set Up on This Computer made: it can
    // be stopped and deleted from here
    if state.pdm_local_in_use() {
        let stopped = words::SYNC_IS_DISABLED_FOR_EVERYONE_UNTIL.text();
        page = page.child(div().mt_auto().max_w(px(860.)).child(warning_zone(
            t,
            vec![
                    (
                        words::STOP_THE_SERVER.text(),
                        stopped,
                        btn(
                            state_entity,
                            t,
                            "admin-stop-server",
                            words::STOP_SERVER.text(),
                            None,
                            Btn::Danger,
                            "pdm.stop_local",
                            json!({}),
                        )
                        .into_any_element(),
                    ),
                    (
                        words::DELETE_THE_SERVER.text(),
                        words::DELETES_EVERY_FILE_AND_VERSION_FOR.text(),
                        btn(
                            state_entity,
                            t,
                            "admin-delete-server",
                            words::DELETE_SERVER.text(),
                            None,
                            Btn::Danger,
                            "pdm.delete_local",
                            json!({}),
                        )
                        .into_any_element(),
                    ),
                ],
        )));
    }
    // one this computer set up in the cloud
    if let Some(s) = state.cloud_server_in_use() {
        page = page.child(div().mt_auto().max_w(px(860.)).child(warning_zone(
            t,
            vec![(
                words::DELETE_THE_SERVER.text(),
                words::DELETES_EVERY_FILE_AND_VERSION_FOR.text(),
                btn(
                    state_entity,
                    t,
                    "admin-delete-cloud-server",
                    words::DELETE_SERVER.text(),
                    None,
                    Btn::Danger,
                    "pdm.cloud_delete",
                    json!({ "server": s.address }),
                )
                .into_any_element(),
            )],
        )));
    }
    page.into_any_element()
}

/// The part numbers several items hold, for an Admin: each
/// number with the items holding it, a click opening one. Said only once
/// read, and only when there is one.
fn duplicates(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let list = state.pdm.admin.duplicates.as_ref()?;
    if list.is_empty() {
        return None;
    }
    let mut rows = div().flex().flex_col();
    for (i, d) in list.iter().enumerate() {
        let mut holders = div().flex().flex_wrap().gap(px(6.)).flex_1().min_w_0();
        for (k, h) in d.holders.iter().enumerate() {
            holders = holders.child(
                div()
                    .id(gpui::SharedString::from(format!("admin-dup-{i}-{k}")))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .px(px(8.))
                    .h(px(24.))
                    .rounded(crate::kit::radius(6.))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .bg(c(t.ui.bg_base))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .child(crate::pdm_release::holder_said(h).to_string())
                    .children(h.released.then(|| {
                        div()
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_muted))
                            .child(words::RELEASED.text())
                    }))
                    .on_click(command(
                        state_entity,
                        "pdm.open_item",
                        json!({ "item": h.item }),
                    )),
            );
        }
        rows = rows.child(
            div()
                .flex()
                .items_start()
                .gap(px(12.))
                .py(px(10.))
                .when(i > 0, |r| r.border_t_1().border_color(c(t.ui.border)))
                .child(
                    div()
                        .w(px(160.))
                        .flex_none()
                        .pt(px(3.))
                        .truncate()
                        .child(mono(t, d.number.clone(), 13., t.ui.text_strong)),
                )
                .child(holders),
        );
    }
    let n = list.len();
    Some(
        div()
            .max_w(px(860.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(16.))
            .rounded(crate::kit::radius(10.))
            .bg(c(t.ui.bg_surface))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(ic("warn", 14., t.ui.warning))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(words::count_part_numbers_are_used_by(n).to_string()),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(words::GIVE_EACH_ITEM_ITS_OWN_PART.text()),
            )
            .child(rows)
            .into_any_element(),
    )
}

/// How a device stands with the server: it works with it, it must be
/// updated, or it never said (an app before).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stands {
    UpToDate,
    MustUpdate,
    Unknown,
}

fn stands(comp: &pdm_protocol::Computer, protocol: u32) -> Stands {
    if comp.speaks.is_empty() {
        Stands::Unknown
    } else if comp.speaks.contains(&protocol) {
        Stands::UpToDate
    } else {
        Stands::MustUpdate
    }
}

/// Devices: everyone on the server, people first, the devices each
/// uses under them, each device's Volastra and Imbrex Link, and
/// Volastra must be updated where it must.
fn devices_page(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let p = &state.pdm;
    let a = &p.admin;
    let head = div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::DEVICES.text()),
        )
        .child(
            div()
                .text_size(px(12.5))
                .text_color(c(t.ui.text_muted))
                .child(words::EACH_MEMBERS_DEVICES.text()),
        );
    let Some(members) = &a.members else {
        return div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .p(px(20.))
            .child(head)
            .child(empty(t, words::LOADING.text()))
            .into_any_element();
    };
    let protocol = p
        .server_said
        .as_ref()
        .map_or(pdm_protocol::PROTOCOL, |(_, n)| *n);
    let now = crate::pdm_time::now_ms();
    let devices: usize = members.iter().map(|m| m.computers.len()).sum();
    let must: usize = members
        .iter()
        .flat_map(|m| &m.computers)
        .filter(|c| stands(c, protocol) == Stands::MustUpdate)
        .count();
    let count_chip = |text: String, fg, bg| {
        div()
            .h(px(22.))
            .px(px(9.))
            .flex()
            .items_center()
            .rounded(px(11.))
            .bg(c(bg))
            .text_size(px(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(fg))
            .child(text)
    };
    let mut chips = div()
        .flex()
        .gap(px(8.))
        .child(count_chip(
            words::n_people(members.len()).to_string(),
            t.ui.text_muted,
            t.ui.bg_hover,
        ))
        .child(count_chip(
            words::n_devices(devices).to_string(),
            t.ui.text_muted,
            t.ui.bg_hover,
        ));
    if must > 0 {
        chips = chips.child(count_chip(
            words::must_volastra_must_be_updated(&must).to_string(),
            t.ui.warning,
            t.ui.warning_bg,
        ));
    }
    // the columns' widths: Person, Devices, Volastra, Imbrex Link, Last seen
    const W: [f32; 5] = [300., 192., 108., 118., 128.];
    let cell = |w: f32, text: String, col, strong: bool| {
        div()
            .w(px(w))
            .flex_none()
            .min_w_0()
            .truncate()
            .text_size(px(12.5))
            .when(strong, |d| d.font_weight(FontWeight::MEDIUM))
            .text_color(c(col))
            .child(text)
    };
    let status = |s: Stands| -> AnyElement {
        match s {
            Stands::UpToDate => div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .text_color(c(t.ui.success))
                .child(ic("check", 13., t.ui.success))
                .child(words::UP_TO_DATE.text())
                .into_any_element(),
            Stands::MustUpdate => div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.warning))
                .child(ic("warn", 13., t.ui.warning))
                .child(words::VOLASTRA_MUST_BE_UPDATED.text().to_owned())
                .into_any_element(),
            Stands::Unknown => div().into_any_element(),
        }
    };
    let app_of = |comp: &pdm_protocol::Computer| {
        comp.app_version.as_deref().map_or_else(
            || words::UNKNOWN.text().to_owned(),
            crate::pdm_version::shown,
        )
    };
    let link_of = |comp: &pdm_protocol::Computer| {
        comp.link_version.as_deref().map_or_else(
            || words::UNKNOWN.text().to_owned(),
            crate::pdm_version::shown,
        )
    };
    let mut table = div().flex().flex_col().child(
        div()
            .h(px(30.))
            .pl(px(36.))
            .pr(px(10.))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(c(t.ui.border))
            .child(header_cell(t, words::PERSON.text(), Some(W[0])))
            .child(header_cell(t, words::DEVICES.text(), Some(W[1])))
            .child(header_cell(t, cad_brand::APP, Some(W[2])))
            .child(header_cell(t, cad_brand::LINK, Some(W[3])))
            .child(header_cell(t, words::LAST_SEEN.text(), Some(W[4])))
            .child(header_cell(t, "", None)),
    );
    // whoever must update first, then by who was seen last; the invited last
    let mut people: Vec<&pdm_protocol::OrgMember> = members.iter().collect();
    let newest = |m: &pdm_protocol::OrgMember| m.computers.iter().map(|c| c.last_seen).max();
    people.sort_by_key(|m| {
        let must = m
            .computers
            .iter()
            .any(|c| stands(c, protocol) == Stands::MustUpdate);
        (!must, std::cmp::Reverse(newest(m)))
    });
    for m in people {
        let role = org_role(m).map_or("", role_word);
        let mut comps: Vec<&pdm_protocol::Computer> = m.computers.iter().collect();
        comps.sort_by_key(|c| std::cmp::Reverse(c.last_seen));
        let worst = if comps
            .iter()
            .any(|c| stands(c, protocol) == Stands::MustUpdate)
        {
            Stands::MustUpdate
        } else if comps
            .iter()
            .any(|c| stands(c, protocol) == Stands::UpToDate)
        {
            Stands::UpToDate
        } else {
            Stands::Unknown
        };
        let open = a.devices_open.contains(&m.user.id);
        let several = comps.len() > 1;
        let person = div()
            .w(px(W[0]))
            .flex_none()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(avatar(t, &m.user.name, 26.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(m.user.name.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(role),
            );
        // the person's row: their one device, or how many with the newest
        let first = comps.first();
        let (devices_word, app, link, seen_word) = match (first, several) {
            (None, _) => (
                if m.last_seen.is_none() {
                    words::INVITED_NOT_JOINED.text().to_owned()
                } else {
                    words::SIGNED_OUT.text().to_owned()
                },
                String::new(),
                String::new(),
                String::new(),
            ),
            (Some(comp), false) => (
                comp.device.name.clone(),
                app_of(comp),
                link_of(comp),
                seen(Some(comp.last_seen), now),
            ),
            (Some(comp), true) => (
                words::count_devices(&comps.len()).to_string(),
                app_of(comp),
                link_of(comp),
                seen(Some(comp.last_seen), now),
            ),
        };
        let toggle = several.then(|| {
            div()
                .id(gpui::SharedString::from(format!(
                    "devices-open-{}",
                    m.user.id.0
                )))
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(4.))
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic(
                    if open {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    13.,
                    t.ui.text_muted,
                ))
                .on_click(command(
                    state_entity,
                    "pdm.ui",
                    json!({ "what": "admin_devices", "user": m.user.id }),
                ))
        });
        let must_row = worst == Stands::MustUpdate;
        let mut row = div()
            .h(px(46.))
            .pr(px(10.))
            .flex()
            .items_center()
            .rounded(crate::kit::radius(8.))
            .child(
                div()
                    .w(px(36.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .children(toggle),
            )
            .child(person)
            .child(cell(
                W[1],
                devices_word,
                if first.is_some() {
                    t.ui.text_strong
                } else {
                    t.ui.text_muted
                },
                false,
            ))
            .child(cell(W[2], app, t.ui.text_strong, true))
            .child(cell(W[3], link, t.ui.text_strong, true))
            .child(cell(W[4], seen_word, t.ui.text_muted, false))
            .child(div().flex_1().min_w_0().child(status(worst)));
        if must_row {
            row = row.bg(c(t.ui.warning_bg));
        }
        table = table.child(row);
        // each of several devices under them, once listed
        if several && open {
            for comp in comps {
                table = table.child(
                    div()
                        .h(px(30.))
                        .pr(px(10.))
                        .flex()
                        .items_center()
                        .child(div().w(px(36. + W[0])).flex_none())
                        .child(cell(W[1], comp.device.name.clone(), t.ui.text_muted, false))
                        .child(cell(W[2], app_of(comp), t.ui.text_muted, false))
                        .child(cell(W[3], link_of(comp), t.ui.text_muted, false))
                        .child(cell(
                            W[4],
                            seen(Some(comp.last_seen), now),
                            t.ui.text_muted,
                            false,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(match stands(comp, protocol) {
                                    Stands::MustUpdate => status(Stands::MustUpdate),
                                    _ => div().into_any_element(),
                                }),
                        ),
                );
            }
        }
    }
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .p(px(20.))
        .child(head)
        .child(chips)
        .child(table)
        .into_any_element()
}

fn roles_legend(t: &Theme) -> Div {
    let b = |w: &str| {
        div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(t.ui.text))
            .child(w.to_owned())
    };
    div()
        .flex()
        .flex_wrap()
        .gap(px(4.))
        .child(b(words::VIEWER.text()))
        .child(words::OPENS_AND_LOOKS.text())
        .child(b(words::EDITOR.text()))
        .child(words::ALSO_TAKES_LOCKS_COMMITS_BRANCHES_AND.text())
        .child(b(words::APPROVER.text()))
        .child(words::ALSO_APPROVES_REVIEWS.text())
        .child(b(words::ADMIN.text()))
        .child(words::ALSO_RUNS_THE_ORGANISATION_AND_ITS.text())
}

/// The row's "…": its menu.
fn menu_more(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: String,
    args: Value,
) -> impl IntoElement {
    let st = state_entity.clone();
    div()
        .id(gpui::SharedString::from(id))
        .size(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(5.))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_selected)))
        .child(ic("more", 13., t.ui.text_faint))
        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            let mut a = args.clone();
            if let Some(m) = a.as_object_mut() {
                m.insert("what".into(), json!("menu"));
                m.insert(
                    "at".into(),
                    json!([f32::from(ev.position.x), f32::from(ev.position.y)]),
                );
            }
            st.update(cx, |s, cx| {
                s.run("pdm.ui", a);
                cx.notify();
            })
        })
}

// ------------------------------------------------------------ approval

fn level_chip(t: &Theme, level: Level) -> Div {
    let col = level_color(t, level);
    let bg = match level {
        Level::Prototype => t.pdm.prototype_bg,
        Level::Production => t.pdm.production_bg,
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .px(px(8.))
        .h(px(20.))
        .rounded(crate::kit::radius(10.))
        .bg(c(bg))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(col))
        .child(ic("seal", 11., col))
        .child(match level {
            Level::Prototype => words::PROTOTYPE.text(),
            Level::Production => words::PRODUCTION.text(),
        })
}

/// Where a project's card comes from: the organisation's, or its own with
/// Reset.
fn card_source(
    state_entity: &Entity<AppState>,
    state: &AppState,
    project: Option<ProjectId>,
    overridden: bool,
    reset: Value,
) -> Option<AnyElement> {
    let t = &state.theme;
    let p = project?;
    let org = state
        .pdm
        .org_name()
        .unwrap_or(words::THE_ORGANISATION_2.text())
        .to_owned();
    Some(if overridden {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(11.))
            .text_color(c(t.ui.accent))
            .child(ic("edit", 11., t.ui.accent))
            .child(words::overridden_in_p(&state.pdm.project_name(p)).to_string())
            .child(
                div()
                    .id(gpui::SharedString::from(format!("admin-reset-{reset}")))
                    .text_color(c(t.ui.text_muted))
                    .cursor_pointer()
                    .hover(|s| s.text_color(c(t.ui.text)))
                    .child(words::RESET.text())
                    .on_click(command(state_entity, "pdm.reset_override", reset)),
            )
            .into_any_element()
    } else {
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(px(11.))
            .text_color(c(t.ui.text_faint))
            .child(ic("link", 11., t.ui.text_faint))
            .child(words::from_org(&org).to_string())
            .into_any_element()
    })
}

fn card(t: &Theme, overridden: bool) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(12.))
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(if overridden {
            t.ui.border_focus
        } else {
            t.ui.border
        }))
}

fn field_row(t: &Theme, label: &str, sub: Option<&str>, right: AnyElement) -> Div {
    div()
        .min_h(px(30.))
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(c(t.ui.text))
                        .child(label.to_owned()),
                )
                .children(sub.map(|s| {
                    div()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(s.to_owned())
                })),
        )
        .child(right)
}

fn level_switch(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: String,
    on: bool,
    level: Level,
    what: &'static str,
) -> AnyElement {
    let st = state_entity.clone();
    crate::controls::switch(id, t, on, move |v, _, cx| {
        st.update(cx, |s, cx| {
            s.run(
                "pdm.set_level",
                json!({ "level": level.as_str(), "what": what, "value": v }),
            );
            cx.notify();
        })
    })
    .into_any_element()
}

fn approval_card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    project: Option<ProjectId>,
    level: Level,
) -> Option<Div> {
    let t = &state.theme;
    let a = &state.pdm.admin;
    let lc = a.shown()?;
    let ap = *lc.approval.get(level);
    let overridden = project
        .and_then(|p| a.projects.get(&p))
        .and_then(|v| v.overrides.as_ref())
        .is_some_and(|o| o.approval.get(level).is_some());
    let mut el = card(t, overridden)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(level_chip(t, level))
                .children(card_source(
                    state_entity,
                    state,
                    project,
                    overridden,
                    json!({ "level": level.as_str(), "what": "approval" }),
                )),
        )
        .child(field_row(
            t,
            words::NEEDS_APPROVAL.text(),
            Some(if ap.needed {
                words::RELEASED_ONCE_APPROVERS_APPROVE_THE_EXACT.text()
            } else {
                words::ANYONE_WHO_MAY_EDIT_CAN_RELEASE.text()
            }),
            level_switch(
                state_entity,
                t,
                format!("admin-needed-{}", level.as_str()),
                ap.needed,
                level,
                "needed",
            ),
        ));
    if ap.needed {
        el = el.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                // who approves (approvers, admins with them, or admins
                // only), then how many
                .child(words::APPROVED_BY.text())
                .child(menu_face(
                    state_entity,
                    t,
                    format!("admin-by-{}", level.as_str()),
                    if ap.by == pdm_protocol::Role::Admin {
                        words::ADMINS_ONLY
                    } else {
                        words::APPROVERS
                    }
                    .text().into(),
                    130.,
                    json!({ "which": "admin_approved_by", "level": level.as_str(), "now": ap.by.as_str() }),
                ))
                .child(words::AT_LEAST.text())
                .child(menu_face(
                    state_entity,
                    t,
                    format!("admin-approvers-{}", level.as_str()),
                    ap.approvers.to_string(),
                    52.,
                    json!({ "which": "admin_approvers", "level": level.as_str(), "now": ap.approvers }),
                )),
        );
    }
    Some(el)
}

fn style_word(s: RevisionStyle) -> &'static str {
    match s {
        RevisionStyle::Letters => "letters",
        RevisionStyle::Numbers => "numbers",
        RevisionStyle::Dotted => "dotted",
        RevisionStyle::FreeText => "free_text",
    }
}

/// A text field of a card, kept to what the scheme holds unless typed.
fn scheme_input(
    state_entity: &Entity<AppState>,
    state: &AppState,
    key: &'static str,
    now: String,
) -> AnyElement {
    let typing = state.pdm.view.typing(key);
    let shown = state.pdm.view.text(key).to_owned();
    let mut el = div()
        .w(px(110.))
        .child(input(state_entity, state, key, "", None, 1));
    if !typing && shown != now {
        // what the server holds, not a stale typed value
        el = div().w(px(110.)).child(
            div()
                .id(gpui::SharedString::from(format!("admin-value-{key}")))
                .h(crate::kit::dense(28.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(6.))
                .bg(c(state.theme.ui.bg_base))
                .border_1()
                .border_color(c(state.theme.ui.border))
                .text_size(px(12.5))
                .text_color(c(state.theme.ui.text))
                .cursor_text()
                .child(now.clone())
                .on_click(command(
                    state_entity,
                    "pdm.edit",
                    json!({ "key": key, "text": now }),
                )),
        );
    }
    el.into_any_element()
}

fn scheme_card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    project: Option<ProjectId>,
    level: Level,
) -> Option<Div> {
    let t = &state.theme;
    let a = &state.pdm.admin;
    let kind = a.kind();
    let lc = a.shown()?;
    let s: RevisionScheme = lc.schemes.get(level).get(kind).clone();
    let production = lc.schemes.production.get(kind).clone();
    let overridden = project
        .and_then(|p| a.projects.get(&p))
        .and_then(|v| v.overrides.as_ref())
        .is_some_and(|o| o.schemes.get(level).get(kind).is_some());
    let st = state_entity.clone();
    let lvl = level.as_str();
    let styles = crate::controls::segmented(
        format!("admin-style-{lvl}"),
        t,
        crate::controls::Tone::Subtle,
        vec![
            crate::controls::Segment::new(RevisionStyle::Letters, words::LETTERS.text()),
            crate::controls::Segment::new(RevisionStyle::Numbers, words::NUMBERS.text()),
            crate::controls::Segment::new(RevisionStyle::Dotted, words::DOTTED.text()),
            crate::controls::Segment::new(RevisionStyle::FreeText, words::FREE_TEXT.text()),
        ],
        Some(&s.style),
        move |v, _, cx| {
            st.update(cx, |s, cx| {
                s.run(
                    "pdm.set_level",
                    json!({ "level": lvl, "what": "style", "value": style_word(v) }),
                );
                cx.notify();
            })
        },
    );
    let key = |what: &str| crate::pdm_admin::scheme_key(level, what);
    // the typed fields, as Tab goes through them
    let fields = crate::pdm_admin::scheme_fields(level, &s);
    let mut el = card(t, overridden)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(level_chip(t, level))
                .children(card_source(
                    state_entity,
                    state,
                    project,
                    overridden,
                    json!({ "level": lvl, "what": "scheme", "kind": kind.as_str() }),
                )),
        )
        .child(styles);
    let start_now = s.start.clone().unwrap_or_else(|| match s.style {
        RevisionStyle::Letters => "A".into(),
        RevisionStyle::Numbers => "1".into(),
        RevisionStyle::Dotted => "1.0.0".into(),
        RevisionStyle::FreeText => String::new(),
    });
    match s.style {
        RevisionStyle::Letters => {
            if fields.contains(&"prefix") {
                el = el.child(field_row(
                    t,
                    words::PREFIX.text(),
                    None,
                    scheme_input(state_entity, state, key("prefix"), s.prefix.clone()),
                ));
            }
            let skip: Vec<String> = s.skip.iter().map(|c| c.to_string()).collect();
            el = el
                .child(field_row(
                    t,
                    words::LEAVE_OUT.text(),
                    None,
                    scheme_input(state_entity, state, key("skip"), skip.join(", ")),
                ))
                .child(field_row(
                    t,
                    words::AFTER_Z.text(),
                    None,
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(words::AA_AB.text())
                        .into_any_element(),
                ));
        }
        RevisionStyle::Numbers => {
            el = el
                .child(field_row(
                    t,
                    words::PREFIX.text(),
                    None,
                    scheme_input(state_entity, state, key("prefix"), s.prefix.clone()),
                ))
                .child(field_row(
                    t,
                    words::STARTS_AT.text(),
                    None,
                    scheme_input(state_entity, state, key("start"), start_now),
                ));
        }
        RevisionStyle::Dotted => {
            el = el
                .child(field_row(
                    t,
                    words::PARTS.text(),
                    None,
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child("major.minor.patch")
                        .into_any_element(),
                ))
                .child(field_row(
                    t,
                    words::STARTS_AT.text(),
                    None,
                    scheme_input(state_entity, state, key("start"), start_now),
                ))
                .child(field_row(
                    t,
                    words::A_RELEASE_RAISES.text(),
                    Some(words::PICKED_IN_THE_RELEASE_DIALOG_THIS.text()),
                    menu_face(
                        state_entity,
                        t,
                        format!("admin-raise-{lvl}"),
                        match s.raise {
                            pdm_protocol::lifecycle::Raise::Major => words::MAJOR.text(),
                            pdm_protocol::lifecycle::Raise::Minor => words::MINOR.text(),
                            pdm_protocol::lifecycle::Raise::Patch => words::PATCH.text(),
                        }
                        .into(),
                        110.,
                        json!({ "which": "admin_raise", "level": lvl, "now": format!("{:?}", s.raise).to_lowercase() }),
                    )
                    .into_any_element(),
                ));
        }
        RevisionStyle::FreeText => {
            el = el.child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(words::EACH_RELEASE_TYPES_ITS_REVISION_FREE.text()),
            );
        }
    }
    if level == Level::Prototype && s.style != RevisionStyle::FreeText {
        el = el.child(field_row(
            t,
            words::BEFORE_EACH_PRODUCTION_REVISION.text(),
            Some(match kind {
                ItemKind::Drawing => words::AS_A_P1_A_P2_BEFORE.text(),
                _ => words::AS_B_P1_B_P2_BEFORE.text(),
            }),
            level_switch(
                state_entity,
                t,
                format!("admin-before-{lvl}"),
                s.before_production,
                level,
                "before_production",
            ),
        ));
    }
    if s.style != RevisionStyle::FreeText {
        el = el.child(field_row(
            t,
            words::ONLY_GOES_UP.text(),
            Some(words::THE_SERVER_REFUSES_A_REVISION_LOWER.text()),
            level_switch(
                state_entity,
                t,
                format!("admin-up-{lvl}"),
                s.only_up,
                level,
                "only_up",
            ),
        ));
    }
    let next = crate::pdm_admin::preview(&s, level, Some(&production)).unwrap_or_default();
    el = el.child(
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .h(px(28.))
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.bg_base))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_faint))
                    .child(words::NEXT.text()),
            )
            .child(mono(t, next, 11.5, t.ui.text)),
    );
    Some(el)
}

/// A kind's production labels, short, for the kind's segment.
fn kind_hint(state: &AppState, kind: ItemKind) -> String {
    let Some(lc) = state.pdm.admin.shown() else {
        return String::new();
    };
    let s = lc.schemes.production.get(kind);
    match s.style {
        RevisionStyle::Letters => words::A_B_C.text().into(),
        RevisionStyle::Numbers => format!("{0}1, {0}2", s.prefix),
        RevisionStyle::Dotted => s.start.clone().unwrap_or_else(|| "1.0.0".into()),
        RevisionStyle::FreeText => "typed".into(),
    }
}

fn approval_page(
    state_entity: &Entity<AppState>,
    state: &AppState,
    project: Option<ProjectId>,
) -> AnyElement {
    let t = &state.theme;
    if state.pdm.admin.shown().is_none() {
        return empty(t, words::LOADING.text());
    }
    let kind = state.pdm.admin.kind();
    let st = state_entity.clone();
    let kinds = crate::controls::segmented(
        "admin-kind",
        t,
        crate::controls::Tone::Subtle,
        [
            (ItemKind::Part, words::PARTS.text()),
            (ItemKind::Assembly, words::ASSEMBLIES.text()),
            (ItemKind::Drawing, words::DRAWINGS.text()),
        ]
        .into_iter()
        .map(|(k, w)| crate::controls::Segment::new(k, format!("{w}  {}", kind_hint(state, k))))
        .collect(),
        Some(&kind),
        move |k, _, cx| {
            st.update(cx, |s, cx| {
                s.run(
                    "pdm.ui",
                    json!({ "what": "admin_kind", "value": k.as_str() }),
                );
                cx.notify();
            })
        },
    );
    let section = |head: &str, sub: &str| {
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(head.to_owned()),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(sub.to_owned()),
            )
    };
    let mut col = div().flex().flex_col().gap(px(14.)).p(px(20.));
    if project.is_none() {
        col = col.child(title(
            t,
            words::APPROVAL_AND_REVISIONS.text().into(),
            words::DEFAULTS_FOR_EVERY_PROJECT.text().into(),
        ));
    }
    col.child(
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(8.))
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.bg_base))
            .text_size(px(11.5))
            .text_color(c(t.ui.text_muted))
            .child(ic("info", 12., t.ui.text_faint))
            .child(words::DRAFT_IN_REVIEW_RELEASED_OBSOLETE_A.text()),
    )
    .child(section(
        words::APPROVAL.text(),
        words::PER_LEVEL_FOR_EVERYTHING_A_RELEASE.text(),
    ))
    .child(
        div()
            .flex()
            .gap(px(12.))
            .children(approval_card(
                state_entity,
                state,
                project,
                Level::Prototype,
            ))
            .children(approval_card(
                state_entity,
                state,
                project,
                Level::Production,
            )),
    )
    .child(section(
        words::REVISION_SCHEMES.text(),
        words::PER_KIND_OF_ITEM_AND_LEVEL.text(),
    ))
    .child(div().w(px(460.)).child(kinds))
    .child(
        div()
            .flex()
            .items_start()
            .gap(px(12.))
            .children(scheme_card(state_entity, state, project, Level::Prototype))
            .children(scheme_card(state_entity, state, project, Level::Production)),
    )
    .into_any_element()
}

// ------------------------------------------------------------ a project

fn project_page(
    state_entity: &Entity<AppState>,
    state: &AppState,
    project: ProjectId,
) -> AnyElement {
    let t = &state.theme;
    let a = &state.pdm.admin;
    let name = state.pdm.project_name(project);
    let st = state_entity.clone();
    let tabs = crate::controls::segmented(
        "admin-tab",
        t,
        crate::controls::Tone::Subtle,
        vec![
            crate::controls::Segment::new(
                ProjectTab::Approval,
                words::APPROVAL_AND_REVISIONS.text(),
            ),
            crate::controls::Segment::new(ProjectTab::Members, words::MEMBERS.text()),
            crate::controls::Segment::new(ProjectTab::General, words::GENERAL.text()),
        ],
        Some(&a.tab),
        move |v, _, cx| {
            let value = match v {
                ProjectTab::Approval => "approval",
                ProjectTab::Members => "members",
                ProjectTab::General => "general",
            };
            st.update(cx, |s, cx| {
                s.run("pdm.ui", json!({ "what": "admin_tab", "value": value }));
                cx.notify();
            })
        },
    );
    let said = a
        .projects
        .get(&project)
        .map(|v| crate::pdm_admin::overrides_said(&name, &v.overrides.clone().unwrap_or_default()))
        .unwrap_or_default();
    let head = div()
        .flex()
        .items_start()
        .justify_between()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(ic("folder", 16., t.ui.text_muted))
                        .child(
                            div()
                                .text_size(px(17.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .px(px(6.))
                                .h(px(18.))
                                .flex()
                                .items_center()
                                .rounded(crate::kit::radius(4.))
                                .bg(c(t.ui.bg_selected))
                                .text_size(px(10.5))
                                .text_color(c(t.ui.text_muted))
                                .child(words::PROJECT.text()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(said),
                ),
        )
        .child(div().w(px(380.)).child(tabs));
    let body = match a.tab {
        ProjectTab::Approval => approval_page(state_entity, state, Some(project)),
        ProjectTab::Members => project_members(state_entity, state, project),
        ProjectTab::General => general(state, project),
    };
    div()
        .flex()
        .flex_col()
        .child(div().px(px(20.)).pt(px(20.)).child(head))
        .child(body)
        .into_any_element()
}

fn project_members(
    state_entity: &Entity<AppState>,
    state: &AppState,
    project: ProjectId,
) -> AnyElement {
    let t = &state.theme;
    let a = &state.pdm.admin;
    let Some(members) = a.project_members.get(&project) else {
        return empty(t, words::LOADING.text());
    };
    let now = crate::pdm_time::now_ms();
    let mut table = div().flex().flex_col().child(
        div()
            .h(px(30.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(c(t.ui.border))
            .child(header_cell(t, words::NAME.text(), Some(230.)))
            .child(header_cell(t, words::EMAIL.text(), Some(230.)))
            .child(header_cell(t, words::ROLE_HERE.text(), Some(130.)))
            .child(header_cell(t, words::LAST_SEEN.text(), None)),
    );
    for m in members {
        let org = a.members.iter().flatten().find(|x| x.user.id == m.user.id);
        let uid = m.user.id;
        table = table.child(
            div()
                .id(gpui::SharedString::from(format!("admin-pm-{}", uid.0)))
                .h(px(40.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(12.))
                .border_b_1()
                .border_color(c(t.ui.border))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(
                    div()
                        .w(px(230.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(avatar(t, &m.user.name, 24.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(c(t.ui.text_strong))
                                .child(m.user.name.clone()),
                        ),
                )
                .child(
                    div()
                        .w(px(230.))
                        .flex_none()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(org.map(|o| o.user.email.clone()).unwrap_or_default()),
                )
                .child(div().w(px(130.)).flex_none().child(menu_face(
                    state_entity,
                    t,
                    format!("admin-pm-role-{}", uid.0),
                    role_word(m.role).into(),
                    112.,
                    json!({ "which": "admin_member_role", "user": uid, "project": project, "now": m.role.as_str() }),
                )))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(seen(org.and_then(|o| o.last_seen), now)),
                ),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .p(px(20.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(words::AN_ORGANISATION_ADMIN_IS_AN_ADMIN.text()),
                )
                .child(btn(
                    state_entity,
                    t,
                    "admin-add-member",
                    words::ADD_MEMBER.text(),
                    Some("plus"),
                    Btn::Primary,
                    "pdm.ui",
                    json!({ "what": "add_member", "project": project }),
                )),
        )
        .child(table)
        .into_any_element()
}

fn general(state: &AppState, project: ProjectId) -> AnyElement {
    let t = &state.theme;
    let p = &state.pdm;
    let items = p.lists.get(&project).map(|l| l.len());
    let members = p.admin.project_members.get(&project).map(|m| m.len());
    let line = |k: &str, v: String| {
        div()
            .h(px(30.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .w(px(140.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(k.to_owned()),
            )
            .child(div().text_size(px(12.5)).text_color(c(t.ui.text)).child(v))
    };
    div()
        .flex()
        .flex_col()
        .p(px(20.))
        .child(line(words::NAME.text(), p.project_name(project)))
        .child(line(
            words::ITEMS.text(),
            items.map(|n| n.to_string()).unwrap_or_else(|| "—".into()),
        ))
        .child(line(
            words::MEMBERS.text(),
            members.map(|n| n.to_string()).unwrap_or_else(|| "—".into()),
        ))
        .into_any_element()
}

// ------------------------------------------------------------ dialogs

/// Invite…, New Project… and Add Member…, over the window.
/// Invite…'s warning: the projects turned on use items of
/// projects that are not, which the person would open with parts missing.
fn invite_uses(
    state: &AppState,
    projects: &std::collections::BTreeSet<pdm_protocol::ProjectId>,
) -> Option<AnyElement> {
    use crate::pdm_admin::uses_missing;
    use cad_words::and_list_text;
    let t = &state.theme;
    let uses = state.pdm.admin.uses.as_deref()?;
    let given: Vec<_> = projects.iter().copied().collect();
    let missing = uses_missing(uses, &given, &Default::default());
    if missing.is_empty() {
        return None;
    }
    // the projects turned on that use them
    let users: Vec<String> = state
        .pdm
        .projects
        .iter()
        .filter(|p| {
            given.contains(&p.id)
                && uses.iter().any(|u| {
                    u.project == p.id && u.uses.iter().any(|x| missing.iter().any(|m| m.id == x.id))
                })
        })
        .map(|p| p.name.clone())
        .collect();
    let names: Vec<String> = missing.iter().map(|p| p.name.clone()).collect();
    let name = state.pdm.view.text("admin.invite_name").trim().to_owned();
    let without = if name.is_empty() {
        words::the_items_in_users_use_items_they(
            missing.len(),
            and_list_text(&names),
            and_list_text(&users),
        )
    } else {
        words::the_items_in_users_use_items_name(
            missing.len(),
            &name,
            and_list_text(&names),
            and_list_text(&users),
        )
    };
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(ic("warn", 13., t.ui.warning))
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(words::turn_on_projects_too(and_list_text(&names)).to_string()),
                    ),
            )
            .child(
                div()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(without.to_string()),
            )
            .into_any_element(),
    )
}

pub fn admin_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let Some(Dialog::Admin(d)) = state.pdm.view.dialog.clone() else {
        return None;
    };
    let t = &state.theme;
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    let head = |text: String| {
        div()
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(t.ui.text_strong))
            .child(text)
    };
    let label = |text: &str| {
        div()
            .text_size(px(11.5))
            .text_color(c(t.ui.text_muted))
            .child(text.to_owned())
    };
    // the main button waits, greyed and saying why, until what it needs
    // is typed or picked
    let waits = state.admin_dialog_waits(&d);
    let buttons = |go: &str, icon: Option<&str>| {
        let go = match waits {
            Some(why) => btn_off(
                t,
                "admin-dialog-go",
                go.to_owned(),
                icon.map(|i| ic(i, 13., t.ui.text_faint).into_any_element()),
                why,
            ),
            None => btn(
                state_entity,
                t,
                "admin-dialog-go",
                go.to_owned(),
                icon,
                Btn::Primary,
                "pdm.dialog",
                json!({ "what": "go" }),
            ),
        };
        div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .child(btn(
                state_entity,
                t,
                "admin-dialog-cancel",
                cad_words::app::CANCEL.text(),
                None,
                Btn::Outline,
                "pdm.dismiss",
                json!({}),
            ))
            .child(go)
    };
    let body: Div = match d {
        AdminDialog::DeleteTemplate { title, .. } => div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(head(words::delete_title(&title).to_string()))
            .child(label(words::IT_COMES_OFF_THE_ORGANISATIONS_LIST.text()))
            .child(buttons(words::DELETE.text(), None)),
        AdminDialog::DeleteEntityTemplate { name, .. } => div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(head(words::delete_name(&name).to_string()))
            .child(label(words::IT_COMES_OFF_THE_ORGANISATIONS_LIST_2.text()))
            .child(buttons(words::DELETE.text(), None)),
        AdminDialog::DeleteMaterial { name, .. } => div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(head(words::delete_name(&name).to_string()))
            .child(label(words::IT_COMES_OFF_THE_ORGANISATIONS_LIST_4.text()))
            .child(buttons(words::DELETE.text(), None)),
        AdminDialog::DeleteBendTable { name, .. } => div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(head(words::delete_name(&name).to_string()))
            .child(label(words::IT_COMES_OFF_THE_ORGANISATIONS_LIST_3.text()))
            .child(buttons(words::DELETE.text(), None)),
        AdminDialog::Invite {
            made: Some(made), ..
        } => {
            let copied = state.just_copied("invite-link");
            let line = |k: &str, v: String| {
                div()
                    .flex()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .w(px(70.))
                            .text_color(c(t.ui.text_muted))
                            .child(k.to_owned()),
                    )
                    .child(div().text_color(c(t.ui.text_strong)).child(v))
            };
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(head(words::INVITATION_READY.text().into()))
                .child(label(
                    &words::send_this_link_to_name_it(&made.name).to_string(),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(px(10.))
                                .h(px(34.))
                                .flex()
                                .items_center()
                                .overflow_hidden()
                                .rounded(crate::kit::radius(6.))
                                .bg(c(t.ui.bg_base))
                                .child(div().truncate().child(mono(
                                    t,
                                    made.link.clone(),
                                    12.,
                                    t.ui.text_strong,
                                ))),
                        )
                        .child(btn(
                            state_entity,
                            t,
                            "admin-invite-copy",
                            if copied {
                                words::COPIED.text()
                            } else {
                                words::COPY_LINK.text()
                            },
                            Some(if copied { "check" } else { "copy" }),
                            Btn::Primary,
                            "edit.copy_value",
                            json!({ "text": made.link, "key": "invite-link" }),
                        )),
                )
                .child(line(
                    words::EXPIRES.text(),
                    crate::pdm_time::date(made.expires_ms),
                ))
                .child(line(words::ROLE.text(), made.as_what.clone()))
                .child(label(
                    &words::anyone_with_this_link_can_join(&made.name).to_string(),
                ))
                .child(div().flex().justify_end().child(btn(
                    state_entity,
                    t,
                    "admin-dialog-go",
                    words::DONE.text(),
                    None,
                    Btn::Primary,
                    "pdm.dialog",
                    json!({ "what": "go" }),
                )))
        }
        AdminDialog::Invite { role, projects, .. } => {
            let st = state_entity.clone();
            let roles = crate::controls::segmented(
                "admin-invite-role",
                t,
                crate::controls::Tone::Subtle,
                [Role::Viewer, Role::Editor, Role::Approver, Role::Admin]
                    .into_iter()
                    .map(|r| crate::controls::Segment::new(r, role_word(r)))
                    .collect(),
                Some(&role),
                move |r, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run("pdm.dialog", json!({ "what": "role", "value": r.as_str() }));
                        cx.notify();
                    })
                },
            );
            let mut list = div().flex().flex_col();
            if role != Role::Admin {
                let all =
                    !state.pdm.projects.is_empty() && projects.len() == state.pdm.projects.len();
                let st = state_entity.clone();
                list = list.child(crate::controls::switch_row(
                    "admin-invite-all",
                    t,
                    words::ALL_PROJECTS.text(),
                    None,
                    all,
                    move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run("pdm.dialog", json!({ "what": "project" }));
                            cx.notify();
                        })
                    },
                ));
                for p in &state.pdm.projects {
                    let st = state_entity.clone();
                    let id = p.id;
                    list = list.child(crate::controls::switch_row(
                        format!("admin-invite-{}", p.id.0),
                        t,
                        p.name.clone(),
                        None,
                        projects.contains(&p.id),
                        move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                s.run("pdm.dialog", json!({ "what": "project", "project": id }));
                                cx.notify();
                            })
                        },
                    ));
                }
            }
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(head(state.pdm.me.as_ref().map_or_else(
                    || words::INVITE_2.text().to_owned(),
                    |m| words::invite_to_name(&m.org.name).to_string(),
                )))
                .child(label(words::NAME.text()))
                .child(input(
                    state_entity,
                    state,
                    "admin.invite_name",
                    words::THEIR_NAME.text(),
                    None,
                    1,
                ))
                .child(label(words::EMAIL.text()))
                .child(input(
                    state_entity,
                    state,
                    "admin.invite_email",
                    "name@example.com",
                    None,
                    1,
                ))
                .child(label(words::ROLE.text()))
                .child(roles)
                .children((role != Role::Admin).then(|| label(words::PROJECTS.text())))
                .child(list)
                .children(
                    (role != Role::Admin)
                        .then(|| invite_uses(state, &projects))
                        .flatten(),
                )
                .children(
                    (role == Role::Admin)
                        .then(|| label(words::AN_ADMIN_WORKS_IN_EVERY_PROJECT.text())),
                )
                .child(label(words::YOULL_GET_A_LINK_TO_SEND.text()))
                .child(buttons(words::INVITE_2.text(), Some("plus")))
        }
        AdminDialog::NewProject { then } => div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(head(
                if matches!(then, crate::pdm_admin::AfterProject::Add(_)) {
                    words::NAME_THE_FIRST_PROJECT.text().into()
                } else {
                    words::NEW_PROJECT.text().into()
                },
            ))
            // what is added named by its kind: an assembly is no part
            .child(label(&match then {
                crate::pdm_admin::AfterProject::Add(doc) => {
                    words::every_item_is_in_a_project(state.pdm_doc_kind(doc).as_str()).to_string()
                }
                _ => words::IT_STARTS_WITH_THE_ORGANISATIONS_SETTINGS
                    .text()
                    .to_string(),
            }))
            .child(input(
                state_entity,
                state,
                "admin.project_name",
                words::ITS_NAME.text(),
                Some("folder"),
                1,
            ))
            .child(buttons(words::MAKE_PROJECT.text(), Some("plus"))),
        AdminDialog::AddMember {
            project,
            user,
            role,
        } => {
            let who = user
                .and_then(|u| {
                    state
                        .pdm
                        .admin
                        .members
                        .iter()
                        .flatten()
                        .find(|m| m.user.id == u)
                })
                .map(|m| m.user.name.clone())
                .unwrap_or_else(|| words::PICK_SOMEONE.text().into());
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(head(
                    words::add_to_project(&state.pdm.project_name(project)).to_string(),
                ))
                .child(label(words::WHO.text()))
                .child(menu_face(
                    state_entity,
                    t,
                    "admin-add-who".into(),
                    who,
                    300.,
                    json!({ "which": "admin_add_user", "project": project }),
                ))
                .child(label(words::ROLE_HERE.text()))
                .child(menu_face(
                    state_entity,
                    t,
                    "admin-add-role".into(),
                    role_word(role).into(),
                    160.,
                    json!({ "which": "admin_add_role", "now": role.as_str() }),
                ))
                .child(buttons(words::ADD.text(), Some("plus")))
        }
    };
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
                    .p(px(18.))
                    .rounded(crate::kit::radius(12.))
                    .bg(c(t.ui.bg_surface))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(crate::kit::float_shadow(t, 12., 36.))
                    .child(body)
                    .children(
                        crate::pdm_doc_views::dialog_error(state)
                            .map(|e| div().pt(px(12.)).child(e)),
                    ),
            )
            .into_any_element(),
    )
}
