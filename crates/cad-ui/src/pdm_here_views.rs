//! Set Up on This Computer's dialog. The guided dialog every way in is
//! drawn in, its two steps in the header: You, then Set up, then Imbrex
//! is running. Views only: the state and commands are `pdm_here`, the
//! engine and the compose `pdm_cloud::here`.
//!
//! An engine installed and not running has no board, nor has one that
//! refuses this account: its Your turn starts it, or says what lets the
//! account in, in LocalEngine's words and look.

use crate::app_state::AppState;
use crate::kit::{c, ic};
use crate::pdm_cloud_views::{field, hint, label, step_failed, step_marks, step_row};
use crate::pdm_here::{ADDRESS, EMAIL, NAME, ORG, PASSWORD};
use crate::pdm_marks::{Btn, btn, btn_off, mono};
use crate::pdm_ways::Host;
use crate::pdm_ways_views::{Guided, guided, host_figure};
use cad_theme::{Rgba, Theme};
use cad_words::ui::pdm_here_views as words;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Stateful,
    Styled, div, px,
};
use pdm_cloud::here::Found;
use serde_json::json;

/// What Your turn holds under its title.
#[derive(Default)]
struct Turn {
    title: String,
    line: Option<String>,
    /// A command to run in a terminal, with its Copy.
    command: Option<String>,
    note: Option<String>,
    error: Option<String>,
    button: Option<Stateful<Div>>,
    /// What it waits for, by a spinner: none where nothing here will see it
    /// done.
    waiting: Option<String>,
}

/// Your turn: the engine to get, to start or to be let into, while Set Up
/// waits for it.
fn your_turn(state_entity: &Entity<AppState>, state: &AppState, found: &Found) -> Option<Div> {
    let t = &state.theme;
    let h = &state.pdm.here;
    let turn = match found {
        Found::Ready(_) => return None,
        Found::Missing => Turn {
            // The title alone
            title: words::REQUIRES_RANCHER_DESKTOP.text().to_owned(),
            button: Some(btn(
                state_entity,
                t,
                "here-get-engine",
                words::GET_RANCHER_DESKTOP.text(),
                Some("window-out"),
                Btn::Primary,
                "pdm.set_up",
                json!({ "what": "get_engine" }),
            )),
            waiting: Some(words::WAITING_FOR_RANCHER_DESKTOP.text().to_owned()),
            ..Turn::default()
        },
        Found::Stopped { name, start } => {
            let product = start.as_ref().map_or(name, |s| &s.product);
            let asks = start.as_ref().is_some_and(|s| s.asks_password());
            Turn {
                title: found.must().unwrap_or_default().to_string(),
                line: Some(if asks {
                    words::IMBREX_RUNS_INSIDE_IT_AN_ADMINISTRATORS
                        .text()
                        .to_owned()
                } else {
                    words::IMBREX_RUNS_INSIDE_IT.text().to_owned()
                }),
                error: h.engine_error.as_ref().map(|e| e.render().into_owned()),
                button: start.as_ref().map(|s| {
                    if h.engine_starting {
                        return btn_off(
                            t,
                            "here-start-engine",
                            s.label().to_string(),
                            None,
                            words::product_is_starting(&product).to_string(),
                        );
                    }
                    btn(
                        state_entity,
                        t,
                        "here-start-engine",
                        s.label().to_string(),
                        // a service opens no window of its own
                        (!s.is_service()).then_some("window-out"),
                        Btn::Primary,
                        "pdm.set_up",
                        json!({ "what": "start_engine" }),
                    )
                }),
                waiting: Some(if h.engine_starting {
                    words::starting_product(&product).to_string()
                } else {
                    words::waiting_for_product(&product).to_string()
                }),
                ..Turn::default()
            }
        }
        Found::Refused { name, allow } => Turn {
            title: allow.title(name).to_string(),
            line: Some(allow.line(name).to_string()),
            command: allow.command(),
            note: allow.note().map(|n| n.to_string()),
            ..Turn::default()
        },
    };
    let text = |s: String, color: Rgba| {
        div()
            .text_size(px(12.5))
            .line_height(px(18.))
            .text_color(c(color))
            .child(s)
    };
    let command = turn
        .command
        .map(|cmd| copy_box(state_entity, state, cmd, "here-command").mt(px(4.)));
    let foot = (turn.button.is_some() || turn.waiting.is_some()).then(|| {
        div()
            .mt(px(8.))
            .flex()
            .items_center()
            .gap(px(14.))
            .children(turn.button)
            .children(turn.waiting.map(|w| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(ic("spinner", 13., t.ui.text_muted))
                    .child(hint(t, w))
            }))
    });
    Some(
        div()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(6.))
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
                    .mt(px(4.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(turn.title),
            )
            .children(turn.line.map(|s| text(s, t.ui.text)))
            .children(command)
            .children(turn.note.map(|s| text(s, t.ui.text_muted)))
            .children(turn.error.map(|s| text(s, t.ui.error)))
            .children(foot),
    )
}

/// `text` in a box of its own, in monospace, with Copy: a command to run,
/// an address to type elsewhere. `key` is what `just_copied` knows it by.
fn copy_box(
    state_entity: &Entity<AppState>,
    state: &AppState,
    text: String,
    key: &'static str,
) -> Div {
    let t = &state.theme;
    let copied = state.just_copied(key);
    div()
        .w_full()
        .h(px(40.))
        .pl(px(12.))
        .pr(px(6.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
        .child(div().flex_1().min_w_0().truncate().child(mono(
            t,
            text.clone(),
            12.5,
            t.ui.text_strong,
        )))
        .child(btn(
            state_entity,
            t,
            format!("{key}-copy"),
            if copied {
                words::COPIED.text()
            } else {
                words::COPY.text()
            },
            Some(if copied { "check" } else { "copy" }),
            Btn::Outline,
            "edit.copy_value",
            json!({ "text": text, "key": key }),
        ))
}

/// Who can connect: this computer only, or the
/// computers on its network, with this computer's address there and what
/// choosing it means.
fn reach_section(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    use crate::controls::{Segment, Tone, segmented};
    let t = &state.theme;
    let network = state.pdm.here.network;
    let st = state_entity.clone();
    let choice = segmented(
        "here-reach",
        t,
        Tone::Subtle,
        vec![
            Segment::new("this", words::THIS_COMPUTER_ONLY.text()),
            Segment::new("network", words::COMPUTERS_ON_THIS_NETWORK.text()),
        ],
        Some(&if network { "network" } else { "this" }),
        move |v, _, cx| {
            st.update(cx, |s, cx| {
                s.run("pdm.set_up", json!({ "what": "reach", "value": v }));
                cx.notify();
            })
        },
    );
    let mut out = vec![
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(label(t, words::WHO_CAN_CONNECT.text()))
            .child(div().flex().child(choice))
            .into_any_element(),
    ];
    if network {
        out.push(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(field(
                    state_entity,
                    state,
                    words::THIS_COMPUTERS_ADDRESS_ON_THE_NETWORK.text(),
                    ADDRESS,
                    "192.168.1.20",
                    true,
                ))
                .child(hint(
                    t,
                    words::RESERVE_THIS_ADDRESS_FOR_THIS_COMPUTER.text(),
                ))
                .child(hint(
                    t,
                    words::PASSWORDS_AND_FILES_ARE_SENT_UNENCRYPTED.text(),
                ))
                .into_any_element(),
        );
    }
    out
}

/// You: Your turn while there is no engine, then the first admin's
/// fields, then who can connect.
fn you_page(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let mut out = Vec::new();
    if let Some(turn) = state
        .pdm
        .here
        .engine
        .as_ref()
        .and_then(|f| your_turn(state_entity, state, f))
    {
        out.push(turn.into_any_element());
    }
    out.push(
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
    );
    out.push(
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
    );
    out.push(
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
    );
    out.extend(reach_section(state_entity, state));
    out
}

/// Set up: each step with its time.
fn set_up_page(state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let Some(b) = state.pdm.here.build() else {
        return Vec::new();
    };
    let mut list = div().flex().flex_col();
    for (step, st) in &b.steps {
        list = list.child(step_row(t, &step.title.render(), st, None));
        if let pdm_cloud::StepState::Failed(why) = st {
            list = list.child(step_failed(t, why));
        }
    }
    vec![list.into_any_element()]
}

/// Imbrex is running.
fn done(state_entity: &Entity<AppState>, state: &AppState, org: &str) -> AnyElement {
    let t = &state.theme;
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    let card = div()
        .id("here-done")
        .w(px(460.))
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
        .child(host_figure(t, Host::Local, 104.))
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
                .child(words::org_on_this_computer(&org).to_string()),
        )
        .children(
            state
                .pdm
                .here
                .address
                .as_ref()
                .filter(|_| state.pdm.here.network)
                .map(|url| {
                    // as the others type it: no scheme (an address with a port is
                    // plain http)
                    let address = url.split("://").nth(1).unwrap_or(url).to_owned();
                    div()
                        .mt(px(18.))
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(hint(t, words::ON_YOUR_OTHER_COMPUTERS_CHOOSE_JOIN.text()))
                        .child(copy_box(state_entity, state, address, "here-address"))
                }),
        )
        .child(
            div().mt(px(22.)).child(
                btn(
                    state_entity,
                    t,
                    "here-open-imbrex",
                    words::OPEN_IMBREX.text(),
                    None,
                    Btn::Primary,
                    "pdm.set_up",
                    json!({ "what": "open_imbrex" }),
                )
                .w(px(200.))
                .h(px(36.))
                .justify_center(),
            ),
        )
        .child(
            div()
                .mt(px(14.))
                .text_size(px(12.5))
                .text_color(c(t.ui.text_muted))
                .child(words::NEXT_OPEN_A_PART_AND_COMMIT.text()),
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
    let h = &state.pdm.here;
    if !h.open {
        return None;
    }
    let t = &state.theme;
    if let Some(org) = &h.ready {
        return Some(done(state_entity, state, org));
    }
    let set_up = h.build.is_some();
    let mut body = if set_up {
        set_up_page(state)
    } else {
        you_page(state_entity, state)
    };
    if let Some(e) = &h.error {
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
            "pdm.set_up",
            json!({ "what": what }),
        )
        .into_any_element()
    };
    let mut buttons = Vec::new();
    let foot = if set_up {
        let failed = h.build().is_some_and(|b| b.failed().is_some());
        if failed {
            buttons.push(b("here-back", words::BACK.text(), Btn::Outline, "back"));
            buttons.push(b("here-retry", words::RETRY.text(), Btn::Primary, "retry"));
        } else {
            buttons.push(
                btn_off(
                    t,
                    "here-open-imbrex-wait",
                    words::OPEN_IMBREX.text(),
                    None,
                    words::SET_UP_IS_NOT_FINISHED_YET.text(),
                )
                .into_any_element(),
            );
        }
        None
    } else {
        buttons.push(b(
            "here-cancel",
            cad_words::app::CANCEL.text(),
            Btn::Outline,
            "close",
        ));
        // greyed, saying why, until every field it needs is typed
        buttons.push(match state.here_waits().or_else(|| state.here_refused()) {
            Some(why) => btn_off(
                t,
                "here-go",
                words::SET_UP.text(),
                None,
                why.render().into_owned(),
            )
            .into_any_element(),
            None => b("here-go", words::SET_UP.text(), Btn::Primary, "go"),
        });
        Some(
            div()
                .child(words::RUNS_IN_THE_BACKGROUND_EVEN_WHEN.text().to_owned())
                .into_any_element(),
        )
    };
    Some(guided(
        t,
        Guided {
            id: "here-dialog",
            width: 560.,
            figure: host_figure(t, Host::Local, 52.).into_any_element(),
            title: words::SET_UP_ON_THIS_COMPUTER.text().into(),
            sub: Some(words::IMBREX_RUNS_HERE_FOR_YOU_OR.text().to_owned()),
            steps: Some(step_marks(
                t,
                &[words::YOU.text(), words::SET_UP_2.text()],
                if set_up { 2 } else { 1 },
            )),
            body,
            foot,
            buttons,
            danger: false,
        },
    ))
}

/// Update Server's bar: how many of its steps are done, in `col` (the
/// accent while it runs, the error's once a step fails, the success's done).
fn update_bar(t: &Theme, done: usize, of: usize, col: Rgba) -> Div {
    let f = if of == 0 {
        0.0
    } else {
        done as f32 / of as f32
    };
    bar(
        t,
        f,
        col,
        words::done_of_of_steps_done(&done, &of).to_string(),
    )
}

/// A bar filled to `f` of it in `col`, and how far that is in words under it.
pub(crate) fn bar(t: &Theme, f: f32, col: Rgba, under: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .relative()
                .w_full()
                .h(px(6.))
                .rounded_full()
                .bg(c(t.ui.bg_selected))
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(gpui::relative(f.clamp(0.0, 1.0)))
                        .rounded_full()
                        .bg(c(col)),
                ),
        )
        .child(hint(t, under))
}

/// Update Server's and Start Imbrex's dialog (drafts): an update's versions before, a bar of the steps done over each
/// step with its mark and time, a failed step's reason under it; once done,
/// how it ended (an update's versions after). Close leaves the job running
/// (`pdm_server_job`).
pub fn server_job_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    use crate::pdm_server_job::Kind;
    use pdm_cloud::StepState;
    let u = &state.pdm.server_job;
    let update = u.kind != Kind::Start;
    let remote = u.kind == Kind::Remote;
    if !u.open || !u.begun() {
        return None;
    }
    let t = &state.theme;
    let failed = u.failed().is_some();
    let finished = u.finished();
    let done = u
        .steps
        .iter()
        .filter(|(_, _, st)| matches!(st, StepState::Done { .. }))
        .count();
    let col = if failed {
        t.ui.error
    } else if finished {
        t.ui.success
    } else {
        t.ui.accent
    };
    let mut body = Vec::new();
    if u.asking {
        body.push(hint(t, words::EVERYONE_IS_DISCONNECTED_WHILE.text()).into_any_element());
        let changes = |(_, n): &(String, u32)| *n != pdm_protocol::PROTOCOL;
        if u.from.as_ref().is_some_and(changes) {
            body.push(hint(t, words::EVERYONE_MUST_THEN_UPDATE_VOLASTRA.text()).into_any_element());
        }
    } else {
        body.push(update_bar(t, done, u.steps.len(), col).into_any_element());
    }
    let mut list = div().flex().flex_col();
    for (_, title, st) in &u.steps {
        list = list.child(step_row(t, title, st, None));
        if let StepState::Failed(why) = st {
            list = list.child(step_failed(t, why));
        }
    }
    body.push(list.into_any_element());
    if finished {
        // an update's versions after; a start's needs nothing more
        let versions =
            u.to.as_ref()
                .filter(|_| update)
                .map(|(v, n)| crate::pdm_version::both(v, Some(*n)).render().into_owned())
                .unwrap_or_default();
        body.push(
            crate::pdm_ways_views::note(
                t,
                "check",
                t.ui.success,
                t.ui.success_bg,
                u.kind.done().text(),
                &versions,
            )
            .into_any_element(),
        );
    }
    if let Some(e) = &u.error {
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
            "pdm.server_job",
            json!({ "what": what }),
        )
        .into_any_element()
    };
    let backed_up = u.steps.iter().any(|(s, _, st)| {
        *s == crate::pdm_server_job::Step::Backup && matches!(st, StepState::Done { .. })
    });
    let mut buttons = Vec::new();
    let foot = if u.asking {
        buttons.push(b(
            "update-close",
            words::CANCEL_UPDATE.text(),
            Btn::Outline,
            "close",
        ));
        buttons.push(b(
            "update-go",
            words::UPDATE_SERVER.text(),
            Btn::Primary,
            "go",
        ));
        Some(words::IF_THE_NEW_SERVER_DOES_NOT.text())
    } else if finished {
        buttons.push(b("update-done", words::DONE.text(), Btn::Primary, "close"));
        None
    } else if failed {
        buttons.push(b(
            "update-close",
            words::CLOSE.text(),
            Btn::Outline,
            "close",
        ));
        buttons.push(b(
            "update-retry",
            words::RETRY.text(),
            Btn::Primary,
            "retry",
        ));
        // a start changes nothing to worry about, and why an update of a
        // server elsewhere failed says how the server was left
        (update && !remote).then_some(if backed_up {
            words::THE_DATABASE_WAS_BACKED_UP_BEFORE.text()
        } else {
            words::THE_SERVER_AND_ITS_DATABASE_WERE.text()
        })
    } else {
        buttons.push(b(
            "update-close",
            words::CLOSE.text(),
            Btn::Outline,
            "close",
        ));
        Some(if update {
            words::CLOSING_THIS_WINDOW_DOES_NOT_STOP.text()
        } else {
            words::CLOSING_THIS_WINDOW_DOES_NOT_STOP_2.text()
        })
    };
    // an update's versions before, in the out-of-date banner's words
    let sub = (update && !finished)
        .then(|| {
            u.from.as_ref().map(|(v, n)| {
                if remote {
                    use crate::pdm_version::shown;
                    words::from_from_to_to(&shown(v), &shown(cad_brand::SERVER_VERSION)).to_string()
                } else {
                    crate::pdm_version::both(v, Some(*n)).render().into_owned()
                }
            })
        })
        .flatten();
    Some(guided(
        t,
        Guided {
            id: "update-dialog",
            width: 560.,
            figure: host_figure(
                t,
                if remote {
                    state.pdm_host()
                } else {
                    Host::Local
                },
                52.,
            )
            .into_any_element(),
            title: u.kind.title().text().into(),
            sub,
            steps: None,
            body,
            foot: foot.map(|f| div().child(f).into_any_element()),
            buttons,
            danger: false,
        },
    ))
}
