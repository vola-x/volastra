//! Set Up on Your Own Server's dialog: Install, the commands to run on
//! the server and its address and setup code; then You, the
//! organisation and the account (Set Up on This Computer's fields); then Imbrex is running, the cloud's card. Views only: the
//! state and commands are `pdm_own`.

use crate::app_state::AppState;
use crate::kit::c;
use crate::pdm_cloud_views::{done_card, field, hint, step_marks, token_step};
use crate::pdm_marks::{Btn, btn, btn_off, input, mono};
use crate::pdm_own::{ADDRESS, CODE, EMAIL, NAME, ORG, OwnPage, PASSWORD, commands};
use crate::pdm_ways::Host;
use crate::pdm_ways_views::{Guided, guided, host_figure, link};
use cad_theme::Theme;
use cad_words::ui::pdm_own_views as words;
use gpui::{AnyElement, Entity, IntoElement, ParentElement, Styled, div, px};
use serde_json::json;

/// The commands, in monospace.
fn code_box(t: &Theme, text: &str) -> gpui::Div {
    let mut lines = div()
        .w_full()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border));
    for l in text.lines() {
        // a long line wraps: Copy takes the commands as they are
        lines = lines.child(
            div()
                .min_w_0()
                .child(mono(t, l.to_owned(), 12., t.ui.text_strong)),
        );
    }
    lines
}

/// Install: the commands, then its address and code.
fn install_page(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let typed = state.pdm.view.text(ADDRESS).to_owned();
    let copied = state.just_copied("own-commands");
    let shown = commands(&typed);
    let connect = !typed.trim().is_empty();
    let steps = div()
        .flex()
        .flex_col()
        .child(token_step(
            t,
            1,
            connect,
            !connect,
            words::RUN_THIS_ON_THE_SERVER.text(),
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(code_box(t, &shown))
                    .child(hint(t, words::IT_PRINTS_A_SETUP_CODE.text()))
                    .into_any_element(),
            ),
            Some(
                btn(
                    state_entity,
                    t,
                    "own-copy",
                    if copied {
                        words::COPIED.text()
                    } else {
                        words::COPY.text()
                    },
                    Some(if copied { "check" } else { "copy" }),
                    Btn::Primary,
                    "edit.copy_value",
                    json!({ "text": shown, "key": "own-commands" }),
                )
                .into_any_element(),
            ),
            false,
        ))
        .child(token_step(
            t,
            2,
            false,
            connect,
            words::ENTER_ITS_ADDRESS_AND_SETUP_CODE.text(),
            Some(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(
                        div().flex_1().min_w_0().child(
                            input(
                                state_entity,
                                state,
                                ADDRESS,
                                words::ITS_ADDRESS.text(),
                                None,
                                1,
                            )
                            .h(px(34.))
                            .px(px(10.))
                            .text_size(px(13.))
                            .rounded(crate::kit::radius(7.))
                            .font_family(crate::assets::MONO),
                        ),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            input(
                                state_entity,
                                state,
                                CODE,
                                words::THE_SETUP_CODE.text(),
                                None,
                                1,
                            )
                            .h(px(34.))
                            .px(px(10.))
                            .text_size(px(13.))
                            .rounded(crate::kit::radius(7.))
                            .font_family(crate::assets::MONO),
                        ),
                    )
                    .into_any_element(),
            ),
            None,
            false,
        ))
        .child(token_step(
            t,
            3,
            false,
            false,
            words::CREATE_YOUR_ORGANISATION_AND_ACCOUNT.text(),
            None,
            None,
            true,
        ));
    vec![steps.into_any_element()]
}

/// You: the organisation and the first admin, Set Up on This Computer's
/// fields.
fn you_page(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    vec![
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(field(
                state_entity,
                state,
                words::ORGANISATION.text(),
                ORG,
                words::YOUR_TEAM_YOUR_COMPANY_OR_JUST.text(),
                false,
            ))
            .into_any_element(),
        div()
            .flex()
            .gap(px(14.))
            .child(field(
                state_entity,
                state,
                words::YOUR_NAME.text(),
                NAME,
                words::NAME.text(),
                false,
            ))
            .child(field(
                state_entity,
                state,
                words::EMAIL.text(),
                EMAIL,
                "you@example.com",
                false,
            ))
            .into_any_element(),
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(field(
                state_entity,
                state,
                words::PASSWORD.text(),
                PASSWORD,
                words::AT_LEAST_8_CHARACTERS.text(),
                false,
            ))
            .into_any_element(),
    ]
}

/// The dialog over the window, while it is open.
pub fn dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let o = &state.pdm.own;
    if !o.open {
        return None;
    }
    let t = &state.theme;
    if let Some((org, address)) = &o.ready {
        return Some(done_card(
            state_entity,
            state,
            Host::Cloud,
            &words::org_on_your_server(&org).to_string(),
            address,
            "pdm.own",
        ));
    }
    let mut body = match o.page {
        OwnPage::Install => install_page(state_entity, state),
        OwnPage::You => you_page(state_entity, state),
    };
    if let Some(e) = &o.error {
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
            "pdm.own",
            json!({ "what": what }),
        )
        .into_any_element()
    };
    let mut buttons = Vec::new();
    let (foot, now) = match o.page {
        OwnPage::Install => {
            buttons.push(b(
                "own-cancel",
                cad_words::app::CANCEL.text(),
                Btn::Outline,
                "close",
            ));
            buttons.push(match state.own_next_waits() {
                Some(why) => btn_off(
                    t,
                    "own-next",
                    words::NEXT.text(),
                    None,
                    why.render().into_owned(),
                )
                .into_any_element(),
                None => b("own-next", words::NEXT.text(), Btn::Primary, "next"),
            });
            let foot = link(
                state_entity,
                t,
                "own-digitalocean",
                words::USE_DIGITALOCEAN_INSTEAD.text(),
                ("pdm.own", json!({ "what": "digitalocean" })),
            )
            .into_any_element();
            let typed = !state.pdm.view.text(ADDRESS).trim().is_empty();
            (Some(foot), if typed { 2 } else { 1 })
        }
        OwnPage::You => {
            buttons.push(b("own-back", words::BACK.text(), Btn::Outline, "back"));
            buttons.push(match state.own_go_waits() {
                Some(why) => btn_off(
                    t,
                    "own-go",
                    words::SET_UP.text(),
                    None,
                    why.render().into_owned(),
                )
                .into_any_element(),
                None => b("own-go", words::SET_UP.text(), Btn::Primary, "go"),
            });
            (None, 3)
        }
    };
    Some(guided(
        t,
        Guided {
            id: "own-dialog",
            width: 640.,
            figure: host_figure(t, Host::Cloud, 52.).into_any_element(),
            title: words::SET_UP_ON_A_LINUX_SERVER.text().into(),
            sub: Some(words::ANY_MACHINE_WITH_DOCKER.text().into()),
            steps: Some(step_marks(
                t,
                &[
                    words::INSTALL.text(),
                    words::CONNECT.text(),
                    words::YOU.text(),
                ],
                now,
            )),
            body,
            foot,
            buttons,
            danger: false,
        },
    ))
}
