//! The release queue's views: the status bar's "Outputs 5 of 9" and its
//! popover, the queue's page in the PDM tab, the question when quitting
//! with outputs on their way, and a released version's Files on its
//! item page. Views only; `pdm_queue` holds the state.

use crate::app_state::AppState;
use crate::kit::{c, command, ic};
use crate::pdm_dialogs::Dialog;
use crate::pdm_marks::{Btn, btn, heading, kind_icon, mono};
use crate::pdm_queue::{kind_word, release_top};
use cad_theme::{Rgba, Theme};
use cad_words::ui::pdm_queue_views as words;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use pdm_protocol::{
    ItemId, ItemKind, Output, OutputKind, OutputState, Release, ReleaseId, Version,
};
use serde_json::json;

/// An output's state as its row says it: icon, word, colour.
fn state_look(t: &Theme, s: OutputState) -> (&'static str, &'static str, Rgba) {
    match s {
        OutputState::Pending => ("clock", words::PENDING.text(), t.ui.text_muted),
        OutputState::Making => ("spinner", words::MAKING.text(), t.ui.accent),
        OutputState::Uploading => ("upload", words::UPLOADING.text(), t.ui.accent),
        OutputState::Done => ("check-circle", words::DONE.text(), t.ui.text_faint),
        OutputState::Failed => ("error-circle", words::FAILED.text(), t.ui.error),
    }
}

/// The item and revision an output is of, as its row names it.
fn output_title(state: &AppState, o: &Output) -> (String, ItemKind) {
    let (title, kind) = item_title(state, o);
    // each configuration's outputs apart, named as the search names it
    // ("Angle Bracket › 80 mm"), else two rows read the same
    match &o.configuration {
        Some(cf) => (format!("{title} › {}", cf.name), kind),
        None => (title, kind),
    }
}

/// The item an output is of, at the revision released.
fn item_title(state: &AppState, o: &Output) -> (String, ItemKind) {
    let r = state.pdm.queue.releases.get(&o.release);
    let line = r.and_then(|r| r.lines.iter().find(|l| l.item == o.item));
    match line {
        Some(l) => (format!("{} {}", l.title, l.revision), l.kind),
        None => (
            state
                .pdm
                .summary(o.item)
                .map(|s| s.title.clone())
                .unwrap_or_else(|| words::AN_ITEM.text().into()),
            state
                .pdm
                .summary(o.item)
                .map(|s| s.kind)
                .unwrap_or(ItemKind::Part),
        ),
    }
}

/// A thin bar, `f` of it filled.
fn bar(t: &Theme, f: f32, w: f32, col: Rgba) -> Div {
    div()
        .w(px(w))
        .h(px(4.))
        .flex_none()
        .rounded_full()
        .bg(c(t.ui.bg_selected))
        .child(
            div()
                .h_full()
                .w(px(w * f.clamp(0.0, 1.0)))
                .rounded_full()
                .bg(c(col)),
        )
}

/// "Making · 60%" and its bar, or the state's word.
fn state_cell(state: &AppState, o: &Output, with_bar: bool) -> Div {
    let t = &state.theme;
    let (icon, word, col) = state_look(t, o.state);
    let progress = state.pdm.queue.progress(o.id);
    let mut d = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(c(col))
        .child(ic(icon, 12., col));
    match (o.state, progress) {
        (OutputState::Making | OutputState::Uploading, Some(p)) => {
            d = d.child(format!("{word} · {}%", (p * 100.0).round() as u32));
            if with_bar {
                d = d.child(bar(t, p, 66., col));
            }
        }
        (OutputState::Done, _) => {
            d = d.child(word).children(o.file.as_ref().map(|f| {
                div()
                    .text_color(c(t.ui.text_faint))
                    .child(size_words(f.file.size))
            }));
        }
        _ => d = d.child(word),
    }
    d
}

fn size_words(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1024.0 * 1024.0 {
        cad_words::Shown::new(format!("{:.1} MB", b / 1024.0 / 1024.0)).to_string()
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// "B Pump Assembly · Production · released 11:52".
fn release_line(state: &AppState, r: &Release) -> (String, String) {
    let top = release_top(r);
    let label = top.map(|l| l.revision.clone()).unwrap_or_default();
    let title = top
        .map(|l| l.title.clone())
        .unwrap_or_else(|| words::A_RELEASE.text().into());
    let when = r
        .decided_at
        .map(|at| crate::pdm_time::when(at, crate::pdm_time::now_ms()))
        .unwrap_or_default();
    let _ = state;
    (
        label,
        words::title_level_released_when(&(crate::pdm_tab::level_word(r.level)), &title, &when)
            .to_string(),
    )
}

// ------------------------------------------------------------ status bar

/// "Outputs 5 of 9" in the status bar while a release's outputs are on
/// their way; a click opens the popover.
pub fn status_pill(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let q = &state.pdm.queue;
    if !state.pdm.on() || q.busy_releases().is_empty() {
        return None;
    }
    let t = &state.theme;
    let (done, all) = q.counts();
    let failed = q.open().any(|o| o.state == OutputState::Failed);
    let col = if failed { t.ui.error } else { t.ui.text_muted };
    Some(
        div()
            .id("pdm-outputs")
            .h(px(20.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded(crate::kit::radius(5.))
            .bg(c(if q.popover {
                t.ui.bg_selected
            } else {
                t.ui.bg_hover
            }))
            .text_color(c(col))
            .cursor_pointer()
            .child(ic("upload", 12., col))
            .child(words::outputs_done_of_all(&all, &done).to_string())
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(command(
                state_entity,
                "pdm.queue",
                json!({ "popover": true }),
            ))
            .into_any_element(),
    )
}

/// How many outputs the popover lists of a release.
const POPOVER_ROWS: usize = 6;

/// The popover over the pill: the newest busy release, its progress,
/// what is left, Go on with the app closed, Show Queue.
pub fn popover(
    state_entity: &Entity<AppState>,
    state: &AppState,
    in_view: bool,
) -> Option<AnyElement> {
    let q = &state.pdm.queue;
    if !q.popover {
        return None;
    }
    let t = &state.theme;
    let busy = q.busy_releases();
    let (done, all) = q.counts();
    let mut card = div()
        .w(px(400.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(14.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 8., 24.))
        .text_size(px(12.5))
        .text_color(c(t.ui.text))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ic("upload", 14., t.ui.accent))
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(words::RELEASE_QUEUE.text()),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(words::done_of_all_outputs(&all, &done).to_string()),
                ),
        );
    if busy.is_empty() {
        card = card.child(
            div()
                .text_color(c(t.ui.text_muted))
                .child(words::ALL_OUTPUTS_ARE_MADE.text()),
        );
    }
    for rid in busy.iter().take(2) {
        let outs: Vec<&Output> = q.outputs.iter().filter(|o| o.release == *rid).collect();
        if let Some(r) = q.releases.get(rid) {
            let (label, line) = release_line(state, r);
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(mono(t, label, 12., t.ui.text_strong))
                    .child(div().text_color(c(t.ui.text_muted)).child(line)),
            );
        }
        let count = |s: OutputState| outs.iter().filter(|o| o.state == s).count();
        let n = outs.len().max(1) as f32;
        let seg = |k: usize, col: Rgba| div().h_full().w(px(372. * k as f32 / n)).bg(c(col));
        card = card
            .child(
                div()
                    .w(px(372.))
                    .h(px(5.))
                    .flex()
                    .rounded_full()
                    .overflow_hidden()
                    .bg(c(t.ui.bg_selected))
                    .child(seg(count(OutputState::Done), t.ui.text_faint))
                    .child(seg(
                        count(OutputState::Making) + count(OutputState::Uploading),
                        t.ui.accent,
                    ))
                    .child(div().flex_1())
                    .child(seg(count(OutputState::Failed), t.ui.error)),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(
                        // each the message's choice
                        [
                            (count(OutputState::Done), "done"),
                            (count(OutputState::Making), "making"),
                            (count(OutputState::Uploading), "uploading"),
                            (count(OutputState::Pending), "pending"),
                            (count(OutputState::Failed), "failed"),
                        ]
                        .into_iter()
                        .filter(|(k, _)| *k > 0)
                        .map(|(k, w)| words::n_outputs_state(&k, w).to_string())
                        .collect::<Vec<_>>()
                        .join(cad_words::app::CLAUSE_SEPARATOR.text()),
                    ),
            );
        let mut rows = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pt(px(8.))
            .border_t_1()
            .border_color(c(t.ui.border));
        // what is moving or failed first, then what waits: six rows at
        // most, so a big release's card stays on screen; the queue's page
        // lists them all
        let mut open: Vec<&&Output> = outs
            .iter()
            .filter(|o| o.state != OutputState::Done)
            .collect();
        open.sort_by_key(|o| o.state == OutputState::Pending);
        let more = open.len().saturating_sub(POPOVER_ROWS);
        for o in open.into_iter().take(POPOVER_ROWS) {
            let (title, kind) = output_title(state, o);
            let mut row = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ic(kind_icon(kind), 12., t.ui.text_faint))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(cad_words::app::clauses(&title, &kind_word(o.kind)).to_string()),
                )
                .child(state_cell(state, o, true));
            if o.state == OutputState::Failed {
                row = row.child(btn(
                    state_entity,
                    t,
                    format!("pdm-retry-{}", o.id.0),
                    words::RETRY.text(),
                    None,
                    Btn::Outline,
                    "pdm.retry_output",
                    json!({ "output": o.id }),
                ));
            }
            rows = rows.child(row).children(
                o.error
                    .as_ref()
                    .filter(|_| o.state == OutputState::Failed)
                    .map(|e| {
                        div()
                            .pl(px(20.))
                            .text_size(px(11.5))
                            .text_color(c(t.ui.error))
                            .child(e.clone())
                    }),
            );
        }
        if more > 0 {
            rows = rows.child(
                div()
                    .pl(px(20.))
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(words::more_more_pending(&more).to_string()),
            );
        }
        card = card.child(rows);
    }
    let st = state_entity.clone();
    card = card
        .child(
            div()
                .pt(px(8.))
                .border_t_1()
                .border_color(c(t.ui.border))
                .child(crate::controls::switch_row(
                    "pdm-outputs-background",
                    t,
                    words::GO_ON_WITH_VOLASTRA_CLOSED.text(),
                    None,
                    state.settings.pdm.background_outputs,
                    move |v, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run(
                                "settings.set",
                                json!({ "key": "pdm.background_outputs", "value": v }),
                            );
                            cx.notify();
                        })
                    },
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(btn(
                    state_entity,
                    t,
                    "pdm-show-queue",
                    words::SHOW_QUEUE.text(),
                    Some("queue"),
                    Btn::Outline,
                    "pdm.queue",
                    json!({}),
                ))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(words::THE_RELEASE_IS_FINAL_ONLY_ITS.text()),
                ),
        );
    Some(crate::pdm_transfer_views::over_status_bar(card, in_view))
}

// ------------------------------------------------------------ the page

/// The queue's page in the PDM tab.
pub fn page(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let q = &state.pdm.queue;
    let st = state_entity.clone();
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .p(px(20.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(words::RELEASE_QUEUE.text()),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(words::STEP_PDF_DXF_AND_PICTURES_OF.text()),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .p(px(12.))
                .rounded(crate::kit::radius(8.))
                .bg(c(t.ui.bg_base))
                .child(ic("info", 13., t.ui.text_faint))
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
                                .child(words::GO_ON_WITH_VOLASTRA_CLOSED.text()),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(c(t.ui.text_muted))
                                .child(words::WHEN_YOU_QUIT_A_HELPER_KEEPS.text()),
                        ),
                )
                .child(crate::controls::switch(
                    "pdm-queue-background",
                    t,
                    state.settings.pdm.background_outputs,
                    move |v, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run(
                                "settings.set",
                                json!({ "key": "pdm.background_outputs", "value": v }),
                            );
                            cx.notify();
                        })
                    },
                )),
        );
    if !q.loaded {
        return col.child(
            div()
                .text_color(c(t.ui.text_faint))
                .text_size(px(12.))
                .child(words::LOADING.text()),
        );
    }
    // releases, newest first: busy ones in full, done ones folded below
    let mut order: Vec<ReleaseId> = Vec::new();
    for o in &q.outputs {
        if !order.contains(&o.release) {
            order.push(o.release);
        }
    }
    let busy = q.busy_releases();
    if order.is_empty() {
        col = col.child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(words::NOTHING_IN_THE_QUEUE.text()),
        );
    }
    for rid in order.iter().filter(|r| busy.contains(r)) {
        col = col.child(release_card(state_entity, state, *rid));
    }
    let done: Vec<&ReleaseId> = order.iter().filter(|r| !busy.contains(r)).collect();
    if !done.is_empty() {
        col = col.child(heading(t, words::DONE.text()));
        for rid in done {
            let outs: Vec<&Output> = q.outputs.iter().filter(|o| o.release == *rid).collect();
            let r = q.releases.get(rid);
            let (label, title) = r
                .and_then(release_top)
                .map(|l| (l.revision.clone(), l.title.clone()))
                .unwrap_or_default();
            let level = r.map(|r| crate::pdm_tab::level_word(r.level)).unwrap_or("");
            let when = r
                .and_then(|r| r.decided_at)
                .map(|at| crate::pdm_time::day(at, crate::pdm_time::now_ms()))
                .unwrap_or_default();
            let maker = outs
                .iter()
                .find_map(|o| o.made_by.as_ref())
                .map(|u| words::made_on_name_s_computer(&u.name).to_string())
                .unwrap_or_default();
            col = col.child(
                div()
                    .h(px(38.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(crate::kit::radius(8.))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .child(mono(t, label, 12., t.ui.text_strong))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(c(t.ui.text))
                            .child(cad_words::app::clauses(&title, &level).to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_faint))
                            .child(format!("{when}{maker}")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_faint))
                            .child(ic("check-circle", 11., t.ui.text_faint))
                            .child(words::count_of_count_done(&outs.len()).to_string()),
                    ),
            );
        }
    }
    let (pane, scroll) = crate::controls::scroll_y("pdm-queue");
    div().size_full().child(crate::controls::with_thumb(
        pane.size_full().child(col),
        scroll,
        true,
        t,
    ))
}

fn release_card(state_entity: &Entity<AppState>, state: &AppState, rid: ReleaseId) -> AnyElement {
    let t = &state.theme;
    let q = &state.pdm.queue;
    let outs: Vec<&Output> = q.outputs.iter().filter(|o| o.release == rid).collect();
    let done = outs.iter().filter(|o| o.state == OutputState::Done).count();
    let failed = outs.iter().any(|o| o.state == OutputState::Failed);
    let r = q.releases.get(&rid);
    let (label, title) = r
        .and_then(release_top)
        .map(|l| (l.revision.clone(), l.title.clone()))
        .unwrap_or_default();
    let by = r
        .map(|r| {
            let who = if Some(r.submitted_by.id) == state.pdm.me_id() {
                "you".to_owned()
            } else {
                r.submitted_by.name.clone()
            };
            // "at 11:52" today, "on 18 Oct" before
            let when = r
                .decided_at
                .map(|at| {
                    let now = crate::pdm_time::now_ms();
                    let w = crate::pdm_time::when(at, now);
                    if w.contains(':') {
                        words::at_w(&w).to_string()
                    } else if w == cad_words::ui::pdm_time::YESTERDAY.text() {
                        words::YESTERDAY.text().to_owned()
                    } else {
                        words::on_w(&w).to_string()
                    }
                })
                .unwrap_or_default();
            let approved = if r.approvals.is_empty() {
                String::new()
            } else {
                words::approved_by_join(
                    &(r.approvals
                        .iter()
                        .map(|a| a.by.name.clone())
                        .collect::<Vec<_>>()
                        .join(cad_words::app::LIST_SEPARATOR.text())),
                )
                .to_string()
            };
            words::released_by_who_when_approved(&approved, &when, &who).to_string()
        })
        .unwrap_or_default();
    let head = div()
        .h(px(40.))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(8.))
        .border_b_1()
        .border_color(c(t.ui.border))
        .child(mono(t, label, 12., t.ui.text_strong))
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(
                    cad_words::app::clauses(
                        &title,
                        &(r.map(|r| crate::pdm_tab::level_word(r.level)).unwrap_or("")),
                    )
                    .to_string(),
                ),
        )
        .child(
            div()
                .flex_1()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(by),
        )
        .child(mono(
            t,
            words::done_of_count(&outs.len(), &done).to_string(),
            11.5,
            t.ui.text_muted,
        ))
        .children(failed.then(|| {
            btn(
                state_entity,
                t,
                format!("pdm-retry-release-{}", rid.0),
                words::RETRY_FAILED.text(),
                None,
                Btn::Outline,
                "pdm.retry_output",
                json!({ "release": rid }),
            )
        }));
    // a column's head, sentence case
    let header = |text: &str, w: Option<f32>| {
        let d = heading(t, text);
        match w {
            Some(w) => d.w(px(w)).flex_none(),
            None => d.flex_1().min_w_0(),
        }
    };
    let mut table = div().flex().flex_col().child(
        div()
            .h(px(28.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(c(t.ui.border))
            .child(header(words::ITEM.text(), None))
            .child(header(words::OUTPUT.text(), Some(90.)))
            .child(header(words::STATE.text(), Some(420.))),
    );
    for o in outs {
        let (name, kind) = output_title(state, o);
        let failed = o.state == OutputState::Failed;
        let mut row = div()
            .id(gpui::SharedString::from(format!("pdm-output-{}", o.id.0)))
            .min_h(px(34.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(c(t.ui.border))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.5))
                    .text_color(c(t.ui.text))
                    .child(ic(kind_icon(kind), 12., t.ui.text_faint))
                    .child(name),
            )
            .child(
                div()
                    .w(px(90.))
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(kind_word(o.kind)),
            )
            .child(
                div()
                    .w(px(420.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(state_cell(state, o, true))
                    // why it failed, as much as fits, the whole of it in
                    // its tooltip
                    .child(match o.error.as_ref().filter(|_| failed) {
                        Some(e) => {
                            let (theme, full) = (t.clone(), e.clone());
                            div()
                                .id(gpui::SharedString::from(format!(
                                    "pdm-output-why-{}",
                                    o.id.0
                                )))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(c(t.ui.error))
                                .child(e.clone())
                                .tooltip(move |_, cx| {
                                    crate::kit::Tooltip::view(full.clone(), None, &theme, cx)
                                })
                                .into_any_element()
                        }
                        None => div().flex_1().into_any_element(),
                    })
                    .children(failed.then(|| {
                        btn(
                            state_entity,
                            t,
                            format!("pdm-retry-{}", o.id.0),
                            words::RETRY.text(),
                            None,
                            Btn::Outline,
                            "pdm.retry_output",
                            json!({ "output": o.id }),
                        )
                    }))
                    .children((o.state == OutputState::Done).then(|| {
                        btn(
                            state_entity,
                            t,
                            format!("pdm-save-{}", o.id.0),
                            words::SAVE.text(),
                            Some("download"),
                            Btn::Quiet,
                            "pdm.save_output",
                            json!({ "output": o.id }),
                        )
                    })),
            );
        if failed {
            row = row.bg(c(t.ui.error_bg));
        }
        table = table.child(row);
    }
    div()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(t.ui.border))
        .overflow_hidden()
        .child(head)
        .child(table)
        .into_any_element()
}

// ------------------------------------------------------------ quitting

/// Quit while outputs are on their way.
pub fn quit_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    if !matches!(state.pdm.view.dialog, Some(Dialog::Outputs)) {
        return None;
    }
    let t = &state.theme;
    let q = &state.pdm.queue;
    let waiting: Vec<&Output> = q
        .open()
        .filter(|o| o.state != OutputState::Failed)
        .collect();
    let failed: Vec<&Output> = q
        .open()
        .filter(|o| o.state == OutputState::Failed)
        .collect();
    let background = state.settings.pdm.background_outputs;
    let rel = waiting
        .first()
        .and_then(|o| q.releases.get(&o.release))
        .and_then(release_top)
        .map(|l| format!("{} {}", l.title, l.revision))
        .unwrap_or_else(|| words::THE_RELEASE.text().into());
    let n = waiting.len();
    let mut rows = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(10.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_base));
    for o in &waiting {
        let (title, kind) = output_title(state, o);
        rows = rows.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.5))
                .child(ic(kind_icon(kind), 12., t.ui.text_faint))
                .child(
                    div()
                        .flex_1()
                        .child(cad_words::app::clauses(&title, &kind_word(o.kind)).to_string()),
                )
                .child(state_cell(state, o, false)),
        );
    }
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    let body = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(18.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(ic("upload", 16., t.ui.accent))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(words::n_output_else_of_rel_are(n, &rel).to_string()),
                ),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(if background {
                    words::THE_RELEASE_IS_FINAL_WHEN_YOU.text()
                } else {
                    words::THE_RELEASE_IS_FINAL_WHEN_YOU_2.text()
                }),
        )
        .child(rows)
        .children(failed.first().map(|o| {
            let (title, _) = output_title(state, o);
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(ic("error-circle", 12., t.ui.error))
                .child(words::title_s_kind_failed_retry_it(&kind_word(o.kind), &title).to_string())
        }));
    let foot = div()
        .flex()
        .justify_end()
        .gap(px(8.))
        .p(px(14.))
        .border_t_1()
        .border_color(c(t.ui.border))
        .child(btn(
            state_entity,
            t,
            "pdm-quit-cancel",
            cad_words::app::CANCEL.text(),
            None,
            Btn::Outline,
            "pdm.dismiss",
            json!({}),
        ))
        .child(btn(
            state_entity,
            t,
            "pdm-quit-go",
            if background {
                words::QUIT_AND_GO_ON_IN_BACKGROUND.text()
            } else {
                words::QUIT.text()
            },
            None,
            Btn::Primary,
            "pdm.dialog",
            json!({ "what": "go" }),
        ));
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
                    .w(px(520.))
                    .flex()
                    .flex_col()
                    .rounded(crate::kit::radius(12.))
                    .bg(c(t.ui.bg_surface))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(crate::kit::float_shadow(t, 12., 36.))
                    .child(
                        div()
                            .px(px(18.))
                            .py(px(12.))
                            .border_b_1()
                            .border_color(c(t.ui.border))
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.accent))
                            .child(words::QUIT_VOLASTRA.text()),
                    )
                    .child(body)
                    .children(
                        crate::pdm_doc_views::dialog_error(state)
                            .map(|e| div().px(px(18.)).pb(px(12.)).child(e)),
                    )
                    .child(foot),
            )
            .into_any_element(),
    )
}

// ------------------------------------------------------------ files

/// A released version's files (STEP, or PDF and DXF, thumbnail, picture) on its
/// item page, as a card's title and body; none when it has none. Save puts one
/// in the Download Location, Save All every one made (a folder for the item and
/// its revision, `pdm_queue`).
pub fn files_card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    item: ItemId,
    v: &Version,
) -> Option<(String, AnyElement)> {
    let t = &state.theme;
    let outs: Vec<&Output> = state
        .pdm
        .queue
        .by_version
        .get(&v.id)
        .map(|l| l.iter().filter(|o| o.item == item).collect())
        .unwrap_or_default();
    if outs.is_empty() {
        return None;
    }
    let done = outs.iter().filter(|o| o.state == OutputState::Done).count();
    let mut col = div().flex().flex_col().gap(px(6.));
    for o in outs {
        let name = o
            .file
            .as_ref()
            .map(|f| f.name.clone())
            .unwrap_or_else(|| crate::pdm_queue::output_word(o));
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ic(
                    match o.kind {
                        OutputKind::Step => "box",
                        OutputKind::Pdf | OutputKind::Dxf => "file",
                        OutputKind::Thumbnail | OutputKind::Picture => "image",
                        OutputKind::Geometry => "dock-configurations",
                        OutputKind::Other => "file",
                    },
                    12.,
                    t.ui.text_faint,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text))
                        .child(name),
                )
                .child(state_cell(state, o, false))
                .children((o.state == OutputState::Done).then(|| {
                    btn(
                        state_entity,
                        t,
                        format!("pdm-file-save-{}", o.id.0),
                        words::SAVE.text(),
                        None,
                        Btn::Quiet,
                        "pdm.save_output",
                        json!({ "output": o.id }),
                    )
                })),
        );
    }
    if done > 1 {
        col = col.child(div().pt(px(4.)).flex().child(btn(
            state_entity,
            t,
            format!("pdm-files-save-{}", v.id.0),
            words::SAVE_ALL.text(),
            Some("download"),
            Btn::Outline,
            "pdm.save_output",
            json!({ "item": item, "version": v.id }),
        )));
    }
    Some((words::FILES.text().into(), col.into_any_element()))
}
