//! Set Up in the Cloud. The guided dialog every way in is drawn in
//! (`pdm_ways_views::guided`), its steps in the header, then the
//! build, then Imbrex is running. Views only: the state and commands are
//! `pdm_cloud`, the plan and the run `pdm-cloud`.
//!
//! The questions come first and the token last, so that it is asked for only
//! what the answers need.

use crate::app_state::AppState;
use crate::kit::{c, ic};
use crate::pdm_cloud::{
    CONFIRM, DOMAIN, EMAIL, NAME, ORG, PASSWORD, PROJECT, Page, TOKEN, TokenSays,
};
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
use pdm_cloud::choices::{
    DATABASE_PRICE, SERVER_PRICE, SPACES_PRICE, Scope, allows, monthly, scopes,
};
use pdm_cloud::run::StepState;
use pdm_cloud::{Database, Files, Part, REGIONS, StepKind};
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

/// The header's steps, those passed ticked.
fn steps(t: &Theme, page: Page) -> AnyElement {
    step_marks(
        t,
        &[
            words::SERVER.text(),
            words::ADDRESS.text(),
            words::YOU.text(),
            words::TOKEN.text(),
            words::BUILD.text(),
        ],
        page.number(),
    )
}

/// A guided dialog's steps in its header, numbered from 1, those before
/// `now` ticked (Set Up in the Cloud's five, on This Computer's two).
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

/// A page's question, and a line under it.
fn question(t: &Theme, ask: &str, line: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(15.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(ask.to_owned()),
        )
        .child(hint(t, line))
}

/// A card's ground: ringed and tinted while it is chosen.
fn card(t: &Theme, id: &'static str, on: bool) -> gpui::Stateful<Div> {
    let d = div()
        .id(id)
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(10.))
        .border_1();
    if on {
        d.bg(c(t.ui.accent_bg)).border_color(c(t.ui.accent))
    } else {
        d.bg(c(t.ui.bg_base)).border_color(c(t.ui.border))
    }
}

/// A part of the server to have or not: what it is, what it is for and what it
/// costs. A click puts it in or takes it out (`run`); without one, it is always
/// in.
struct Choosable<'a> {
    id: &'static str,
    icon: &'a str,
    name: String,
    text: String,
    price: String,
    on: bool,
    run: Option<serde_json::Value>,
}

fn part_card(state_entity: &Entity<AppState>, t: &Theme, p: Choosable) -> AnyElement {
    let mark = if p.run.is_none() {
        div().child(ic("check", 15., t.ui.accent))
    } else {
        let d = div()
            .size(px(17.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(5.))
            .border_1();
        if p.on {
            d.bg(c(t.ui.accent)).border_color(c(t.ui.accent)).child(ic(
                "check",
                12.,
                t.ui.accent_fg,
            ))
        } else {
            d.border_color(c(t.ui.border_strong))
        }
    };
    let optional = p.run.is_some();
    let el = card(t, p.id, p.on)
        .p(px(15.))
        .gap(px(6.))
        .child(
            div()
                .h(px(24.))
                .flex()
                .items_center()
                .justify_between()
                .child(ic(
                    p.icon,
                    22.,
                    if p.on { t.ui.accent } else { t.ui.text_muted },
                ))
                .child(mark),
        )
        .child(
            div()
                .mt(px(4.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(p.name),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(if optional {
                            words::OPTIONAL.text()
                        } else {
                            words::REQUIRED.text()
                        }),
                ),
        )
        .child(hint(t, p.text).text_color(c(t.ui.text)).flex_1())
        .child(
            div()
                .mt(px(8.))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(p.price),
        );
    match p.run {
        Some(args) => el
            .cursor_pointer()
            .when(!p.on, |d| d.hover(|s| s.bg(c(t.ui.bg_hover))))
            .on_click(crate::kit::command(state_entity, "pdm.cloud", args))
            .into_any_element(),
        None => el.into_any_element(),
    }
}

/// What the server has: itself, and the two options beside it.
fn server_page(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let cs = &state.pdm.cloud;
    let (db, files) = (cs.database == Database::Managed, cs.files == Files::Spaces);
    let more = |p: &pdm_cloud::choices::Price| words::plus_usd_a_month(&p.usd).to_string();
    let cards = div()
        .flex()
        .gap(px(12.))
        .child(part_card(
            state_entity,
            t,
            Choosable {
                id: "cloud-card-server",
                icon: "server",
                name: words::IMBREX_SERVER.text().into(),
                text: words::RUNS_IMBREX_FOR_YOUR_WHOLE_TEAM.text().into(),
                price: words::c0_a_month(&SERVER_PRICE.usd).to_string(),
                on: true,
                run: None,
            },
        ))
        .child(part_card(
            state_entity,
            t,
            Choosable {
                id: "cloud-card-database",
                icon: "database",
                name: words::MANAGED_DATABASE.text().into(),
                text: words::KEEPS_THE_DATABASE_ON_ITS_OWN_SERVER.text().into(),
                price: more(&DATABASE_PRICE),
                on: db,
                run: Some(json!({
                    "what": "database",
                    "value": if db { "server" } else { "managed" },
                })),
            },
        ))
        .child(part_card(
            state_entity,
            t,
            Choosable {
                id: "cloud-card-files",
                icon: "box",
                name: words::SPACES_STORAGE.text().into(),
                text: words::KEEPS_YOUR_FILES_APART_FROM_THE_SERVER.text().into(),
                price: more(&SPACES_PRICE),
                on: files,
                run: Some(json!({
                    "what": "files",
                    "value": if files { "server" } else { "spaces" },
                })),
            },
        ));
    let mut out = Vec::new();
    // a build the app was quit during: Build It carries on with it
    if cs.resumed {
        out.push(
            billed(
                state_entity,
                t,
                "cloud-delete-unfinished",
                words::SETUP_WAS_NOT_FINISHED_BUILD_IT.text().into(),
                json!({}),
            )
            .into_any_element(),
        );
    }
    // one set up before, and no longer in use
    if let Some(s) = state.cloud_server_left() {
        out.push(
            billed(
                state_entity,
                t,
                "cloud-delete-left",
                words::what_was_set_up_for_org_is_still(&s.org).to_string(),
                json!({ "server": s.address }),
            )
            .into_any_element(),
        );
    }
    out.push(
        question(
            t,
            words::WHAT_SHOULD_YOUR_SERVER_HAVE.text(),
            words::THE_SERVER_ALONE_IS_ENOUGH.text(),
        )
        .into_any_element(),
    );
    out.push(cards.into_any_element());
    out.push(
        div()
            .flex()
            .child(crate::pdm_ways_views::link(
                state_entity,
                t,
                "cloud-own-server",
                words::USE_ANOTHER_PROVIDER_OR_SERVER_INSTEAD.text(),
                ("pdm.own", json!({ "what": "open" })),
            ))
            .into_any_element(),
    );
    out
}

/// What a scope is for, in the user's words.
fn scope_for(on: &str) -> &'static str {
    match on {
        "droplet" => words::FOR_THE_SERVER.text(),
        "reserved_ip" => words::FOR_ITS_ADDRESS.text(),
        "firewall" => words::FOR_ITS_FIREWALL.text(),
        "database" => words::FOR_THE_DATABASE.text(),
        "spaces_key" => words::FOR_THE_FILES.text(),
        "domain" => words::FOR_THE_DNS_RECORD.text(),
        _ => "",
    }
}

/// The scopes a token needs, each with what it is for; those the pasted one
/// does not have in the error's colour. `marked`, the delete scopes stand out:
/// they are there because the user asked for them.
pub(crate) fn scope_table(t: &Theme, needs: &[Scope], says: &TokenSays, marked: bool) -> Div {
    let has = match says {
        TokenSays::Allows(has) => Some(has.as_slice()),
        _ => None,
    };
    let mut table = div()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border));
    for (i, s) in needs.iter().enumerate() {
        let lacks = |may: &str| has.is_some_and(|h| !allows(h, s.on, may));
        let mut may = div().flex_1().min_w_0().flex().gap(px(7.));
        for (k, m) in s.may.iter().enumerate() {
            let last = k + 1 == s.may.len();
            let col = if lacks(m) {
                t.ui.error
            } else if marked && *m == "delete" && s.on != "spaces_key" {
                t.ui.accent
            } else {
                t.ui.text_strong
            };
            may = may.child(
                div()
                    .flex()
                    .items_center()
                    .when(lacks(m), |d| {
                        d.child(div().pr(px(3.)).child(ic("x", 11., t.ui.error)))
                    })
                    .child(mono(t, (*m).to_owned(), 12., col))
                    .when(!last, |d| {
                        let comma = cad_words::app::LIST_SEPARATOR.text().trim_end();
                        d.child(mono(t, comma.to_owned(), 12., t.ui.text_muted))
                    }),
            );
        }
        let any = s.may.iter().any(|m| lacks(m));
        table = table.child(
            div()
                .h(px(31.))
                .px(px(14.))
                .flex()
                .items_center()
                .when(i > 0, |d| d.border_t_1().border_color(c(t.ui.border)))
                .child(div().w(px(116.)).flex_none().child(mono(
                    t,
                    s.on.to_owned(),
                    12.,
                    if any { t.ui.error } else { t.ui.text_strong },
                )))
                .child(may)
                .child(
                    div()
                        .w(px(158.))
                        .flex_none()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(scope_for(s.on)),
                ),
        );
    }
    table
}

/// What DigitalOcean says of the token, under its field.
pub(crate) fn token_says(
    state_entity: &Entity<AppState>,
    t: &Theme,
    says: &TokenSays,
    wrong: Option<cad_words::Text>,
    command: &'static str,
) -> Div {
    let row = |icon: &str, col: cad_theme::Rgba, text: String| {
        div()
            .mt(px(8.))
            .flex()
            .items_center()
            .gap(px(7.))
            .child(ic(icon, 13., col))
            .child(
                div()
                    .min_w_0()
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    .text_color(c(col))
                    .child(text),
            )
    };
    let Some(why) = wrong else {
        return row(
            "check",
            t.ui.success,
            words::THE_TOKEN_HAS_EVERYTHING.text().into(),
        );
    };
    let why = why.render().into_owned();
    match says {
        TokenSays::Asking => row("spinner", t.ui.text_muted, why),
        TokenSays::Failed(_) => row("x", t.ui.error, why).child(crate::pdm_ways_views::link(
            state_entity,
            t,
            "cloud-token-again",
            words::TRY_AGAIN.text(),
            (command, json!({ "what": "ask" })),
        )),
        _ => row("x", t.ui.error, why),
    }
}

/// Something that is in the account and billed, and the way to delete it.
fn billed(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    text: String,
    args: serde_json::Value,
) -> Div {
    div()
        .p(px(12.))
        .flex()
        .items_center()
        .gap(px(12.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.warning_bg))
        .border_1()
        .border_color(c(t.ui.warning.with_alpha(0.5)))
        .child(div().flex_1().min_w_0().child(hint(t, text)))
        .child(
            crate::pdm_ways_views::link(
                state_entity,
                t,
                id,
                words::DELETE_EVERYTHING_ASKS.text(),
                ("pdm.cloud_delete", args),
            )
            .flex_none(),
        )
}

/// One of the token page's steps: its mark, title and line, a button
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
    let opened = cs.opened || !state.pdm.view.text(TOKEN).trim().is_empty();
    // made and pasted once it is one that can be built with
    let wrong = state.cloud_token_wrong();
    let token = wrong.is_none();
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
                    .child(scope_table(
                        t,
                        &scopes(&state.cloud_choices()),
                        &cs.token,
                        cs.delete_later,
                    ))
                    .into_any_element(),
            ),
            None,
            false,
        ))
        .child(token_step(
            t,
            3,
            token,
            false,
            words::PASTE_IT_HERE.text(),
            Some(
                div()
                    .child(
                        input(state_entity, state, TOKEN, words::DOP_V1.text(), None, 1)
                            .h(px(36.))
                            .px(px(12.))
                            .text_size(px(13.5))
                            .font_family(crate::assets::MONO)
                            .rounded(crate::kit::radius(7.)),
                    )
                    .children(
                        (!state.pdm.view.text(TOKEN).trim().is_empty())
                            .then(|| token_says(state_entity, t, &cs.token, wrong, "pdm.cloud")),
                    )
                    .into_any_element(),
            ),
            None,
            true,
        ));
    vec![
        delete_later(state_entity, t, cs.delete_later),
        steps.into_any_element(),
    ]
}

/// Whether the token may delete the server later: first on the page, since it
/// says which scopes to choose.
fn delete_later(state_entity: &Entity<AppState>, t: &Theme, on: bool) -> AnyElement {
    let st = state_entity.clone();
    card(t, "cloud-delete-later", on)
        .px(px(14.))
        .py(px(11.))
        .flex_row()
        .items_center()
        .gap(px(14.))
        .cursor_pointer()
        .when(!on, |d| d.hover(|s| s.bg(c(t.ui.bg_hover))))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(words::LET_THE_APP_DELETE_THE_SERVER_LATER.text()),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(c(t.ui.text_muted))
                                .child(words::OPTIONAL.text()),
                        ),
                )
                .child(hint(t, words::ADDS_THE_DELETE_SCOPES.text())),
        )
        .child(
            crate::controls::switch("cloud-delete-later-switch", t, on, move |v, _, cx| {
                cx.stop_propagation();
                st.update(cx, |s, cx| {
                    s.run("pdm.cloud", json!({ "what": "delete_later", "value": v }));
                    cx.notify();
                })
            })
            .flex_none(),
        )
        .on_click(crate::kit::command(
            state_entity,
            "pdm.cloud",
            json!({ "what": "delete_later" }),
        ))
        .into_any_element()
}

/// One of two answers, as a card.
fn answer(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    name: &str,
    line: &str,
    on: bool,
    args: serde_json::Value,
) -> AnyElement {
    let ring = div().size(px(15.)).flex_none().rounded_full();
    let ring = if on {
        ring.border_4().border_color(c(t.ui.accent))
    } else {
        ring.border_1().border_color(c(t.ui.border_strong))
    };
    card(t, id, on)
        .px(px(14.))
        .py(px(12.))
        .gap(px(3.))
        .cursor_pointer()
        .when(!on, |d| d.hover(|s| s.bg(c(t.ui.bg_hover))))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(name.to_owned())
                .child(ring),
        )
        .child(hint(t, line))
        .on_click(crate::kit::command(state_entity, "pdm.cloud", args))
        .into_any_element()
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
                .child(region.name.text())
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
    let domain = input(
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
    .rounded(crate::kit::radius(7.));
    let dns = div()
        .flex()
        .gap(px(12.))
        .child(answer(
            state_entity,
            t,
            "cloud-dns-auto",
            words::ADD_IT_FOR_ME.text(),
            words::FOR_A_DOMAIN_MANAGED_IN_DIGITALOCEAN.text(),
            !cs.own_dns,
            json!({ "what": "dns", "value": "auto" }),
        ))
        .child(answer(
            state_entity,
            t,
            "cloud-dns-own",
            words::ILL_ADD_IT_MYSELF.text(),
            words::FOR_ANY_OTHER_DOMAIN.text(),
            cs.own_dns,
            json!({ "what": "dns", "value": "own" }),
        ));
    vec![
        question(
            t,
            words::WHERE_SHOULD_THE_SERVER_RUN.text(),
            words::CHOOSE_THE_REGION_NEAREST_YOUR_TEAM.text(),
        )
        .into_any_element(),
        rows.into_any_element(),
        question(
            t,
            words::WHAT_ADDRESS_SHOULD_THE_SERVER_HAVE.text(),
            words::A_DOMAIN_OR_SUBDOMAIN_THAT_YOU_OWN.text(),
        )
        .mt(px(6.))
        .into_any_element(),
        domain.into_any_element(),
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(label(t, words::DNS_RECORD.text()))
            .child(dns)
            .into_any_element(),
    ]
}

/// What it comes to a month, in the footer, and how far that is to be trusted:
/// DigitalOcean's API has the server's price alone, and only with a token.
fn cost(t: &Theme, c0: &pdm_cloud::Choices) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(1.))
        .child(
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
                        .text_size(px(12.5))
                        .child(words::BILLED_BY_DIGITALOCEAN.text()),
                ),
        )
        .child(words::PRICES_ARE_APPROXIMATE.text())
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

/// Your turn: the DNS record to add, or to put in place of the one the name has
/// (`elsewhere`), while the build goes on or waits for it.
fn your_turn(
    state_entity: &Entity<AppState>,
    t: &Theme,
    domain: &str,
    ip: &str,
    elsewhere: bool,
    copied: bool,
) -> Div {
    let (title, line) = if elsewhere {
        (
            words::REPLACE_THE_DNS_RECORD.text(),
            words::domain_already_has_a_dns_record(&domain).to_string(),
        )
    } else {
        (
            words::ADD_THIS_DNS_RECORD.text(),
            words::ADD_IT_WHERE_YOU_MANAGE_YOUR.text().to_owned(),
        )
    };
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
                .child(title),
        )
        .child(hint(t, line))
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
/// failed, a ring waiting), its title and its time. `about` is how long it
/// takes, said beside the title until it is done.
pub(crate) fn step_row(t: &Theme, title: &str, st: &StepState, about: Option<&str>) -> Div {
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
    let about = about.filter(|_| waiting || matches!(st, StepState::Running { .. }));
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
                .flex()
                .items_baseline()
                .gap(px(8.))
                .child(
                    div()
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
                .children(about.map(|a| {
                    div()
                        .flex_none()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(a.to_owned())
                })),
        )
        .child(
            div()
                .text_size(px(12.5))
                .text_color(c(t.ui.text_muted))
                .child(time),
        )
}

/// A part of the step under way, under it: done, being done or to come.
fn part_row(t: &Theme, part: Part, at: std::cmp::Ordering) -> Div {
    use std::cmp::Ordering;
    let text = match part {
        Part::Create => words::PART_CREATING.text().to_owned(),
        Part::Start => words::PART_STARTING.text().to_owned(),
        Part::Attach => words::PART_ATTACHING_ITS_ADDRESS.text().to_owned(),
        Part::Firewall => words::PART_SETTING_THE_FIREWALL_RULES.text().to_owned(),
        Part::StartUp => words::PART_WAITING_FOR_IT_TO_START_UP.text().to_owned(),
        Part::Download { of: 0, .. } => words::PART_DOWNLOADING.text().to_owned(),
        Part::Download { done, of } => words::part_downloading_done_of(&done, &of).to_string(),
        Part::Database => words::PART_STARTING_THE_DATABASE.text().to_owned(),
        Part::Program => words::PART_STARTING_IMBREX.text().to_owned(),
        // never listed: the DNS step says it
        Part::Name => words::WAITING_FOR_THE_RECORD.text().to_owned(),
    };
    let (mark, col) = match at {
        Ordering::Less => (
            ic("check", 11., t.ui.success).into_any_element(),
            t.ui.text_muted,
        ),
        Ordering::Equal => (dot(t.ui.accent).into_any_element(), t.ui.text_strong),
        Ordering::Greater => (dot(t.ui.border_strong).into_any_element(), t.ui.text_faint),
    };
    div()
        .h(px(22.))
        .pl(px(26.))
        .flex()
        .items_center()
        .gap(px(10.))
        .text_size(px(12.))
        .child(div().w(px(12.)).flex().justify_center().child(mark))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c(col))
                .child(text),
        )
}

fn dot(col: cad_theme::Rgba) -> Div {
    div().size(px(5.)).rounded_full().bg(c(col))
}

/// A step's reason for failing, under it.
pub(crate) fn step_failed(t: &Theme, why: &cad_words::Text) -> Div {
    div()
        .pl(px(26.))
        .pb(px(6.))
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(c(t.ui.error))
        .child(why.render().into_owned())
}

/// How long a step takes, for those that take long enough to wonder. The server
/// and the install as timed on DigitalOcean (40 seconds, and 60 to 75); the
/// database as DigitalOcean's guide says.
fn takes(kind: StepKind) -> Option<&'static str> {
    match kind {
        StepKind::Database => Some(words::TAKES_FIVE_MINUTES_OR_MORE.text()),
        StepKind::Server => Some(words::TAKES_ABOUT_A_MINUTE.text()),
        StepKind::Install => Some(words::TAKES_ONE_TO_TWO_MINUTES.text()),
        _ => None,
    }
}

fn build_page(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let cs = &state.pdm.cloud;
    let Some(b) = cs.build() else {
        return Vec::new();
    };
    let mut list = div().flex().flex_col();
    for (step, st) in &b.steps {
        list = list.child(step_row(t, &step.title.render(), st, takes(step.kind)));
        if let StepState::Failed(why) = st {
            list = list.child(step_failed(t, why));
        }
        // what it is doing now, while it runs
        if let (StepState::Running { .. }, Some(now), Some(c0)) = (st, b.now, &cs.choices) {
            let parts = Part::all(step.kind, c0);
            if let Some(at) = parts.iter().position(|p| p.same(now)) {
                for (i, p) in parts.iter().enumerate() {
                    let shown = if i == at { now } else { *p };
                    list = list.child(part_row(t, shown, i.cmp(&at)));
                }
            }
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
                b.elsewhere,
                state.just_copied("cloud-dns"),
            )));
        }
    }
    let mut out = vec![list.into_any_element()];
    if b.failed().is_some() && state.cloud_made().anything() {
        out.push(hint(t, words::WHAT_WAS_CREATED_IS_STILL_IN_YOUR.text()).into_any_element());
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
        Page::Server => server_page(state_entity, state),
        Page::Where => where_page(state_entity, state),
        Page::You => you_page(state_entity, state),
        Page::Token => token_page(state_entity, state),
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
    let foot: Option<AnyElement>;
    // the page's main button: greyed, saying why, until it can be gone on from
    let main = |id: &'static str, label: &str, what: &str| match state.cloud_refused(cs.page) {
        Some(why) => {
            btn_off(t, id, label.to_owned(), None, why.render().into_owned()).into_any_element()
        }
        None => b(id, label, Btn::Primary, what),
    };
    let sub = match cs.page {
        Page::Server => {
            buttons.push(b(
                "cloud-cancel",
                cad_words::app::CANCEL.text(),
                Btn::Outline,
                "close",
            ));
            buttons.push(main("cloud-next", words::NEXT.text(), "next"));
            foot = Some(cost(t, &state.cloud_choices()));
            Some(words::RUNS_IN_YOUR_DIGITALOCEAN_ACCOUNT.text())
        }
        Page::Where | Page::You | Page::Token => {
            buttons.push(b("cloud-back", words::BACK.text(), Btn::Outline, "back"));
            buttons.push(if cs.page == Page::Token {
                main("cloud-build", words::BUILD_IT.text(), "build")
            } else {
                main("cloud-next", words::NEXT.text(), "next")
            });
            foot = Some(cost(t, &state.cloud_choices()));
            Some(words::RUNS_IN_YOUR_DIGITALOCEAN_ACCOUNT.text())
        }
        Page::Build => {
            let failed = cs.build().as_ref().is_some_and(|b| b.failed().is_some());
            let retry = || b("cloud-retry", words::RETRY.text(), Btn::Primary, "retry");
            if state.cloud_undecided() {
                // no Close: what is billed is deleted or gone on with
                let label = if state.cloud_token_deletes() {
                    words::CANCEL_AND_DELETE
                } else {
                    words::CANCEL_AND_DELETE_ASKS
                };
                buttons.push(b("cloud-delete", label.text(), Btn::Danger, "delete"));
                buttons.push(retry());
            } else {
                buttons.push(b("cloud-close", words::CLOSE.text(), Btn::Outline, "close"));
                if failed {
                    buttons.push(b("cloud-again", words::BACK.text(), Btn::Outline, "again"));
                    buttons.push(retry());
                }
            }
            foot = cs.choices.as_ref().filter(|_| !failed).map(|c0| {
                div()
                    .child(words::billing_has_started_c0_a_month(&monthly(c0)).to_string())
                    .into_any_element()
            });
            let database = cs
                .choices
                .as_ref()
                .is_some_and(|c0| c0.database == Database::Managed);
            Some(if database {
                words::EIGHT_MINUTES_OR_MORE.text()
            } else {
                words::TWO_TO_THREE_MINUTES.text()
            })
        }
    };
    Some(guided(
        t,
        Guided {
            id: "cloud-dialog",
            width: 760.,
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
