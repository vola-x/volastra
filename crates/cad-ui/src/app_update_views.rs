//! The app's own updates as they show (`app_update`): the dialog of Check for
//! Updates… and Restart to Update, in the shape of Imbrex's Update Server,
//! What's New, and Settings › About's section.

use crate::app_state::AppState;
use crate::app_update::{Showing, Stage, by_hand};
use crate::kit::{c, command, ic, radius};
use crate::pdm_cloud_views::{hint, label};
use crate::pdm_marks::{Btn, btn};
use crate::pdm_transfers::bytes_words;
use crate::pdm_version::shown;
use crate::pdm_ways_views::{Guided, guided, note};
use crate::targets::Named as _;
use cad_theme::Theme;
use cad_update::install::Cannot;
use cad_words::ui::app_update as said;
use cad_words::ui::app_update_views as words;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::{Value, json};

/// A version of the release offered, as a person reads it.
fn to(stage: &Stage) -> Option<String> {
    stage.offer().map(|o| shown(&o.release.version.to_string()))
}

/// Check for Updates' and Restart to Update's dialog, one for every stage.
pub fn dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let u = &state.updates;
    if let Some(showing) = &u.news {
        return Some(whats_new(state_entity, state, showing));
    }
    if !u.open {
        return None;
    }
    let t = &state.theme;
    let from = shown(cad_brand::VERSION);
    let b = |id: &'static str, label: &str, kind: Btn, cmd: &'static str, args: Value| {
        btn(state_entity, t, id, label.to_owned(), None, kind, cmd, args).into_any_element()
    };
    let close = |label: cad_words::Msg, kind: Btn| {
        let args = json!({ "what": "close" });
        b(
            "app-update-close",
            label.text(),
            kind,
            "app.update_ui",
            args,
        )
    };
    let notes = || {
        b(
            "app-update-notes",
            said::WHATS_NEW.text(),
            Btn::Quiet,
            "app.whats_new",
            json!({ "offered": true }),
        )
    };
    let mut title = words::UPDATE_VOLASTRA.text().to_owned();
    let mut sub = to(&u.stage).map(|to| words::from_from_to_to(&from, &to).to_string());
    let mut body: Vec<AnyElement> = Vec::new();
    let mut foot: Option<String> = None;
    let buttons = match &u.stage {
        Stage::None | Stage::Looking => {
            title = words::CHECK_FOR_UPDATES.text().into();
            body.push(hint(t, words::CHECKING.text()).into_any_element());
            vec![close(words::CLOSE, Btn::Outline)]
        }
        Stage::Newest => {
            title = words::VOLASTRA_IS_UP_TO_DATE.text().into();
            body.push(hint(t, words::version_is_the_newest(&from).to_string()).into_any_element());
            vec![close(words::DONE, Btn::Primary)]
        }
        Stage::Coming { offer, had } => {
            let size = offer.file.size;
            let of = *had as f32 / size.max(1) as f32;
            let words_of = words::had_of_size(&bytes_words(*had), &bytes_words(size));
            body.push(
                crate::pdm_here_views::bar(t, of, t.ui.accent, words_of.to_string())
                    .into_any_element(),
            );
            foot = Some(words::CLOSING_THIS_WINDOW.text().into());
            vec![close(words::CLOSE, Btn::Outline)]
        }
        Stage::Ready { offer } => {
            body.push(hint(t, words::VOLASTRA_CLOSES_AND_OPENS_AGAIN.text()).into_any_element());
            if offer.stops_sync {
                body.push(warning(
                    state,
                    words::SYNC_WILL_BE_DISABLED,
                    words::THE_SERVER_DOES_NOT_WORK_WITH_IT,
                ));
            }
            if !u.others.is_empty() {
                body.push(warning(
                    state,
                    words::ANOTHER_VOLASTRA_IS_OPEN,
                    words::QUIT_IT_THEN_RESTART,
                ));
            }
            foot = Some(words::if_the_new_version_does_not_open(&from).to_string());
            vec![
                notes(),
                close(words::LATER, Btn::Outline),
                b(
                    "app-update-go",
                    said::RESTART_TO_UPDATE.text(),
                    Btn::Primary,
                    "app.update",
                    json!({}),
                ),
            ]
        }
        Stage::Checking { .. } => {
            body.push(hint(t, words::CHECKING_THE_DOWNLOAD.text()).into_any_element());
            Vec::new()
        }
        Stage::ByHand { why, .. } => {
            title = said::volastra_is_available(&to(&u.stage).unwrap_or_default()).to_string();
            sub = None;
            body.push(hint(t, by_hand(*why).text()).into_any_element());
            match why {
                // moved, it updates itself: nothing to download
                Cannot::Translocated => vec![notes(), close(words::DONE, Btn::Primary)],
                _ => vec![
                    close(words::CLOSE, Btn::Outline),
                    b(
                        "app-update-page",
                        said::DOWNLOAD.text(),
                        Btn::Primary,
                        "app.update_ui",
                        json!({ "what": "page" }),
                    ),
                ],
            }
        }
        Stage::Failed { why, offer } => {
            if offer.is_none() {
                title = words::CHECK_FOR_UPDATES.text().into();
            }
            let failed = match offer {
                Some(_) => words::UNABLE_TO_UPDATE,
                None => words::UNABLE_TO_CHECK,
            };
            body.push(
                note(
                    t,
                    "warn",
                    t.ui.error,
                    t.ui.error_bg,
                    failed.text(),
                    &why.render(),
                )
                .into_any_element(),
            );
            vec![
                close(words::CLOSE, Btn::Outline),
                b(
                    "app-update-retry",
                    words::RETRY.text(),
                    Btn::Primary,
                    "app.update_ui",
                    json!({ "what": "retry" }),
                ),
            ]
        }
    };
    Some(guided(
        t,
        Guided {
            id: "app-update-dialog",
            width: 520.,
            figure: crate::get_started_view::mark(t, "cad-mark", 40., t.ui.text_strong)
                .into_any_element(),
            title,
            sub,
            steps: None,
            body,
            foot: foot.map(|f| div().child(f).into_any_element()),
            buttons,
            danger: false,
        },
    ))
}

/// What's New: what is worth installing it for, the smaller changes, and the
/// fixes folded under them.
fn whats_new(state_entity: &Entity<AppState>, state: &AppState, showing: &Showing) -> AnyElement {
    let t = &state.theme;
    let news = &showing.news;
    let notes = &news.notes;
    let b = |id: &'static str, label: &str, kind: Btn, cmd: &'static str, args: Value| {
        btn(state_entity, t, id, label.to_owned(), None, kind, cmd, args).into_any_element()
    };
    let list = || div().flex().flex_col();
    let mut body: Vec<AnyElement> = Vec::new();
    if !notes.features.is_empty() {
        let each = notes.features.iter().map(|f| {
            list()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(f.name.clone()),
                )
                .child(hint(t, f.line.clone()))
        });
        body.push(
            list()
                .gap(px(10.))
                .child(label(t, words::NEW_FEATURES.text()))
                .children(each)
                .into_any_element(),
        );
    }
    if !notes.minor.is_empty() {
        body.push(
            list()
                .gap(px(6.))
                .child(label(t, words::MINOR_UPDATES.text()))
                .children(notes.minor.iter().map(|line| bullet(t, line)))
                .into_any_element(),
        );
    }
    if !notes.fixes.is_empty() {
        let folded = !showing.fixes;
        let head = div()
            .id("whats-new-fixes")
            .flex()
            .items_center()
            .gap(px(6.))
            // its words stay in line with the other lists' names
            .mx(px(-6.))
            .px(px(6.))
            .py(px(4.))
            .rounded(radius(6.))
            .cursor_pointer()
            .hover(|h| h.bg(c(t.ui.bg_hover)))
            .child(label(t, words::BUG_FIXES.text()))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_faint))
                    .child(notes.fixes.len().to_string()),
            )
            .child(div().flex_1())
            .child(ic(
                if folded {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                11.,
                t.ui.text_muted,
            ))
            .on_click(command(
                state_entity,
                "app.update_ui",
                json!({ "what": "fixes" }),
            ))
            .named(|| "whats-new/fixes".into());
        let lines = notes.fixes.iter().filter(|_| !folded);
        body.push(
            list()
                .gap(px(6.))
                .child(head)
                .children(lines.map(|line| bullet(t, line)))
                .into_any_element(),
        );
    }
    let restart = showing.offered && matches!(state.updates.stage, Stage::Ready { .. });
    let close = |label: cad_words::Msg, kind: Btn| {
        let args = json!({ "what": "close" });
        b("whats-new-close", label.text(), kind, "app.update_ui", args)
    };
    let buttons = match restart {
        true => vec![
            close(words::CLOSE, Btn::Outline),
            b(
                "whats-new-restart",
                said::RESTART_TO_UPDATE.text(),
                Btn::Primary,
                "app.update",
                json!({}),
            ),
        ],
        false => vec![close(words::DONE, Btn::Primary)],
    };
    let page = b(
        "whats-new-page",
        words::VIEW_ON_GITHUB.text(),
        Btn::Quiet,
        "app.update_ui",
        json!({ "what": "page" }),
    );
    let since = news.from.as_ref().map(|from| shown(&from.to_string()));
    guided(
        t,
        Guided {
            id: "whats-new-dialog",
            width: 520.,
            figure: crate::get_started_view::mark(t, "cad-mark", 40., t.ui.text_strong)
                .into_any_element(),
            title: words::whats_new_in(&shown(&news.to.to_string())).to_string(),
            sub: since.map(|from| words::changes_since(&from).to_string()),
            steps: None,
            body,
            // the button's own margin goes, so its words begin where the lists do
            foot: Some(div().ml(px(-10.)).flex().child(page).into_any_element()),
            buttons,
            danger: false,
        },
    )
}

/// One line of a list: it wraps beside its dot.
fn bullet(t: &Theme, line: &str) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(9.))
        .child(
            div()
                .flex_none()
                .mt(px(7.))
                .size(px(4.))
                .rounded_full()
                .bg(c(t.ui.text_faint)),
        )
        .child(
            div()
                .min_w_0()
                .text_size(px(12.5))
                .line_height(px(18.))
                .text_color(c(t.ui.text))
                .child(line.to_owned()),
        )
}

fn warning(state: &AppState, strong: cad_words::Msg, line: cad_words::Msg) -> AnyElement {
    let t = &state.theme;
    note(
        t,
        "warn",
        t.ui.warning,
        t.ui.warning_bg,
        strong.text(),
        line.text(),
    )
    .into_any_element()
}

/// Settings › About: how this version stands, Check for Updates…, and the two
/// switches. None in a copy that does not look for updates.
pub(crate) fn about(state_entity: &Entity<AppState>, state: &AppState) -> Option<Div> {
    use crate::settings_view::{heading, section, switch_setting};
    if state.update_refused().is_some() {
        return None;
    }
    let t = &state.theme;
    let stage = &state.updates.stage;
    let version = to(stage).unwrap_or_default();
    let line = match stage {
        Stage::None => words::NOT_CHECKED_YET.text().to_owned(),
        Stage::Looking => words::CHECKING.text().to_owned(),
        Stage::Newest => words::VOLASTRA_IS_UP_TO_DATE.text().to_owned(),
        Stage::Coming { offer, had } => {
            let percent = had * 100 / offer.file.size.max(1);
            words::downloading(&percent, &version).to_string()
        }
        Stage::Ready { .. } | Stage::Checking { .. } => {
            said::volastra_is_ready_to_install(&version).to_string()
        }
        Stage::ByHand { .. } => said::volastra_is_available(&version).to_string(),
        Stage::Failed { .. } => words::UNABLE_TO_CHECK.text().to_owned(),
    };
    let button = match stage {
        Stage::Ready { .. } => btn(
            state_entity,
            t,
            "about-update",
            said::RESTART_TO_UPDATE.text(),
            None,
            Btn::Primary,
            "app.update",
            json!({}),
        ),
        _ => btn(
            state_entity,
            t,
            "about-update",
            said::CHECK_FOR_UPDATES.text(),
            None,
            Btn::Outline,
            "app.check_updates",
            json!({}),
        ),
    };
    let st = &state.settings;
    Some(section(vec![
        heading(t, words::UPDATES.text(), None).into_any_element(),
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .child(line),
            )
            .child(button)
            .into_any_element(),
        switch_setting(
            state_entity,
            t,
            "check-updates",
            "check_updates",
            words::CHECK_AUTOMATICALLY.text(),
            words::WHEN_IT_CHECKS.text(),
            st.check_updates,
        )
        .into_any_element(),
        switch_setting(
            state_entity,
            t,
            "install-updates",
            "install_updates",
            words::INSTALL_AUTOMATICALLY.text(),
            words::WHAT_IT_INSTALLS.text(),
            st.install_updates,
        )
        .into_any_element(),
    ]))
}
