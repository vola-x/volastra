//! Set Up in the Cloud. The guided dialog every way in is drawn in
//! (`pdm_ways_views::guided`), its four steps in the header, then the
//! build, then Imbrex is running. Views only: the state and commands are
//! `pdm_cloud`, the plan and the run `pdm-cloud`.
//!
//! Not drawn, as nothing is behind them yet: each region's time to this
//! computer and "Nearest" (region timings), "Another provider, or your own
//! server?" (Set Up on Your Own Server…).

use crate::app_state::AppState;
use crate::kit::{c, ic};
use crate::pdm_cloud::{CONFIRM, DOMAIN, EMAIL, NAME, ORG, PASSWORD, PROJECT, Page, TOKEN};
use crate::pdm_marks::{Btn, btn, btn_off, input, mono};
use crate::pdm_ways::Host;
use crate::pdm_ways_views::{Guided, dialog_button, guided, host_figure};
use cad_brand::PDM_ID;
use cad_theme::Theme;
use cad_words::ui::pdm_cloud_views as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use pdm_cloud::choices::{DATABASE_PRICE, SPACES_PRICE, monthly, scopes};
use pdm_cloud::run::StepState;
use pdm_cloud::{Database, Files, REGIONS, StepKind};
use serde_json::json;
use std::time::Duration;

/// A line of words in the dialog (`.hint`).
pub(crate) fn hint(t: &Theme, text: impl Into<String>) -> Div {
    div()
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(c(t.ui.text_muted))
        .child(text.into())
}

/// A section's name (`.k`).
pub(crate) fn label(t: &Theme, text: &str) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.text_muted))
        .child(text.to_owned())
}

/// A choice of one of several: `pdm.cloud {"what", "value"}`.
fn choice(
    state_entity: &Entity<AppState>,
    t: &Theme,
    what: &'static str,
    options: &[(&'static str, String)],
    chosen: &'static str,
) -> Div {
    let st = state_entity.clone();
    crate::controls::segmented(
        format!("cloud-{what}"),
        t,
        crate::controls::Tone::Subtle,
        options
            .iter()
            .map(|(v, l)| crate::controls::Segment::new(*v, l.clone()))
            .collect(),
        Some(&chosen),
        move |v, _, cx| {
            st.update(cx, |s, cx| {
                s.run("pdm.cloud", json!({ "what": what, "value": v }));
                cx.notify();
            })
        },
    )
}

/// A step's mark: ticked once passed, its number filled while it is the one
/// to do, ringed after.
pub(crate) fn mark(t: &Theme, n: usize, done: bool, now: bool) -> Div {
    let el = div()
        .size(px(20.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD);
    if done {
        el.border_1()
            .border_color(c(t.ui.success))
            .child(ic("check", 11., t.ui.success))
    } else if now {
        el.bg(c(t.ui.accent))
            .text_color(c(t.ui.accent_fg))
            .child(n.to_string())
    } else {
        el.border_1()
            .border_color(c(t.ui.border_strong))
            .text_color(c(t.ui.text_muted))
            .child(n.to_string())
    }
}

/// The header's four steps, those passed ticked.
fn steps(t: &Theme, page: Page) -> AnyElement {
    step_marks(
        t,
        &[
            words::TOKEN.text(),
            words::WHERE.text(),
            words::YOU.text(),
            words::BUILD.text(),
        ],
        page.number(),
    )
}

/// A guided dialog's steps in its header, numbered from 1, those before
/// `now` ticked (Set Up in the Cloud's four, on This Computer's two).
pub(crate) fn step_marks(t: &Theme, names: &[&str], now_n: usize) -> AnyElement {
    let mut row = div().flex().items_center().gap(px(8.));
    for (k, name) in names.iter().enumerate() {
        let n = k + 1;
        let (done, now) = (n < now_n, n == now_n);
        if k > 0 {
            row = row.child(div().w(px(14.)).h(px(1.)).bg(c(t.ui.border_strong)));
        }
        row = row.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .when(now, |d| d.font_weight(FontWeight::SEMIBOLD))
                .text_color(c(if now {
                    t.ui.text_strong
                } else {
                    t.ui.text_muted
                }))
                .child(mark(t, n, done, now))
                .child(name.to_string()),
        );
    }
    row.into_any_element()
}

/// A field with its name over it.
pub(crate) fn field(
    state_entity: &Entity<AppState>,
    state: &AppState,
    name: &str,
    key: &'static str,
    placeholder: &str,
    mono_text: bool,
) -> Div {
    let t = &state.theme;
    let mut f = input(state_entity, state, key, placeholder, None, 1)
        .h(px(34.))
        .px(px(10.))
        .text_size(px(13.))
        .rounded(crate::kit::radius(7.));
    if mono_text {
        f = f.font_family(crate::assets::MONO);
    }
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(label(t, name))
        .child(f)
}

/// A scope, in monospace on a chip.
fn scope_chip(t: &Theme, text: &str) -> Div {
    div()
        .h(px(22.))
        .px(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(11.))
        .bg(c(t.ui.bg_hover))
        .child(mono(t, text.to_owned(), 11.5, t.ui.text))
}

/// Why Next waits: what is not typed yet, or DigitalOcean being asked what the
/// token may do.
fn next_waits(state: &AppState, page: Page) -> Option<cad_words::Text> {
    if state.pdm.cloud.checking {
        return Some(words::CHECKING_THE_TOKEN.into());
    }
    state.cloud_refused(page)
}

/// The scopes the token needs, from the plan (`pdm_cloud::choices::
/// scopes`, what the build asks DigitalOcean for): those every server
/// needs, then each a choice adds, with the choice. The board's
/// `domain: create` is left out, as the build never adds a DNS record in
/// DigitalOcean: the user adds it (Your turn).
fn token_scopes(c0: &pdm_cloud::Choices) -> (Vec<&'static str>, Vec<(&'static str, &'static str)>) {
    let only = |files, database| {
        scopes(&pdm_cloud::Choices {
            files,
            database,
            ..c0.clone()
        })
        .into_iter()
        .map(|(s, _)| s)
        .collect::<Vec<_>>()
    };
    let base = only(Files::Server, Database::Server);
    let mut extra = Vec::new();
    for (choice, files, database) in [
        (
            words::IF_FILES_GO_IN_SPACES.text(),
            Files::Spaces,
            Database::Server,
        ),
        (
            words::IF_THE_DATABASE_IS_MANAGED.text(),
            Files::Server,
            Database::Managed,
        ),
    ] {
        for s in only(files, database) {
            if !base.contains(&s) {
                extra.push((s, choice));
            }
        }
    }
    (base, extra)
}

/// The scopes, as Copy Scopes puts them on the clipboard.
fn scopes_text(c0: &pdm_cloud::Choices) -> String {
    let (base, extra) = token_scopes(c0);
    let mut lines: Vec<String> = base.iter().map(|s| (*s).to_owned()).collect();
    lines.extend(
        extra
            .iter()
            .map(|(s, why)| cad_words::app::with_aside(why, s).to_string()),
    );
    lines.join("\n")
}

/// One of the token page's three steps: its mark, title and line, a button
/// at the right, and what goes under it.
pub(crate) fn token_step(
    t: &Theme,
    n: usize,
    done: bool,
    now: bool,
    title: &str,
    line: Option<AnyElement>,
    right: Option<AnyElement>,
    last: bool,
) -> Div {
    div()
        .flex()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(mark(t, n, done, now).size(px(26.)))
                .when(!last, |d| {
                    d.child(div().flex_1().w(px(1.)).bg(c(t.ui.border_strong)))
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pb(px(if last { 0. } else { 16. }))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .min_h(px(26.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(if now || done {
                                    t.ui.text_strong
                                } else {
                                    t.ui.text_muted
                                }))
                                .child(title.to_owned()),
                        )
                        .children(right),
                )
                .children(line),
        )
}

fn token_page(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let cs = &state.pdm.cloud;
    let token = !state.pdm.view.text(TOKEN).trim().is_empty();
    let opened = cs.opened || token;
    let copied = state.just_copied("cloud-scopes");
    let c0 = state.cloud_choices();
    let (base, extra) = token_scopes(&c0);
    let mut chips = div().flex().flex_wrap().items_center().gap(px(8.));
    for s in base {
        chips = chips.child(scope_chip(t, s));
    }
    for (s, why) in extra {
        chips = chips.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(scope_chip(t, s))
                .child(hint(t, why)),
        );
    }
    let steps = div()
        .flex()
        .flex_col()
        .child(token_step(
            t,
            1,
            opened,
            !opened,
            words::OPEN_DIGITALOCEAN.text(),
            Some(hint(t, words::SIGN_IN_OR_MAKE_AN_ACCOUNT.text()).into_any_element()),
            Some(
                btn(
                    state_entity,
                    t,
                    "cloud-open-do",
                    words::OPEN_DIGITALOCEAN.text(),
                    Some("window-out"),
                    Btn::Outline,
                    "pdm.cloud",
                    json!({ "what": "open_digitalocean" }),
                )
                .into_any_element(),
            ),
            false,
        ))
        .child(token_step(
            t,
            2,
            token,
            opened && !token,
            words::MAKE_A_TOKEN.text(),
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(hint(t, words::API_GENERATE_NEW_TOKEN_WITH_THESE.text()))
                    .child(chips)
                    .into_any_element(),
            ),
            Some(
                btn(
                    state_entity,
                    t,
                    "cloud-copy-scopes",
                    if copied {
                        words::COPIED.text()
                    } else {
                        words::COPY_SCOPES.text()
                    },
                    Some(if copied { "check" } else { "copy" }),
                    Btn::Outline,
                    "edit.copy_value",
                    json!({ "text": scopes_text(&c0), "key": "cloud-scopes" }),
                )
                .into_any_element(),
            ),
            false,
        ))
        .child(token_step(
            t,
            3,
            token,
            false,
            words::PASTE_IT_HERE.text(),
            Some(
                input(state_entity, state, TOKEN, words::DOP_V1.text(), None, 1)
                    .h(px(40.))
                    .px(px(12.))
                    .text_size(px(13.5))
                    .font_family(crate::assets::MONO)
                    .rounded(crate::kit::radius(7.))
                    .into_any_element(),
            ),
            None,
            true,
        ));
    let after = div()
        .pt(px(14.))
        .border_t_1()
        .border_color(c(t.ui.border))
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
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(words::AFTER_SETUP.text()),
                )
                .child(hint(t, words::KEEP_IT_TO_RESIZE_THE_SERVER.text())),
        )
        .child(choice(
            state_entity,
            t,
            "keep",
            &[
                ("forget", words::FORGET_THE_TOKEN.text().into()),
                ("keep", words::KEEP_IT_IN_THE_KEYCHAIN.text().into()),
            ],
            if cs.keep_token { "keep" } else { "forget" },
        ));
    let mut out = Vec::new();
    // a build the app was quit during: Build It carries on with it
    if cs.resumed {
        out.push(
            div()
                .p(px(12.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(crate::kit::radius(8.))
                .bg(c(t.ui.warning_bg))
                .border_1()
                .border_color(c(t.ui.warning.with_alpha(0.5)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(hint(t, words::SETUP_WAS_NOT_FINISHED_BUILD_IT.text())),
                )
                .child(crate::pdm_ways_views::link(
                    state_entity,
                    t,
                    "cloud-forget",
                    words::FORGET_IT.text(),
                    ("pdm.cloud", json!({ "what": "forget" })),
                ))
                .into_any_element(),
        );
    }
    out.push(steps.into_any_element());
    out.push(after.into_any_element());
    out
}

fn where_page(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let cs = &state.pdm.cloud;
    // three to a row
    let mut rows = div().flex().flex_col().gap(px(8.));
    let nearest = cs.nearest();
    for chunk in cs.region_order().chunks(3) {
        let mut row = div().flex().gap(px(8.));
        for &i in chunk {
            let region = &REGIONS[i];
            let on = i == cs.region;
            let time = cs.timings.get(i).copied().flatten();
            let mut cell = div()
                .id(("cloud-region", i))
                .flex_1()
                .min_w_0()
                .h(px(36.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(7.))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .text_color(c(t.ui.text_strong))
                .gap(px(8.))
                .child(region.name)
                .when(nearest == Some(i), |d| {
                    d.child(
                        div()
                            .h(px(18.))
                            .px(px(8.))
                            .flex()
                            .items_center()
                            .rounded(px(9.))
                            .bg(c(t.ui.accent))
                            .text_size(px(11.))
                            .text_color(c(t.ui.bg_window))
                            .child(words::NEAREST.text()),
                    )
                })
                .child(div().flex_1())
                .when_some(time, |d, ms| {
                    d.child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(c(t.ui.text_muted))
                            .child(format!("{ms} ms")),
                    )
                });
            cell = if on {
                cell.bg(c(t.ui.accent_bg))
                    .border_1()
                    .border_color(c(t.ui.accent))
            } else {
                cell.bg(c(t.ui.bg_base))
                    .border_1()
                    .border_color(c(t.ui.bg_base))
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
            };
            row = row.child(cell.on_click(crate::kit::command(
                state_entity,
                "pdm.cloud",
                json!({ "what": "region", "value": i }),
            )));
        }
        rows = rows.child(row);
    }
    let mut address = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(label(t, words::ADDRESS.text()))
        .child(div().flex().child(choice(
            state_entity,
            t,
            "address",
            &[
                ("ip", words::IP_ADDRESS_ONLY.text().into()),
                ("domain", words::MY_DOMAIN.text().into()),
            ],
            if cs.ip_only { "ip" } else { "domain" },
        )));
    if cs.ip_only {
        // no certificate for an IP address alone has been tried yet, and Use
        // a Domain… is not built: said as it is
        address = address.child(hint(t, words::A_CERTIFICATE_FOR_AN_IP_ADDRESS.text()));
    } else {
        address = address
            .child(
                input(
                    state_entity,
                    state,
                    DOMAIN,
                    &format!("{PDM_ID}.example.com"),
                    None,
                    1,
                )
                .h(px(34.))
                .px(px(10.))
                .text_size(px(13.))
                .font_family(crate::assets::MONO)
                .rounded(crate::kit::radius(7.)),
            )
            .child(hint(t, words::YOULL_ADD_ONE_DNS_RECORD_AT.text()));
    }
    let pair = div()
        .flex()
        .gap(px(20.))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(label(t, words::FILES.text()))
                .child(div().flex().child(choice(
                    state_entity,
                    t,
                    "files",
                    &[
                        ("server", words::ON_THE_SERVER.text().into()),
                        (
                            "spaces",
                            words::in_spaces_usd(&SPACES_PRICE.usd).to_string(),
                        ),
                    ],
                    if cs.files == Files::Spaces {
                        "spaces"
                    } else {
                        "server"
                    },
                ))),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(label(t, words::DATABASE.text()))
                .child(div().flex().child(choice(
                    state_entity,
                    t,
                    "database",
                    &[
                        ("server", words::ON_THE_SERVER.text().into()),
                        (
                            "managed",
                            words::managed_usd(&DATABASE_PRICE.usd).to_string(),
                        ),
                    ],
                    if cs.database == Database::Managed {
                        "managed"
                    } else {
                        "server"
                    },
                ))),
        );
    vec![
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(label(t, words::REGION.text()))
            .child(rows)
            .into_any_element(),
        address.into_any_element(),
        pair.into_any_element(),
    ]
}

/// What it comes to a month, in the footer: "$6 a month · 1 GB server, 25
/// GB of disk · billed by DigitalOcean".
fn cost(t: &Theme, c0: &pdm_cloud::Choices) -> AnyElement {
    let mut what = vec![words::_1_GB_SERVER_25_GB_OF.text().to_owned()];
    if c0.files == Files::Spaces {
        what.push(words::spaces_usd(&SPACES_PRICE.usd).to_string());
    }
    if c0.database == Database::Managed {
        what.push(words::managed_database_usd(&DATABASE_PRICE.usd).to_string());
    }
    div()
        .flex()
        .items_baseline()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::c0_a_month(&monthly(c0)).to_string()),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .text_color(c(t.ui.text_muted))
                .child(
                    words::join_billed_by_digitalocean(
                        &what.join(cad_words::app::LIST_SEPARATOR.text()),
                    )
                    .to_string(),
                ),
        )
        .into_any_element()
}

fn you_page(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let pair = |a: Div, b: Div| div().flex().gap(px(14.)).child(a).child(b);
    vec![
        hint(t, words::YOULL_BE_THE_FIRST_ADMIN_INVITE.text()).into_any_element(),
        field(
            state_entity,
            state,
            words::ORGANISATION.text(),
            ORG,
            words::YOUR_ORGANISATION.text(),
            false,
        )
        .into_any_element(),
        pair(
            field(
                state_entity,
                state,
                words::YOUR_NAME.text(),
                NAME,
                words::YOUR_NAME.text(),
                false,
            ),
            field(
                state_entity,
                state,
                words::EMAIL.text(),
                EMAIL,
                "you@example.com",
                false,
            ),
        )
        .into_any_element(),
        pair(
            field(
                state_entity,
                state,
                words::PASSWORD.text(),
                PASSWORD,
                words::AT_LEAST_8_CHARACTERS.text(),
                false,
            ),
            field(
                state_entity,
                state,
                words::CONFIRM_PASSWORD.text(),
                CONFIRM,
                words::AGAIN.text(),
                false,
            ),
        )
        .into_any_element(),
        field(
            state_entity,
            state,
            words::FIRST_PROJECT.text(),
            PROJECT,
            words::OPTIONAL.text(),
            false,
        )
        .into_any_element(),
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(ic("lock", 13., t.ui.text_muted))
            .child(hint(t, words::YOUR_PASSWORD_IS_SENT_ONLY_TO.text()))
            .into_any_element(),
    ]
}

pub(crate) fn mmss(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

/// The DNS record's name where the domain is managed: what comes before
/// its last two labels ("imbrex" of imbrex.acme.example), "@" for the
/// domain itself.
fn record_name(domain: &str) -> String {
    let labels: Vec<&str> = domain.trim_end_matches('.').split('.').collect();
    if labels.len() <= 2 {
        "@".to_owned()
    } else {
        labels[..labels.len() - 2].join(".")
    }
}

/// Your turn: the DNS record to add, while the build waits for it.
fn your_turn(
    state_entity: &Entity<AppState>,
    t: &Theme,
    domain: &str,
    ip: &str,
    copied: bool,
) -> Div {
    let col = |k: &str, v: String, w: f32| {
        div()
            .w(px(w))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(mono(t, k.to_owned(), 11.5, t.ui.text_muted))
            .child(mono(t, v, 12.5, t.ui.text_strong))
    };
    div()
        .ml(px(26.))
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.warning_bg))
        .border_1()
        .border_color(c(t.ui.warning.with_alpha(0.5)))
        .child(
            div().flex().child(
                div()
                    .h(px(20.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .bg(c(t.ui.warning))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.bg_window))
                    .child(words::YOUR_TURN.text()),
            ),
        )
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::ADD_THIS_DNS_RECORD.text()),
        )
        .child(hint(t, words::ADD_IT_WHERE_YOU_MANAGE_YOUR.text()))
        .child(
            div()
                .p(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(crate::kit::radius(8.))
                .bg(c(t.ui.bg_base))
                .child(col(words::TYPE.text(), "A".into(), 56.))
                .child(col(words::NAME.text(), record_name(domain), 140.))
                .child(div().flex_1().min_w_0().child(col(
                    words::VALUE.text(),
                    ip.to_owned(),
                    160.,
                )))
                .child(btn(
                    state_entity,
                    t,
                    "cloud-dns-copy",
                    if copied {
                        words::COPIED.text()
                    } else {
                        words::COPY.text()
                    },
                    Some(if copied { "check" } else { "copy" }),
                    Btn::Primary,
                    "edit.copy_value",
                    json!({ "text": ip, "key": "cloud-dns" }),
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ic("spinner", 13., t.ui.text_muted))
                .child(hint(t, words::WAITING_FOR_THE_RECORD.text())),
        )
}

/// A build's step: its mark (a tick done, turning while it runs, a cross
/// failed, a ring waiting), its title and its time.
pub(crate) fn step_row(t: &Theme, title: &str, st: &StepState) -> Div {
    let (icon, col, strong, time) = match st {
        StepState::Done { took } => ("check", t.ui.success, false, mmss(*took)),
        StepState::Running { since } => ("spinner", t.ui.accent, true, mmss(since.elapsed())),
        StepState::NeedsYou { .. } => (
            "spinner",
            t.ui.warning,
            true,
            words::WAITING_FOR_YOU.text().into(),
        ),
        StepState::Failed(_) => ("x", t.ui.error, true, String::new()),
        StepState::Waiting => ("", t.ui.text_faint, false, String::new()),
    };
    let waiting = matches!(st, StepState::Waiting);
    div()
        .h(px(30.))
        .flex()
        .items_center()
        .gap(px(12.))
        .text_size(px(13.))
        .child(div().w(px(14.)).flex().justify_center().child(if waiting {
            div()
                .size(px(7.))
                .rounded_full()
                .border_1()
                .border_color(c(t.ui.text_faint))
                .into_any_element()
        } else {
            ic(icon, 13., col).into_any_element()
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(strong, |d| d.font_weight(FontWeight::SEMIBOLD))
                .text_color(c(if waiting {
                    t.ui.text_muted
                } else if strong {
                    t.ui.text_strong
                } else {
                    t.ui.text
                }))
                .child(title.to_owned()),
        )
        .child(
            div()
                .text_size(px(12.5))
                .text_color(c(t.ui.text_muted))
                .child(time),
        )
}

/// A step's reason for failing, under it.
pub(crate) fn step_failed(t: &Theme, why: &str) -> Div {
    div()
        .pl(px(26.))
        .pb(px(6.))
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(c(t.ui.error))
        .child(why.to_owned())
}

fn build_page(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let cs = &state.pdm.cloud;
    let Some(b) = cs.build() else {
        return Vec::new();
    };
    let mut list = div().flex().flex_col();
    for (step, st) in &b.steps {
        list = list.child(step_row(t, &step.title, st));
        if let StepState::Failed(why) = st {
            list = list.child(step_failed(t, why));
        }
        // Your turn, under the step that waits for it
        if step.kind == StepKind::Dns
            && let (StepState::NeedsYou { .. }, Some(ip), Some(domain)) = (
                st,
                b.made.ip.clone(),
                cs.choices
                    .as_ref()
                    .and_then(|c| c.domain().map(str::to_owned)),
            )
        {
            list = list.child(div().py(px(6.)).child(your_turn(
                state_entity,
                t,
                &domain,
                &ip,
                state.just_copied("cloud-dns"),
            )));
        }
    }
    let mut out = vec![list.into_any_element()];
    if b.failed().is_some() {
        out.push(hint(t, words::what_was_made_is_in_your(&PDM_ID).to_string()).into_any_element());
    }
    out
}

/// Imbrex is running: the temple, the organisation, the address with
/// Copy, Open Imbrex and Invite Your Team….
fn done(state_entity: &Entity<AppState>, state: &AppState, address: &str) -> AnyElement {
    let org = state
        .pdm
        .cloud
        .choices
        .as_ref()
        .map(|c| c.org.clone())
        .unwrap_or_default();
    done_card(
        state_entity,
        state,
        Host::Cloud,
        &words::org_in_the_cloud(&org).to_string(),
        address,
        "pdm.cloud",
    )
}

/// Imbrex is running, for a server elsewhere: who and where, its address
/// to copy, Open Imbrex and Invite Your Team…, which run `run`'s
/// `open_imbrex` and `invite`. Set Up on Your Own Server's too.
pub(crate) fn done_card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    host: Host,
    line: &str,
    address: &str,
    run: &'static str,
) -> AnyElement {
    let t = &state.theme;
    let shown = address
        .split("://")
        .nth(1)
        .unwrap_or(address)
        .trim_end_matches('/')
        .to_owned();
    let copied = state.just_copied(run);
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    let card = div()
        .id("cloud-done")
        .w(px(480.))
        .pt(px(34.))
        .px(px(36.))
        .pb(px(26.))
        .flex()
        .flex_col()
        .items_center()
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .shadow(crate::kit::float_shadow(t, 24., 60.))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(host_figure(t, host, 104.))
        .child(
            div()
                .mt(px(14.))
                .text_size(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::IMBREX_IS_RUNNING.text()),
        )
        .child(
            div()
                .mt(px(4.))
                .text_size(px(13.))
                .text_color(c(t.ui.text_muted))
                .child(line.to_owned()),
        )
        .child(
            div()
                .mt(px(20.))
                .w_full()
                .h(px(40.))
                .pl(px(12.))
                .pr(px(6.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(7.))
                .bg(c(t.ui.bg_base))
                .border_1()
                .border_color(c(t.ui.border))
                .child(div().flex_1().min_w_0().truncate().child(mono(
                    t,
                    shown.clone(),
                    13.,
                    t.ui.text_strong,
                )))
                .child(btn(
                    state_entity,
                    t,
                    "cloud-address-copy",
                    if copied {
                        words::COPIED.text()
                    } else {
                        words::COPY.text()
                    },
                    Some(if copied { "check" } else { "copy" }),
                    Btn::Outline,
                    "edit.copy_value",
                    json!({ "text": shown, "key": run }),
                )),
        )
        .child(
            div()
                .mt(px(22.))
                .flex()
                .gap(px(10.))
                .child(dialog_button(
                    state_entity,
                    t,
                    "cloud-open-imbrex",
                    words::OPEN_IMBREX.text(),
                    Btn::Outline,
                    (run, json!({ "what": "open_imbrex" })),
                ))
                .child(dialog_button(
                    state_entity,
                    t,
                    "cloud-invite",
                    words::INVITE_YOUR_TEAM.text(),
                    Btn::Primary,
                    (run, json!({ "what": "invite" })),
                )),
        );
    gpui::deferred(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(c(scrim))
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card),
    )
    .priority(3)
    .into_any_element()
}

/// The dialog over the window, while it is open.
pub fn dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let cs = &state.pdm.cloud;
    if !cs.open {
        return None;
    }
    let t = &state.theme;
    if let Some(address) = &cs.ready {
        return Some(done(state_entity, state, address));
    }
    let mut body = match cs.page {
        Page::Token => token_page(state_entity, state),
        Page::Where => where_page(state_entity, state),
        Page::You => you_page(state_entity, state),
        Page::Build => build_page(state_entity, state),
    };
    if let Some(e) = cs.error.as_ref() {
        body.push(
            div()
                .text_size(px(12.5))
                .text_color(c(t.ui.error))
                .child(e.render().into_owned())
                .into_any_element(),
        );
    }
    let b = |id: &'static str, label: &str, kind: Btn, what: &str| {
        btn(
            state_entity,
            t,
            id,
            label.to_owned(),
            None,
            kind,
            "pdm.cloud",
            json!({ "what": what }),
        )
        .into_any_element()
    };
    let mut buttons: Vec<AnyElement> = Vec::new();
    let mut foot: Option<AnyElement> = None;
    let sub = match cs.page {
        Page::Token => {
            buttons.push(b(
                "cloud-cancel",
                cad_words::app::CANCEL.text(),
                Btn::Outline,
                "close",
            ));
            buttons.push(match next_waits(state, Page::Token) {
                Some(why) => btn_off(
                    t,
                    "cloud-next",
                    words::NEXT.text(),
                    None,
                    why.render().into_owned(),
                )
                .into_any_element(),
                None => b("cloud-next", words::NEXT.text(), Btn::Primary, "next"),
            });
            foot = Some(
                crate::pdm_ways_views::link(
                    state_entity,
                    t,
                    "cloud-own-server",
                    words::USE_ANOTHER_PROVIDER_OR_SERVER_INSTEAD.text(),
                    ("pdm.own", json!({ "what": "open" })),
                )
                .into_any_element(),
            );
            Some(words::RUNS_IN_YOUR_DIGITALOCEAN_ACCOUNT.text())
        }
        Page::Where => {
            buttons.push(b("cloud-back", words::BACK.text(), Btn::Outline, "back"));
            buttons.push(match next_waits(state, Page::Where) {
                Some(why) => btn_off(
                    t,
                    "cloud-next",
                    words::NEXT.text(),
                    None,
                    why.render().into_owned(),
                )
                .into_any_element(),
                None => b("cloud-next", words::NEXT.text(), Btn::Primary, "next"),
            });
            foot = Some(cost(t, &state.cloud_choices()));
            None
        }
        Page::You => {
            buttons.push(b("cloud-back", words::BACK.text(), Btn::Outline, "back"));
            buttons.push(match state.cloud_refused(Page::You) {
                Some(why) => btn_off(
                    t,
                    "cloud-build",
                    words::BUILD_IT.text(),
                    None,
                    why.render().into_owned(),
                )
                .into_any_element(),
                None => b("cloud-build", words::BUILD_IT.text(), Btn::Primary, "build"),
            });
            None
        }
        Page::Build => {
            if cs.build().as_ref().is_some_and(|b| b.failed().is_some()) {
                buttons.push(b("cloud-retry", words::RETRY.text(), Btn::Outline, "retry"));
            }
            buttons.push(b("cloud-close", words::CLOSE.text(), Btn::Outline, "close"));
            foot = cs.choices.as_ref().map(|c0| {
                div()
                    .child(words::billing_has_started_c0_a_month(&monthly(c0)).to_string())
                    .into_any_element()
            });
            Some(words::ABOUT_FOUR_MINUTES.text())
        }
    };
    Some(guided(
        t,
        Guided {
            id: "cloud-dialog",
            width: 720.,
            figure: host_figure(t, Host::Cloud, 52.).into_any_element(),
            title: words::SET_UP_IN_THE_CLOUD.text().into(),
            sub: sub.map(str::to_owned),
            steps: Some(steps(t, cs.page)),
            body,
            foot,
            buttons,
            danger: false,
        },
    ))
}
