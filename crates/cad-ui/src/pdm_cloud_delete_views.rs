//! Delete Everything and Delete Server…, for a server set up in the cloud:
//! what will be deleted and, where no token may, the steps to make one; then
//! the deletion. Views only: the state and commands are `pdm_cloud_delete`.

use crate::app_state::AppState;
use crate::kit::c;
use crate::pdm_cloud_delete::{CloudDelete, DELETE_ORG, DELETE_TOKEN, Kept};
use crate::pdm_cloud_views::{
    hint, label, scope_table, step_failed, step_row, token_says, token_step,
};
use crate::pdm_marks::{Btn, btn, btn_off, input, mono};
use crate::pdm_ways::Host;
use crate::pdm_ways_views::{Guided, danger_button, dialog_button, guided, host_figure, link};
use cad_brand::PDM_ID;
use cad_theme::Theme;
use cad_words::ui::pdm_cloud_delete_views as words;
use cad_words::ui::pdm_cloud_views as setup;
use gpui::{AnyElement, Div, Entity, IntoElement, ParentElement, Styled, div, px};
use pdm_cloud::choices::delete_scopes;
use pdm_cloud::delete::{Thing, things};
use pdm_cloud::{REGIONS, StepState};
use serde_json::json;

const WIDTH: f32 = 680.;

/// The dialog over the window, while it is open.
pub fn dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let d = state.pdm.cloud_delete.as_ref().filter(|d| d.open)?;
    Some(if d.run.is_some() {
        progress(state_entity, state, d)
    } else {
        ask(state_entity, state, d)
    })
}

fn button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    text: &str,
    kind: Btn,
    what: &str,
) -> AnyElement {
    dialog_button(
        state_entity,
        t,
        id,
        text,
        kind,
        ("pdm.cloud_delete", json!({ "what": what })),
    )
}

/// What is deleted: each thing, and which one it is.
fn made_list(t: &Theme, d: &CloudDelete) -> Div {
    let m = &d.made;
    let mut list = div()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border));
    for (i, thing) in things(m).into_iter().enumerate() {
        let (name, which) = match thing {
            Thing::Server => (
                setup::SERVER,
                REGIONS
                    .iter()
                    .find(|r| r.slug == d.region)
                    .map(|r| r.name)
                    .map_or_else(
                        || PDM_ID.to_owned(),
                        |region| words::name_in_region(&PDM_ID, region).to_string(),
                    ),
            ),
            Thing::Address => (setup::ADDRESS, m.ip.clone().unwrap_or_default()),
            Thing::Firewall => (words::FIREWALL, PDM_ID.to_owned()),
            Thing::Record => (
                setup::DNS_RECORD,
                m.record.as_ref().map_or_else(String::new, |r| {
                    if r.name == "@" {
                        r.zone.clone()
                    } else {
                        format!("{}.{}", r.name, r.zone)
                    }
                }),
            ),
            Thing::Database => (words::DATABASE, PDM_ID.to_owned()),
            Thing::Files => (
                words::FILES,
                match m
                    .bucket
                    .as_ref()
                    .filter(|_| m.bucket_asked || m.bucket_made)
                {
                    Some(b) => words::the_spaces_bucket(b).to_string(),
                    None => words::A_SPACES_KEY.text().to_owned(),
                },
            ),
        };
        let row = div()
            .min_h(px(33.))
            .px(px(14.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(12.))
            .text_size(px(13.))
            .child(
                div()
                    .w(px(150.))
                    .flex_none()
                    .text_color(c(t.ui.text_strong))
                    .child(name.text()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(mono(t, which, 12.5, t.ui.text)),
            );
        list = list.child(if i > 0 {
            row.border_t_1().border_color(c(t.ui.border))
        } else {
            row
        });
    }
    list
}

/// The two steps to a token that may delete what was made, and no more.
fn token_steps(state_entity: &Entity<AppState>, state: &AppState, d: &CloudDelete) -> Div {
    let t = &state.theme;
    let wrong = state.cloud_delete_token_wrong();
    let typed = !state.pdm.view.text(DELETE_TOKEN).trim().is_empty();
    let good = wrong.is_none();
    div()
        .flex()
        .flex_col()
        .child(token_step(
            t,
            1,
            good,
            !good,
            words::MAKE_A_TOKEN_THAT_CAN_DELETE.text(),
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(hint(t, setup::API_GENERATE_NEW_TOKEN_WITH_THESE.text()))
                    .child(scope_table(t, &delete_scopes(&d.made), &d.says, false))
                    .into_any_element(),
            ),
            Some(
                btn(
                    state_entity,
                    t,
                    "cloud-delete-open-do",
                    setup::OPEN_DIGITALOCEAN.text(),
                    Some("window-out"),
                    Btn::Outline,
                    "pdm.cloud_delete",
                    json!({ "what": "open_digitalocean" }),
                )
                .into_any_element(),
            ),
            false,
        ))
        .child(token_step(
            t,
            2,
            good,
            false,
            setup::PASTE_IT_HERE.text(),
            Some(
                div()
                    .child(
                        input(
                            state_entity,
                            state,
                            DELETE_TOKEN,
                            setup::DOP_V1.text(),
                            None,
                            1,
                        )
                        .h(px(36.))
                        .px(px(12.))
                        .text_size(px(13.5))
                        .font_family(crate::assets::MONO)
                        .rounded(crate::kit::radius(7.)),
                    )
                    .children(
                        typed.then(|| {
                            token_says(state_entity, t, &d.says, wrong, "pdm.cloud_delete")
                        }),
                    )
                    .into_any_element(),
            ),
            None,
            true,
        ))
}

fn error(t: &Theme, d: &CloudDelete) -> Option<AnyElement> {
    d.error.as_ref().map(|e| {
        div()
            .text_size(px(12.5))
            .text_color(c(t.ui.error))
            .child(e.render().into_owned())
            .into_any_element()
    })
}

fn ask(state_entity: &Entity<AppState>, state: &AppState, d: &CloudDelete) -> AnyElement {
    let t = &state.theme;
    let mut body = vec![
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(label(t, words::ONLY_THESE_WILL_BE_DELETED.text()))
            .child(made_list(t, d))
            .into_any_element(),
    ];
    match d.kept {
        Kept::Looking => body.push(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(crate::kit::ic("spinner", 13., t.ui.text_muted))
                .child(hint(t, cad_words::ui::pdm_cloud::CHECKING_THE_TOKEN.text()))
                .into_any_element(),
        ),
        Kept::None => body.push(token_steps(state_entity, state, d).into_any_element()),
        Kept::Good(_) => {}
    }
    if d.holds_data() {
        body.push(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(label(t, &words::type_org_to_confirm(&d.org).to_string()))
                .child(
                    input(state_entity, state, DELETE_ORG, &d.org, None, 1)
                        .h(px(36.))
                        .px(px(12.))
                        .text_size(px(13.5))
                        .rounded(crate::kit::radius(7.)),
                )
                .into_any_element(),
        );
    }
    let in_use = d
        .server
        .as_ref()
        .is_some_and(|a| state.cloud_server_in_use().is_some_and(|s| s.address == *a));
    if !in_use {
        body.push(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(hint(t, words::DELETED_IT_ALREADY.text()))
                .child(link(
                    state_entity,
                    t,
                    "cloud-delete-forget",
                    setup::FORGET_IT.text(),
                    ("pdm.cloud_delete", json!({ "what": "forget" })),
                ))
                .into_any_element(),
        );
    }
    body.extend(error(t, d));
    let go = words::DELETE_EVERYTHING.text();
    guided(
        t,
        Guided {
            id: "cloud-delete",
            width: WIDTH,
            figure: host_figure(t, Host::Cloud, 52.).into_any_element(),
            title: words::DELETE_THE_CLOUD_SERVER.text().into(),
            sub: Some(
                if d.server.is_none() {
                    words::SETUP_WAS_NOT_FINISHED
                } else if d.made.droplet.is_none() {
                    words::THE_SERVER_ITSELF_IS_DELETED
                } else {
                    words::THIS_DELETES_EVERY_FILE
                }
                .text()
                .into(),
            ),
            steps: None,
            body,
            foot: (d.kept == Kept::None).then(|| {
                div()
                    .child(words::THE_TOKEN_IS_FORGOTTEN_AFTERWARDS.text())
                    .into_any_element()
            }),
            buttons: vec![
                button(
                    state_entity,
                    t,
                    "cloud-delete-cancel",
                    cad_words::app::CANCEL.text(),
                    Btn::Outline,
                    "close",
                ),
                match state.cloud_delete_refused() {
                    Some(why) => btn_off(
                        t,
                        "cloud-delete-go",
                        go.to_owned(),
                        None,
                        why.render().into_owned(),
                    )
                    .into_any_element(),
                    None => danger_button(
                        state_entity,
                        t,
                        "cloud-delete-go",
                        go,
                        ("pdm.cloud_delete", json!({ "what": "go" })),
                    ),
                },
            ],
            danger: true,
        },
    )
}

fn progress(state_entity: &Entity<AppState>, state: &AppState, d: &CloudDelete) -> AnyElement {
    let t = &state.theme;
    let Some(run) = d.deletion() else {
        return div().into_any_element();
    };
    let mut list = div().flex().flex_col();
    for (thing, st) in &run.steps {
        let about = (*thing == Thing::Address).then(|| words::CAN_TAKE_A_FEW_MINUTES.text());
        list = list.child(step_row(t, &thing.title().render(), st, about));
        if let StepState::Failed(why) = st {
            list = list.child(step_failed(t, why));
        }
    }
    let mut body = vec![list.into_any_element()];
    let failed = !run.running && run.failed();
    if d.over && d.made.record.is_none() && !d.domain.is_empty() {
        body.push(
            hint(t, words::if_you_added_a_dns_record(&d.domain).to_string()).into_any_element(),
        );
    }
    body.extend(error(t, d));
    let mut buttons = Vec::new();
    if failed {
        buttons.push(button(
            state_entity,
            t,
            "cloud-delete-token",
            words::USE_ANOTHER_TOKEN.text(),
            Btn::Outline,
            "another_token",
        ));
        buttons.push(button(
            state_entity,
            t,
            "cloud-delete-retry",
            setup::RETRY.text(),
            Btn::Outline,
            "retry",
        ));
    }
    buttons.push(button(
        state_entity,
        t,
        "cloud-delete-close",
        setup::CLOSE.text(),
        if d.over { Btn::Primary } else { Btn::Outline },
        "close",
    ));
    let (title, sub) = if d.over {
        (
            words::THE_CLOUD_SERVER_IS_DELETED,
            words::NOTHING_OF_IT_IS_LEFT,
        )
    } else if failed {
        (
            words::THE_SERVER_WAS_NOT_FULLY_DELETED,
            words::WHAT_IS_LEFT_IS_STILL_BILLED,
        )
    } else {
        (words::DELETING_THE_CLOUD_SERVER, words::KEEP_THE_APP_OPEN)
    };
    guided(
        t,
        Guided {
            id: "cloud-deleting",
            width: WIDTH,
            figure: host_figure(t, Host::Cloud, 52.).into_any_element(),
            title: title.text().into(),
            sub: Some(sub.text().into()),
            steps: None,
            body,
            foot: (!d.over && !failed).then(|| {
                div()
                    .child(words::BILLING_STOPS_ONCE.text())
                    .into_any_element()
            }),
            buttons,
            danger: false,
        },
    )
}
