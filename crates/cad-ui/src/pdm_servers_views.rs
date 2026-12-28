//! The PDM servers on this computer, drawn (`pdm_servers`):
//! their rows, in Settings › the PDM and in the question, and the
//! question itself, which asks to stop all but the one app uses. Every button is a command
//! (`pdm.servers`).

use crate::app_state::AppState;
use crate::kit::{c, ic};
use crate::pdm_marks::{Btn, btn};
use crate::pdm_servers::{Ask, Found, Runs};
use cad_words::ui::pdm_servers_views as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Styled,
    div, px,
};
use serde_json::json;

/// One server: its organisation and address, what it is, and, beside
/// it, In Use or what can be done to it (`buttons`: Settings' rows; the
/// question's say what stopping does instead).
fn row(state_entity: &Entity<AppState>, state: &AppState, f: &Found, buttons: bool) -> Div {
    let t = &state.theme;
    let s = &state.pdm.servers;
    let in_use = state.pdm_server_in_use().is_some_and(|u| u.pid == f.pid);
    let now = crate::pdm_time::now_ms();
    let mut words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(1.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .text_color(c(t.ui.text_strong))
                .child(cad_words::app::clauses(&f.org(), &f.listen).to_string()),
        )
        .child(
            div()
                .min_w_0()
                .text_size(px(11.))
                .line_height(px(15.))
                .text_color(c(if f.ours() {
                    t.ui.text_muted
                } else {
                    t.ui.error
                }))
                .child(f.facts(now)),
        );
    if !buttons {
        words = words.child(
            div()
                .text_size(px(11.))
                .text_color(c(if in_use {
                    t.ui.success
                } else {
                    t.ui.text_faint
                }))
                .child(if in_use {
                    words::VOLASTRA_USES_THIS_ONE_KEPT.text().to_owned()
                } else {
                    words::stop_the_others_stopping_does(&f.stopping_does()).to_string()
                }),
        );
    }
    let mut out = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(8.))
        .py(px(6.))
        .rounded(crate::kit::radius(6.))
        .when(in_use, |d| d.bg(c(t.ui.bg_base)))
        .child(ic(
            "server",
            15.,
            if in_use { t.ui.accent } else { t.ui.text_muted },
        ))
        .child(words);
    if !buttons {
        return out;
    }
    let id = |what: &str| format!("pdm-server-{what}-{}", f.pid);
    let mut acts = div().flex_none().flex().items_center().gap(px(6.));
    if in_use {
        acts = acts.child(
            div()
                .px(px(8.))
                .py(px(2.))
                .rounded(crate::kit::radius(10.))
                .bg(c(t.ui.accent_bg))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.accent))
                .child(words::IN_USE.text()),
        );
    } else {
        if state.pdm_servers_of_ours().iter().any(|o| o.pid == f.pid) {
            acts = acts.child(btn(
                state_entity,
                t,
                id("use"),
                words::USE_THIS_ONE.text(),
                None,
                Btn::Outline,
                "pdm.servers",
                json!({ "what": "use", "listen": f.listen }),
            ));
        }
        if s.stopping.contains(&f.pid) {
            acts = acts.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(ic("spinner", 13., t.ui.text_muted))
                    .child(words::STOPPING.text()),
            );
        } else if f.runs != Runs::Other {
            acts = acts.child(btn(
                state_entity,
                t,
                id("stop"),
                if f.runs == Runs::App {
                    words::QUIT_THAT_VOLASTRA.text()
                } else {
                    words::STOP.text()
                },
                None,
                Btn::Outline,
                "pdm.servers",
                json!({ "what": "stop", "pid": f.pid }),
            ));
        }
    }
    out = out.child(acts);
    out
}

/// Settings › the PDM's Servers on This Computer: shown once any runs
/// here. More than one staying up is said first, with Stop the Others.
pub fn section(state_entity: &Entity<AppState>, state: &AppState) -> Option<Vec<AnyElement>> {
    let s = &state.pdm.servers;
    if s.list.is_empty() {
        return None;
    }
    let t = &state.theme;
    let mut out = vec![
        div()
            .mt(px(4.))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(words::SERVERS_ON_THIS_COMPUTER.text()),
            )
            .child(btn(
                state_entity,
                t,
                "pdm-servers-look",
                if s.looking {
                    words::LOOKING.text()
                } else {
                    words::LOOK_AGAIN.text()
                },
                None,
                Btn::Quiet,
                "pdm.servers",
                json!({ "what": "look" }),
            ))
            .into_any_element(),
    ];
    if s.too_many() {
        out.push(warning(state_entity, state, true).into_any_element());
    }
    let mut list = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(4.))
        .rounded(crate::kit::radius(7.))
        .border_1()
        .border_color(c(t.ui.border));
    for f in &s.list {
        list = list.child(row(state_entity, state, f, true));
    }
    out.push(list.into_any_element());
    Some(out)
}

/// More than one server stays running here: how many, which app
/// uses, and (`act`) Stop the Others.
fn warning(state_entity: &Entity<AppState>, state: &AppState, act: bool) -> Div {
    let t = &state.theme;
    let n = state.pdm.servers.lasting().count();
    let in_use = state.pdm_server_in_use();
    let text = match in_use {
        Some(u) => words::n_imbrex_servers_are_running_on(&u.listen, &n).to_string(),
        None => words::n_imbrex_servers_are_running_on_2(&n, &state.settings.pdm.server.trim())
            .to_string(),
    };
    div()
        .flex()
        .items_start()
        .gap(px(8.))
        .p(px(10.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.warning_bg))
        .child(div().pt(px(1.)).child(ic("warn", 13., t.ui.warning)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .line_height(px(17.))
                .text_color(c(t.ui.text))
                .child(text),
        )
        .when(act && in_use.is_some(), |d| {
            d.child(btn(
                state_entity,
                t,
                "pdm-servers-stop-others",
                words::STOP_THE_OTHERS.text(),
                None,
                Btn::Primary,
                "pdm.servers",
                json!({ "what": "open" }),
            ))
        })
}

/// The question (`pdm.servers`): the servers here, the one app
/// uses kept and what stopping each other does, then Stop the Others or
/// Keep Them Running; while stopping, and which would not stop and why.
pub fn dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let s = &state.pdm.servers;
    let ask = s.ask.as_ref()?;
    let t = &state.theme;
    let in_use = state.pdm_server_in_use();
    let n = s.list.len();
    let (title, words) = match ask {
        Ask::Ask if s.looking && s.list.is_empty() => (
            words::IMBREX_SERVERS_ON_THIS_COMPUTER.text().to_owned(),
            words::LOOKING_FOR_THE_IMBREX_SERVERS_RUNNING
                .text()
                .to_owned(),
        ),
        Ask::Ask if n < 2 => (
            words::IMBREX_SERVERS_ON_THIS_COMPUTER.text().to_owned(),
            match in_use {
                Some(u) => words::one_imbrex_server_runs_here_at(&u.listen).to_string(),
                None if n == 1 => words::ONE_IMBREX_SERVER_RUNS_HERE_AND.text().to_owned(),
                None => words::NO_IMBREX_SERVER_RUNS_ON_THIS.text().to_owned(),
            },
        ),
        Ask::Ask => (
            words::stop_the_other_is_some_imbrex(&(n - usize::from(in_use.is_some()))).to_string(),
            match in_use {
                Some(u) => words::volastra_uses_the_one_at_listen(&u.listen).to_string(),
                None => {
                    words::n_imbrex_servers_are_running_on_3(&n, &state.settings.pdm.server.trim())
                        .to_string()
                }
            },
        ),
        Ask::Stopping(p) => (
            words::STOPPING_THE_OTHER_SERVERS.text().to_owned(),
            words::count_to_stop_a_few_seconds(&p.len()).to_string(),
        ),
        Ask::Failed(f) => (
            words::count_servers_are_still_running(&f.len()).to_string(),
            f.iter()
                .map(|(pid, why)| words::process_pid_why(&pid, why.clone()).to_string())
                .collect::<Vec<_>>()
                .join(" "),
        ),
    };
    let mut list = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(4.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border));
    for f in &s.list {
        list = list.child(row(state_entity, state, f, false));
    }
    let keep = btn(
        state_entity,
        t,
        "pdm-servers-keep",
        match ask {
            Ask::Ask if n > 1 => words::KEEP_THEM_RUNNING.text(),
            _ => words::CLOSE.text(),
        },
        None,
        Btn::Outline,
        "pdm.servers",
        json!({ "what": "keep" }),
    );
    let go = |label: &'static str| {
        btn(
            state_entity,
            t,
            "pdm-servers-go",
            label,
            None,
            Btn::Primary,
            "pdm.servers",
            json!({ "what": "stop_others" }),
        )
    };
    let foot = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().flex_1());
    let foot = match ask {
        Ask::Ask if n > 1 && in_use.is_some() => {
            foot.child(keep).child(go(words::STOP_THE_OTHERS_2.text()))
        }
        Ask::Stopping(_) => foot.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(c(t.ui.text_muted))
                .child(ic("spinner", 13., t.ui.text_muted))
                .child(words::STOPPING.text()),
        ),
        Ask::Failed(_) => foot.child(keep).child(go(words::TRY_AGAIN.text())),
        _ => foot.child(keep),
    };
    let card = div()
        .id("pdm-servers")
        .w(px(560.))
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
                .child(ic("server", 16., t.ui.text_strong))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(title),
                ),
        )
        .child(div().min_w_0().text_color(c(t.ui.text_muted)).child(words))
        .when(!s.list.is_empty(), |d| d.child(list))
        .children(
            s.error
                .clone()
                .map(|e| crate::pdm_doc_views::dialog_error_box(t, e.render().into_owned())),
        )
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
