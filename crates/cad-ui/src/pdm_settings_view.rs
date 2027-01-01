//! Settings › Imbrex. Not connected: the three ways in
//! (`pdm_ways_views`). Signed in: the server's card, This computer and
//! the Warning Zone. Signed out of a server: the server's card alone.
//! Every control is a command (`settings.set`, `pdm.*`).

use crate::app_state::AppState;
use crate::assets::MONO;
use crate::kit::{c, command, ic};
use crate::pdm_state::{Link, StoreState};
use crate::settings_view::{folder, heading, section};
use cad_brand::{PDM, pdm};
use cad_theme::{Rgba, Theme};
use cad_words::ui::pdm_settings_view as words;
use gpui::{
    Div, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::json;

/// A small outlined button.
pub(crate) fn button(
    state: &Entity<AppState>,
    t: &Theme,
    id: &str,
    text: &str,
    primary: bool,
    run: (&'static str, serde_json::Value),
) -> impl IntoElement {
    let b = div()
        .id(gpui::SharedString::from(id.to_owned()))
        .h(px(26.))
        .px(px(10.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(crate::kit::radius(5.))
        .text_size(px(12.))
        .cursor_pointer();
    let b = if primary {
        b.bg(c(t.ui.accent))
            .text_color(c(t.ui.accent_fg))
            .font_weight(FontWeight::SEMIBOLD)
            .hover(|s| s.opacity(0.9))
    } else {
        b.border_1()
            .border_color(c(t.ui.border_strong))
            .text_color(c(t.ui.text))
            .hover(|s| s.bg(c(t.ui.bg_hover)))
    };
    b.child(text.to_owned())
        .on_click(command(state, run.0, run.1))
}

/// A line under a field saying how it is: an icon in its colour, then
/// the words.
pub(crate) fn note(t: &Theme, icon: &str, col: Rgba, text: impl Into<String>) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(6.))
        .text_size(px(11.5))
        .line_height(px(16.))
        .text_color(c(t.ui.text_muted))
        .child(div().pt(px(1.5)).flex_none().child(ic(icon, 13., col)))
        // a long one (Postgres's refusal, a path) wraps, not cut off
        .child(div().flex_1().min_w_0().child(text.into()))
}

/// The cache's limit: its value, a menu of sizes on a click.
fn limit(state_entity: &Entity<AppState>, t: &Theme, gb: u32) -> impl IntoElement {
    let st = state_entity.clone();
    div()
        .id("pdm-cache-limit")
        .h(px(26.))
        .w(px(84.))
        .px(px(8.))
        .flex()
        .items_center()
        .justify_between()
        .rounded(crate::kit::radius(5.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
        .text_size(px(12.))
        .text_color(c(t.ui.text))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(format!("{gb} GB"))
        .child(ic("chevron-down", 12., t.ui.text_muted))
        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            let at = [f32::from(ev.position.x), f32::from(ev.position.y)];
            st.update(cx, |s, cx| {
                s.run(
                    "pdm.ui",
                    json!({ "what": "menu", "which": "cache_limit", "at": at }),
                );
                cx.notify();
            })
        })
}

/// What is wrong while not connected, why, and what still works (the
/// server unreachable, busy, held elsewhere), with Quit Other Volastras…
/// where another holds the cache. Page 6 redraws it.
fn trouble_box(state_entity: &Entity<AppState>, state: &AppState) -> Option<gpui::AnyElement> {
    let t = &state.theme;
    let p = &state.pdm;
    let tr = p.trouble(&state.settings.pdm.server)?;
    Some(
        div()
            .flex()
            .items_start()
            .gap(px(8.))
            .p(px(10.))
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.error_bg))
            .child(ic("error-circle", 13., t.ui.error))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .text_size(px(11.5))
                    .line_height(px(17.))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(crate::kit::Said::said(&tr.title)),
                    )
                    .child(
                        div()
                            .text_color(c(t.ui.text))
                            .child(crate::kit::Said::said(&tr.detail)),
                    )
                    .child(div().text_color(c(t.ui.text_muted)).child(
                        if matches!(p.link, Link::Busy { .. }) {
                            crate::pdm_state::MEANWHILE_BUSY.text()
                        } else {
                            crate::pdm_state::MEANWHILE.text()
                        },
                    ))
                    // the other copy of the app quit from here: it may have no
                    // window to quit from
                    .children(matches!(p.link, Link::Busy { .. }).then(|| {
                        div().pt(px(4.)).flex().child(button(
                            state_entity,
                            t,
                            "pdm-quit-others",
                            if matches!(
                                p.quit_others,
                                Some(crate::pdm_others::QuitOthers::Asking(_))
                            ) {
                                words::QUITTING.text()
                            } else {
                                words::QUIT_OTHER_VOLASTRAS.text()
                            },
                            true,
                            ("pdm.quit_others", json!({})),
                        ))
                    })),
            )
            .into_any_element(),
    )
}

/// "6 of 50 GB used".
fn cache_used(state: &AppState) -> String {
    let gb = state.settings.pdm.cache_limit_gb;
    let used = state.pdm.cache_use.map_or(0, |u| u.bytes) as f64 / 1e9;
    let used = if used >= 1. || used < 0.05 {
        format!("{:.0}", used.round())
    } else {
        format!("{used:.1}")
    };
    words::used_of_gb_gb_used(&gb, cad_words::Shown::new(used)).to_string()
}

/// A row of This computer (`.sr`): its name and a line under it, then what
/// sets it.
fn computer_row(t: &Theme, name: &str, line: Option<String>) -> Div {
    div()
        .min_h(px(34.))
        .flex()
        .items_center()
        .gap(px(14.))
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
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(t.ui.text))
                        .child(name.to_owned()),
                )
                .children(line.map(|l| {
                    div()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(c(t.ui.text_muted))
                        .child(l)
                })),
        )
}

/// The server being updated, for everyone; or an update an Admin can make,
/// while the server still works. In Settings and on the Server page.
pub(crate) fn update_banner(
    state_entity: &Entity<AppState>,
    state: &AppState,
) -> Option<gpui::AnyElement> {
    use crate::pdm_updating::Standing;
    use crate::pdm_version::shown;
    use crate::pdm_ways_views::{Severity, banner, banner_button};
    use cad_words::ui::pdm_updating as words;
    let p = &state.pdm;
    if let Some(u) = p.server_updating() {
        let progress = state.server_job_running().then(|| {
            banner_button(
                state_entity,
                &state.theme,
                "pdm-update-progress",
                None,
                words::SHOW_PROGRESS.text(),
                ("pdm.server_job", json!({ "what": "open" })),
            )
        });
        return Some(
            banner(
                &state.theme,
                Severity::Info,
                "refresh",
                &words::imbrex_is_being_updated_to(&shown(&u.to)).render(),
                Some(words::YOU_CAN_KEEP_WORKING_SYNC_RESUMES.text().into()),
                progress,
            )
            .into_any_element(),
        );
    }
    let (from, _) = p.server_said.as_ref()?;
    if p.server_standing() != Some(Standing::Available)
        || !matches!(p.link, Link::Online)
        || !state.pdm_can_update()
    {
        return None;
    }
    let (id, label, run) = if state.server_job_running() {
        (
            "pdm-update-progress",
            words::SHOW_PROGRESS,
            ("pdm.server_job", json!({ "what": "open" })),
        )
    } else {
        (
            "pdm-update-server",
            words::UPDATE_SERVER,
            ("pdm.update_server", json!({})),
        )
    };
    Some(
        banner(
            &state.theme,
            Severity::Info,
            "download",
            words::AN_IMBREX_UPDATE_IS_AVAILABLE.text(),
            Some(
                words::version_works_update_when(&shown(from), &shown(cad_brand::SERVER_VERSION))
                    .to_string(),
            ),
            Some(banner_button(
                state_entity,
                &state.theme,
                id,
                None,
                label.text(),
                run,
            )),
        )
        .into_any_element(),
    )
}

/// What is wrong with the server, as its banner says it, or in words where there is no banner (another Volastra holds the files, another
/// server answers). `None` when nothing is.
fn problem_banner(state_entity: &Entity<AppState>, state: &AppState) -> Option<gpui::AnyElement> {
    use crate::pdm_ways_views::{Severity, banner, banner_button};
    let t = &state.theme;
    let p = &state.pdm;
    let local_ours = state.pdm_local_in_use();
    const SYNC_OFF: cad_words::Msg = words::SYNC_IS_DISABLED_UNTIL_IMBREX_IS;
    if let Some(b) = update_banner(state_entity, state) {
        return Some(b);
    }
    match p.link {
        // Imbrex Link's program stopped, not the server: started again by
        // itself, so nothing to press
        Link::Offline { ref why, .. } if why.starts_with(cad_brand::LINK) => Some(
            banner(
                t,
                Severity::Warning,
                "cloud-off",
                words::IMBREX_LINK_STOPPED.text(),
                Some(words::VOLASTRA_IS_STARTING_IT_AGAIN_SYNC.text().into()),
                None,
            )
            .into_any_element(),
        ),
        // the local Imbrex server, stopped: nothing answers until it starts
        Link::Offline { .. } if local_ours => {
            Some(
                banner(
                    t,
                    Severity::Warning,
                    "cloud-off",
                    words::THE_LOCAL_IMBREX_SERVER_IS_STOPPED.text(),
                    // what Start Imbrex is doing while it waits (an engine takes
                    // a minute or two to start)
                    Some(p.here.starting.as_ref().map_or_else(
                        || words::SYNC_IS_DISABLED_FOR_EVERYONE_UNTIL.text().into(),
                        |s| s.render().into_owned(),
                    )),
                    // one click: the container engine started first when it is
                    // stopped, then the server
                    Some(match &p.here.starting {
                        // its dialog, closed while it starts
                        _ if state.server_job_running() => banner_button(
                            state_entity,
                            t,
                            "pdm-local-server",
                            None,
                            words::SHOW_PROGRESS.text(),
                            ("pdm.server_job", json!({ "what": "open" })),
                        ),
                        Some(_) => crate::pdm_marks::btn_off(
                            t,
                            "pdm-local-server",
                            words::STARTING.text(),
                            None,
                            words::IT_IS_STARTING.text(),
                        )
                        .into_any_element(),
                        None => banner_button(
                            state_entity,
                            t,
                            "pdm-local-server",
                            None,
                            words::START_IMBREX.text(),
                            ("pdm.local_server", json!({ "run": true })),
                        ),
                    }),
                )
                .into_any_element(),
            )
        }
        Link::Offline { .. } => Some(
            banner(
                t,
                Severity::Warning,
                "cloud-off",
                words::CANT_REACH_THE_SERVER.text(),
                None,
                Some(banner_button(
                    state_entity,
                    t,
                    "pdm-check-again",
                    None,
                    words::TRY_AGAIN.text(),
                    ("pdm.check_server", json!({})),
                )),
            )
            .into_any_element(),
        ),
        // the server older than this Volastra's Imbrex Link
        Link::Mismatch { server: Some(n) } if n < pdm_protocol::PROTOCOL => {
            let mismatch = state.pdm_mismatch_words();
            // Update Server: an Admin's alone
            let here = mismatch.as_ref().is_some_and(|m| m.update_here);
            let title = if local_ours {
                words::THE_LOCAL_IMBREX_SERVER_IS_OUT.text()
            } else {
                words::THE_IMBREX_SERVER_IS_OUT_OF.text()
            };
            Some(if here {
                // the local Imbrex server, which this Volastra runs, or
                // one with the updater
                banner(
                    t,
                    Severity::Error,
                    "warn",
                    title,
                    // what Update Server is doing while it runs
                    Some(
                        p.here
                            .starting
                            .as_ref()
                            .map_or_else(|| SYNC_OFF.text().into(), |s| s.render().into_owned()),
                    ),
                    here.then(|| match &p.here.starting {
                        // its dialog, closed while the update runs
                        _ if state.server_job_running() => banner_button(
                            state_entity,
                            t,
                            "pdm-update-local",
                            None,
                            words::SHOW_PROGRESS.text(),
                            ("pdm.server_job", json!({ "what": "open" })),
                        ),
                        Some(_) => crate::pdm_marks::btn_off(
                            t,
                            "pdm-update-local",
                            words::UPDATING.text(),
                            None,
                            words::IT_IS_UPDATING.text(),
                        )
                        .into_any_element(),
                        None => banner_button(
                            state_entity,
                            t,
                            "pdm-update-local",
                            None,
                            words::UPDATE_SERVER.text(),
                            ("pdm.update_server", json!({})),
                        ),
                    }),
                )
                .into_any_element()
            } else if p.org_admin() {
                // a server without the updater is updated on the server
                // itself: no button
                banner(
                    t,
                    Severity::Error,
                    "warn",
                    title,
                    Some(SYNC_OFF.text().into()),
                    None,
                )
                .into_any_element()
            } else {
                banner(
                    t,
                    Severity::Error,
                    "warn",
                    title,
                    Some(words::sync_off_ask_an_admin_to(SYNC_OFF).to_string()),
                    Some(banner_button(
                        state_entity,
                        t,
                        "pdm-copy-mismatch",
                        Some("copy"),
                        if state.just_copied("copy-mismatch") {
                            words::COPIED.text()
                        } else {
                            words::COPY_MESSAGE_FOR_ADMIN.text()
                        },
                        ("pdm.copy_mismatch", json!({})),
                    )),
                )
                .into_any_element()
            })
        }
        // the server newer, and its Imbrex Link newer than this one: the
        // device takes the server's, which waits while builds are not
        // published
        Link::Mismatch { server: Some(_) }
            if matches!(
                crate::pdm_link::builds::needed(
                    crate::pdm_link::LINK_VERSION,
                    p.server_link.as_deref()
                ),
                crate::pdm_link::builds::Needed::Newer(_)
            ) =>
        {
            let wanted = p.server_link.clone().unwrap_or_default();
            Some(
                banner(
                    t,
                    Severity::Error,
                    "upload",
                    words::IMBREX_LINK_MUST_BE_UPDATED.text(),
                    Some(words::SYNC_IS_DISABLED_UNTIL_IMBREX_LINK.text().into()),
                    Some(
                        crate::pdm_marks::btn_off(
                            t,
                            "pdm-update-link",
                            words::UPDATE_IMBREX_LINK.text(),
                            None,
                            crate::pdm_link::builds::fetch_waits(&wanted)
                                .unwrap_or_else(|| crate::command_bar::NOT_BUILT.text().into()),
                        )
                        .into_any_element(),
                    ),
                )
                .into_any_element(),
            )
        }
        // the server newer: the release that goes with it
        Link::Mismatch { server: Some(_) } => Some(
            banner(
                t,
                Severity::Error,
                "upload",
                words::VOLASTRA_MUST_BE_UPDATED.text(),
                Some(words::SYNC_IS_DISABLED_UNTIL_IMBREX_LINK.text().into()),
                state.update_refused().is_none().then(|| {
                    banner_button(
                        state_entity,
                        t,
                        "pdm-update-app",
                        None,
                        words::UPDATE_VOLASTRA.text(),
                        ("app.check_updates", json!({})),
                    )
                }),
            )
            .into_any_element(),
        ),
        // which is older not known yet
        Link::Mismatch { server: None } => Some(
            banner(
                t,
                Severity::Error,
                "warn",
                &state.pdm_mismatch_words().map_or_else(
                    || words::SYNC_IS_DISABLED.text().to_owned(),
                    |m| m.title.render().into_owned(),
                ),
                None,
                Some(banner_button(
                    state_entity,
                    t,
                    "pdm-check-again",
                    None,
                    words::CHECK_AGAIN.text(),
                    ("pdm.check_server", json!({})),
                )),
            )
            .into_any_element(),
        ),
        Link::Busy { .. } | Link::Elsewhere { .. } => trouble_box(state_entity, state),
        _ => None,
    }
}

/// Settings › Imbrex signed out: the server's card saying Signed out,
/// with Sign In…, and the Warning Zone's Disconnect.
fn signed_out(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    use crate::pdm_marks::{Btn, btn};
    use crate::pdm_ways_views::{big_button, host_figure, warning_zone, where_words};
    let t = &state.theme;
    let st = &state.settings.pdm;
    let p = &state.pdm;
    let host = state.pdm_host();
    let org = p
        .hello
        .as_ref()
        .map(|h| h.name.clone())
        .or_else(|| st.me.as_ref().map(|m| m.org.name.clone()))
        .filter(|o| !o.trim().is_empty());
    let address = {
        let url = crate::pdm_state::server_url(&st.server);
        url.split("://")
            .nth(1)
            .unwrap_or(&url)
            .trim_end_matches('/')
            .to_owned()
    };
    let mut said = Vec::new();
    said.extend(org);
    said.push(cad_words::lowered(&where_words(host)));
    let card = div()
        .flex()
        .items_center()
        .gap(px(16.))
        .py(px(20.))
        .px(px(22.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
        .child(host_figure(t, host, 64.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(19.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(words::SIGNED_OUT.text()),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .text_size(px(12.5))
                        .text_color(c(t.ui.text_muted))
                        .child(format!(
                            "{} · ",
                            said.join(cad_words::app::CLAUSE_SEPARATOR.text())
                        ))
                        .child(div().min_w_0().truncate().font_family(MONO).child(address)),
                ),
        )
        .child(big_button(
            state_entity,
            t,
            "pdm-sign-in",
            words::SIGN_IN.text(),
            ("pdm.sign_in", json!({ "what": "open" })),
        ));
    div()
        .child(section(vec![
            heading(t, pdm!(), None).into_any_element(),
            div()
                .mt(px(-6.))
                .text_size(px(12.5))
                .text_color(c(t.ui.text_muted))
                .child(words::VERSIONS_LOCKS_AND_RELEASES_FOR_YOU.text())
                .into_any_element(),
        ]))
        .child(div().mb(px(20.)).child(card))
        .child(section(vec![
            warning_zone(
                t,
                vec![(
                    words::DISCONNECT.text(),
                    words::REMOVES_THIS_SERVER_FROM_THIS_COMPUTER.text(),
                    btn(
                        state_entity,
                        t,
                        "pdm-disconnect",
                        words::DISCONNECT_2.text(),
                        None,
                        Btn::Danger,
                        "pdm.disconnect",
                        json!({}),
                    )
                    .into_any_element(),
                )],
            )
            .into_any_element(),
        ]))
}

/// Settings › Imbrex while signed in: the server's card (its figure, where it runs, the
/// organisation and address, Connected; You, Server, Volastra uses), This computer (Cache,
/// Downloads, Run in background), and the Warning Zone (Sign out, Disconnect).
fn connected(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    use crate::pdm_marks::{Btn, btn};
    use crate::pdm_ways_views::{
        Card, Cell, cell_words, chip, icon_button, server_card, warning_zone,
    };
    let t = &state.theme;
    let st = &state.settings.pdm;
    let p = &state.pdm;
    let Some(me) = p.me.as_ref() else {
        return div();
    };
    let mut out = div().child(section(vec![
        heading(t, pdm!(), None).into_any_element(),
        div()
            .mt(px(-6.))
            .text_size(px(12.5))
            .text_color(c(t.ui.text_muted))
            .child(words::VERSIONS_LOCKS_AND_RELEASES_FOR_YOU.text())
            .into_any_element(),
    ]));

    // what is wrong, over the card: what must be done, what is
    // disabled until then, its one button
    let mut over: Vec<gpui::AnyElement> = Vec::new();
    over.extend(problem_banner(state_entity, state).map(IntoElement::into_any_element));
    let up = matches!(p.link, Link::Online | Link::Connecting);
    let mismatched = matches!(p.link, Link::Mismatch { .. });

    // the server's card
    let role = if me.user.admin {
        words::ADMIN.text().to_owned()
    } else {
        p.projects
            .iter()
            .map(|x| x.role)
            .max()
            .map(|r| {
                let s = r.as_str();
                s[..1].to_uppercase() + &s[1..]
            })
            .unwrap_or_default()
    };
    let server = Cell {
        name: words::SERVER.text().into(),
        value: cell_words(
            t,
            p.server_said.as_ref().map_or_else(
                || words::NOT_KNOWN_YET.text().to_owned(),
                |(v, _)| format!("{PDM} {}", crate::pdm_version::shown(v)),
            ),
        ),
        // beside the version this Volastra comes with
        line: p.server_standing().map(|s| s.said().text().to_owned()),
    };
    let chip = match p.link {
        Link::Online => {
            Some(chip(words::CONNECTED.text(), t.ui.success, t.ui.success_bg).into_any_element())
        }
        Link::Connecting => {
            Some(chip(words::CONNECTING.text(), t.ui.text_muted, t.ui.bg_hover).into_any_element())
        }
        _ => None,
    };
    // an admin goes on to the Server page, which opens only while
    // connected; anyone else, and an admin meanwhile, checks again
    let right = if p.org_admin() && matches!(p.link, Link::Online) {
        btn(
            state_entity,
            t,
            "pdm-manage-server",
            words::MANAGE_SERVER.text(),
            None,
            Btn::Outline,
            "pdm.org_settings",
            json!({ "page": "server" }),
        )
        .into_any_element()
    } else {
        icon_button(
            state_entity,
            t,
            "pdm-check-again",
            "refresh",
            words::CHECK_AGAIN.text(),
            ("pdm.check_server", json!({})),
        )
    };
    let address = {
        let url = crate::pdm_state::server_url(&st.server);
        url.split("://")
            .nth(1)
            .unwrap_or(&url)
            .trim_end_matches('/')
            .to_owned()
    };
    let card = server_card(
        t,
        Card {
            host: state.pdm_host(),
            org: me.org.name.clone(),
            sub: address,
            sub_mono: true,
            chip,
            right: Some(right),
            cells: if !up {
                Vec::new()
            } else {
                vec![
                    Cell {
                        name: words::YOU.text().into(),
                        value: cell_words(t, me.user.name.clone()),
                        line: (!role.is_empty()).then_some(role),
                    },
                    server,
                    Cell {
                        name: words::VOLASTRA_USES.text().into(),
                        value: cell_words(
                            t,
                            format!(
                                "{} {}",
                                cad_brand::LINK,
                                crate::pdm_version::shown(
                                    &p.worker
                                        .as_ref()
                                        .and_then(|w| w.client())
                                        .map(|l| l.version().to_owned())
                                        .unwrap_or_else(|| {
                                            crate::pdm_link::LINK_VERSION.to_owned()
                                        })
                                )
                            ),
                        ),
                        line: None,
                    },
                ]
            },
            line: p
                .server_said
                .as_ref()
                .filter(|_| mismatched)
                .map(|(v, n)| crate::pdm_version::both(v, Some(*n)).render().into_owned()),
            dim: !up,
            big: false,
        },
    );
    let mut top = over;
    top.push(card.into_any_element());
    out = out.child(
        div()
            .mb(px(20.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(top),
    );

    // This computer
    let mut computer = vec![
        div()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(t.ui.text_strong))
            .child(words::THIS_COMPUTER.text())
            .into_any_element(),
    ];
    // a store the server does not serve: the folder it is mounted at
    if !p.served() {
        let line = match &p.store {
            StoreState::Reachable => None,
            StoreState::Away(why) => {
                Some(words::why_only_downloaded_versions_open(why.clone()).to_string())
            }
            StoreState::Wrong(why) => Some(why.render().into_owned()),
            StoreState::NotSet => {
                Some(words::choose_the_folder_that_holds_name(&me.org.name).to_string())
            }
            StoreState::Unknown => None,
        };
        computer.push(
            computer_row(t, words::STORE.text(), line)
                .child(div().w(px(330.)).flex_none().child(folder(
                    state_entity,
                    t,
                    "pdm.store",
                    &st.store,
                )))
                .into_any_element(),
        );
    }
    computer.push(
        computer_row(t, words::CACHE.text(), Some(cache_used(state)))
            .child(limit(state_entity, t, st.cache_limit_gb))
            .child(btn(
                state_entity,
                t,
                "pdm-show-cache",
                words::SHOW_FOLDER.text(),
                None,
                Btn::Outline,
                "pdm.show_cache",
                json!({}),
            ))
            .child(btn(
                state_entity,
                t,
                "pdm-clear-cache",
                words::CLEAR.text(),
                None,
                Btn::Outline,
                "pdm.clear_cache",
                json!({}),
            ))
            .into_any_element(),
    );
    computer.push(
        computer_row(t, words::DOWNLOADS.text(), None)
            .child(div().w(px(330.)).flex_none().child(folder(
                state_entity,
                t,
                "pdm.downloads",
                &st.downloads,
            )))
            .into_any_element(),
    );
    computer.push(
        crate::pdm_ways_views::switch_row(
            state_entity,
            t,
            "s-pdm-background",
            words::RUN_IN_BACKGROUND.text(),
            Some(words::UPLOADS_FINISH_AFTER_YOU_QUIT.text().into()),
            st.background_outputs,
            (
                "settings.set",
                json!({ "key": "pdm.background_outputs", "value": !st.background_outputs }),
            ),
        )
        .into_any_element(),
    );
    out = out.child(section(computer));

    // the Warning Zone
    out.child(section(vec![
        warning_zone(
            t,
            vec![
                (
                    words::SIGN_OUT.text(),
                    words::LOCKS_AND_WORKING_COPIES_STAY_YOU.text(),
                    btn(
                        state_entity,
                        t,
                        "pdm-sign-out",
                        words::SIGN_OUT_2.text(),
                        None,
                        Btn::Outline,
                        "pdm.sign_out",
                        json!({}),
                    )
                    .into_any_element(),
                ),
                (
                    words::DISCONNECT.text(),
                    words::REMOVES_THIS_SERVER_FROM_THIS_COMPUTER.text(),
                    btn(
                        state_entity,
                        t,
                        "pdm-disconnect",
                        words::DISCONNECT_2.text(),
                        None,
                        Btn::Danger,
                        "pdm.disconnect",
                        json!({}),
                    )
                    .into_any_element(),
                ),
            ],
        )
        .into_any_element(),
    ]))
}

pub fn page(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let st = &state.settings.pdm;
    let p = &state.pdm;
    // not connected (Imbrex off, or could not start): the three ways in
    // are the Imbrex tab's
    let on = st.enabled && !p.start_failed;
    // a way in begun from here shows its form on this page meanwhile
    let begun = p.join.open();
    if !on || (state.pdm_not_connected() && !begun) {
        return div().child(section(vec![
            heading(t, pdm!(), None).into_any_element(),
            div()
                .mt(px(-6.))
                .mb(px(4.))
                .text_size(px(12.5))
                .text_color(c(t.ui.text_muted))
                .child(words::VERSIONS_LOCKS_AND_RELEASES_FOR_YOU.text())
                .into_any_element(),
            crate::pdm_ways_views::not_connected(state_entity, state).into_any_element(),
        ]));
    }
    // signed in: the server's card, This computer, the Warning Zone
    if p.me.is_some() && !matches!(p.link, Link::SignedOut) {
        return connected(state_entity, state);
    }
    // signed out of a server this computer knows
    signed_out(state_entity, state)
}
