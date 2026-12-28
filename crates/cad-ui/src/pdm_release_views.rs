//! Release and Review's views: a review's card on the reviews page, the Release dialog, a review's
//! header over the view. Both say what changed in a part's features since its revision before, from
//! what each version's commit kept (`AppState::pdm_want_changes`).

use crate::app_state::AppState;
use crate::kit::{c, ic};
use crate::pdm_marks::{Btn, btn, kind_icon, sep};
use crate::pdm_tab::{level_word, person, release_name};
use cad_words::ui::pdm_release_views as words;
use gpui::{
    AnyElement, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Styled, div, px,
};
use pdm_protocol::{Release, ReleaseState};
use serde_json::json;

/// A release on the reviews page ("What waits for me"): what, who
/// submitted it and when, its message, its exact versions, and Open
/// Review and Compare All With Previous.
pub fn review_card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    r: &Release,
    waiting: bool,
) -> AnyElement {
    let t = &state.theme;
    let now = crate::pdm_time::now_ms();
    let on = state.pdm.view.review_card == Some(r.id);
    let level_col = match r.level {
        pdm_protocol::Level::Production => t.pdm.production,
        pdm_protocol::Level::Prototype => t.pdm.prototype,
    };
    let approvals = r.approvals.len();
    let right = match r.state {
        ReleaseState::InReview => {
            let mut d = div().flex().items_center().gap(px(10.));
            for a in &r.approvals {
                d = d.child(person(
                    t,
                    &a.by.name,
                    words::name_approved(&a.by.name).to_string(),
                ));
            }
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(div().size(px(6.)).rounded_full().bg(c(t.pdm.review)))
                    .child(
                        words::approvals_of_approvers_needed_waiting(
                            &approvals,
                            &r.approvers_needed,
                            &(if waiting {
                                words::WAITING_FOR_YOU.text()
                            } else {
                                words::WAITING.text()
                            }),
                        )
                        .to_string(),
                    ),
            )
        }
        ReleaseState::Released => div()
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(px(11.5))
            .text_color(c(t.ui.text_muted))
            .child(ic("seal", 12., level_col))
            .child(words::RELEASED.text()),
        ReleaseState::Rejected => div()
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(px(11.5))
            .text_color(c(t.ui.error))
            .child(ic("x", 12., t.ui.error))
            .child(
                words::rejected_to_string(
                    &(r.rejection
                        .as_ref()
                        .map(|x| words::by_name(&x.by.name).to_string())
                        .unwrap_or_default()),
                )
                .to_string(),
            ),
        // approved, its configurations' geometry baking
        ReleaseState::Baking => div()
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(px(11.5))
            .text_color(c(t.ui.text_muted))
            .child(div().size(px(6.)).rounded_full().bg(c(t.pdm.review)))
            .child(words::RELEASING_BAKING_EVERY_CONFIGURATION.text()),
        ReleaseState::NotReleased => div()
            .flex()
            .items_center()
            .gap(px(5.))
            .min_w_0()
            .text_size(px(11.5))
            .text_color(c(t.ui.error))
            .child(ic("x", 12., t.ui.error))
            .child(div().min_w_0().truncate().child(match &r.not_released {
                Some(why) => words::not_released_why(&why).to_string(),
                None => words::NOT_RELEASED.text().to_owned(),
            })),
    };
    let mut lines = div().flex().flex_col().gap(px(2.));
    for (n, l) in r.lines.iter().enumerate() {
        // a line's own message: its mark, the message in
        // its tooltip; the line's comparison says it in full
        let note = l.message.clone().map(|m| {
            let theme = t.clone();
            div()
                .id(gpui::SharedString::from(format!(
                    "pdm-review-note-{}-{n}",
                    r.id.0
                )))
                .flex_none()
                .child(ic("sticky-note", 13., t.ui.warning))
                .tooltip(move |_, cx| {
                    crate::kit::Tooltip::view(format!("\u{201c}{m}\u{201d}"), None, &theme, cx)
                })
        });
        lines = lines.child(
            div()
                .h(px(22.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .child(ic(kind_icon(l.kind), 12., t.ui.text_faint))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(c(t.ui.text))
                                .child(l.title.clone()),
                        )
                        .children(note),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_faint))
                        .child(format!("v{}", l.number))
                        .child("→")
                        .child(
                            div()
                                .font_family(crate::assets::MONO)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(if l.stays {
                                    words::stays_revision(&l.revision).to_string()
                                } else {
                                    l.revision.clone()
                                }),
                        ),
                ),
        );
    }
    let mut card = div()
        .id(gpui::SharedString::from(format!("pdm-review-{}", r.id.0)))
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(14.))
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(if on { t.ui.accent } else { t.ui.border }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ic("eye", 14., t.pdm.review))
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(release_name(r)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(div().size(px(6.)).rounded_full().bg(c(level_col)))
                        .child(level_word(r.level)),
                )
                .child(div().flex_1())
                .child(right),
        )
        .child(person(
            t,
            &r.submitted_by.name,
            words::name_submitted_now(
                &r.submitted_by.name,
                &(crate::pdm_time::when_lower(r.submitted_at, now)),
            )
            .to_string(),
        ));
    if !r.message.is_empty() {
        card = card.child(
            div()
                .px(px(10.))
                .py(px(7.))
                .rounded(crate::kit::radius(6.))
                .bg(c(t.ui.bg_base))
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(format!("\u{201c}{}\u{201d}", r.message)),
        );
    }
    if let Some(x) = &r.rejection {
        card = card.child(
            div()
                .px(px(10.))
                .py(px(7.))
                .rounded(crate::kit::radius(6.))
                .bg(c(t.ui.error_bg))
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(format!("{}: \u{201c}{}\u{201d}", x.by.name, x.comment)),
        );
    }
    card = card.child(lines);
    if r.state == ReleaseState::InReview {
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(btn(
                    state_entity,
                    t,
                    format!("pdm-open-review-{}", r.id.0),
                    words::OPEN_REVIEW.text(),
                    Some("eye"),
                    Btn::Primary,
                    "pdm.open_review",
                    json!({ "release": r.id }),
                ))
                .child(btn(
                    state_entity,
                    t,
                    format!("pdm-compare-all-{}", r.id.0),
                    words::COMPARE_ALL_WITH_PREVIOUS.text(),
                    Some("compare"),
                    Btn::Outline,
                    "pdm.open_review",
                    json!({ "release": r.id, "compare": true }),
                ))
                .child(div().flex_1())
                .child(sep(t))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(words::YOU_APPROVE_THESE_EXACT_VERSIONS.text()),
                ),
        );
    }
    card.into_any_element()
}

// ------------------------------------------------------------ the dialog

use crate::pdm_dialogs::Dialog;
use crate::pdm_marks::{input, mono, revision as rev_label, state_mark};
use crate::pdm_release::ReleaseDialog;
use cad_theme::Theme;
use gpui::StatefulInteractiveElement;
use pdm_protocol::{ItemKind, Level, PlanLine, Problem};

/// The Release dialog: the level, what the release holds as its
/// composition with each item's next revision, what stands in the way
/// and its fix, and Release or Submit for Review.
pub fn release_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let Some(Dialog::Release(r)) = state.pdm.view.dialog.clone() else {
        return None;
    };
    let t = &state.theme;
    let p = &state.pdm;
    let top_title = p
        .summary(r.top.item)
        .map(|s| s.title.clone())
        .unwrap_or_default();
    let top_kind = p.summary(r.top.item).map(|s| s.kind);
    let project = p.project_name(r.project);
    let st = state_entity.clone();
    let level = r.level;
    let levels = crate::controls::segmented(
        "pdm-release-level",
        t,
        crate::controls::Tone::Subtle,
        vec![
            crate::controls::Segment::new(Level::Prototype, words::PROTOTYPE.text()),
            crate::controls::Segment::new(Level::Production, words::PRODUCTION.text()),
        ],
        Some(&level),
        move |l, _, cx| {
            st.update(cx, |s, cx| {
                s.run(
                    "pdm.dialog",
                    json!({ "what": "level", "value": if l == Level::Production { "production" } else { "prototype" } }),
                );
                cx.notify();
            })
        },
    );
    let head = div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(16.))
        .py(px(10.))
        .border_b_1()
        .border_color(c(t.ui.border))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(c(t.ui.accent))
                // as Add's and Commit's trees head theirs
                .child(words::RELEASE.text().to_uppercase()),
        )
        .child(
            div()
                .id("pdm-release-close")
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(4.))
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic("x", 12., t.ui.text_faint))
                .on_click(crate::kit::command(state_entity, "pdm.dismiss", json!({}))),
        );
    let intro = div()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(
                    match top_kind {
                        Some(ItemKind::Part) | None => words::release_top_title(&top_title),
                        Some(ItemKind::Drawing) => {
                            words::release_top_title_and_its_models(&top_title)
                        }
                        Some(ItemKind::Assembly) => {
                            words::release_top_title_and_its_components(&top_title)
                        }
                    }
                    .to_string(),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(words::LEVEL.text())
                .child(levels),
        );
    // one message for everything, over the tree
    let message = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(words::RELEASE_MESSAGE.text()),
        )
        .child(input(
            state_entity,
            state,
            crate::pdm_release::MESSAGE,
            words::WHAT_THIS_RELEASE_IS_FOR.text(),
            None,
            2,
        ));
    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
        .child(intro)
        .child(message);
    // its button refused (the plan not ready, the server's no): said
    // above the plan, which stays
    if r.error.is_none() {
        body = body.children(crate::pdm_doc_views::dialog_error(state));
    }
    match (&r.plan, &r.error) {
        (_, Some(e)) => {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .p(px(10.))
                    .rounded(crate::kit::radius(8.))
                    .bg(c(t.ui.error_bg))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .child(ic("error-circle", 13., t.ui.error))
                    .child(e.render().into_owned()),
            )
        }
        (None, None) => {
            body = body.child(
                div()
                    .h(px(120.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_faint))
                    .child(words::PLANNING.text()),
            )
        }
        (Some(plan), None) => {
            // released already and staying as it is: Hide unchanged hides it
            let hide = r.hide_kept;
            let any_kept = plan
                .lines
                .iter()
                .any(|l| l.becomes.is_none() && l.now.is_some())
                || r.tree.iter().any(|x| x.again);
            if any_kept {
                let st = state_entity.clone();
                body = body.child(
                    div().flex().justify_end().child(
                        div()
                            .id("release-hide-unchanged")
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .text_color(c(t.ui.text_muted))
                            .cursor_pointer()
                            .child(crate::controls::switch(
                                "release-hide-switch",
                                t,
                                hide,
                                move |_, _, cx| {
                                    st.update(cx, |s, cx| {
                                        s.run("pdm.dialog", json!({ "what": "hide_unchanged" }));
                                        cx.notify();
                                    })
                                },
                            ))
                            .child(words::HIDE_UNCHANGED.text())
                            .on_click(crate::kit::command(
                                state_entity,
                                "pdm.dialog",
                                json!({ "what": "hide_unchanged" }),
                            )),
                    ),
                );
            }
            body = body.child(plan_table(state_entity, state, &r, plan));
            body = body.child(release_group(state_entity, state, &r));
            body = body.child(based_on_note(state, &r, plan));
            body = body.children(problems(state_entity, state, &r, plan));
        }
    }
    let approval = r.plan.as_ref().map(|p| p.approval);
    let needs = approval.as_ref().is_some_and(|a| a.needed);
    // what is released anew: what stays as it is goes with it, uncounted
    let count = r.going();
    let level_word = cad_words::lowered(&crate::pdm_tab::level_word(r.level));
    let foot_note = match &approval {
        Some(a) if a.needed => {
            words::a_level_word_release_in_project(a.approvers, &level_word, &project).to_string()
        }
        Some(_) => words::releases_in_project_need_no_approval(
            &project,
            &(if r.level == Level::Prototype {
                words::PROTOTYPES.text()
            } else {
                words::PRODUCTION_RELEASES.text()
            }),
        )
        .to_string(),
        None => String::new(),
    };
    let ready = r.ready();
    // the button names the level too: a release is never undone, and the
    // developer took a first release, a prototype by default, for production
    let level = crate::pdm_tab::level_word(r.level);
    let go_label = if needs {
        words::send_count_for_review(count).to_string()
    } else if count == 1 {
        words::release_to_level(level).to_string()
    } else {
        words::release_count_items_to_level(&count, &level).to_string()
    };
    let mut go = div()
        .id("pdm-release-go")
        .h(crate::kit::dense(28.))
        .px(crate::kit::dense(12.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.accent))
        .text_color(c(t.ui.accent_fg))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(12.5))
        .child(ic(if needs { "eye" } else { "seal" }, 13., t.ui.accent_fg))
        .child(if r.submitting {
            words::SUBMITTING.text().to_owned()
        } else {
            go_label
        });
    go = if ready {
        go.cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .on_click(crate::kit::command(
                state_entity,
                "pdm.dialog",
                json!({ "what": "go" }),
            ))
    } else {
        go.opacity(0.45)
    };
    let foot = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(16.))
        .py(px(12.))
        .border_t_1()
        .border_color(c(t.ui.border))
        .child(ic(
            if needs { "users" } else { "info" },
            13.,
            t.ui.text_faint,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(foot_note),
        )
        .child(crate::file_views::button(
            state_entity,
            t,
            "pdm-release-cancel".into(),
            cad_words::app::CANCEL.text(),
            Some(words::ESC.text()),
            false,
            ("pdm.dismiss", json!({})),
        ))
        .child(go);
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    let (pane, scroll) = crate::controls::scroll_y("pdm-release-body");
    let pane = pane.max_h(px(700.)).child(body);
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
                    .w(px(820.))
                    .flex()
                    .flex_col()
                    .rounded(crate::kit::radius(12.))
                    .bg(c(t.ui.bg_surface))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(crate::kit::float_shadow(t, 12., 36.))
                    .child(head)
                    .child(crate::controls::with_thumb(pane, scroll, false, t))
                    .child(foot),
            )
            .into_any_element(),
    )
}

/// The plan as the tree of what uses what: item, version, now, becomes,
/// outputs.
fn plan_table(
    state_entity: &Entity<AppState>,
    state: &AppState,
    r: &ReleaseDialog,
    plan: &pdm_protocol::Plan,
) -> AnyElement {
    let t = &state.theme;
    let head = |s: &str| crate::pdm_marks::heading(t, s).into_any_element();
    let mut table = div()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(t.ui.border))
        .overflow_hidden()
        .child(
            div()
                .h(px(28.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .bg(c(t.ui.bg_base))
                .child(div().flex_1().min_w_0().child(head(words::ITEM.text())))
                .child(
                    div()
                        .w(px(VERSION_W))
                        .flex_none()
                        .child(head(words::VERSION.text())),
                )
                .child(
                    div()
                        .w(px(NOW_W))
                        .flex_none()
                        .child(head(words::NOW.text())),
                )
                .child(
                    div()
                        .w(px(BECOMES_W))
                        .flex_none()
                        .child(head(words::BECOMES.text())),
                )
                .child(
                    div()
                        .w(px(OUTPUTS_W))
                        .flex_none()
                        .child(head(words::OUTPUTS.text())),
                ),
        );
    let rows: Vec<crate::pdm_release::TreeRow> = if r.tree.is_empty() {
        plan.lines
            .iter()
            .map(|l| crate::pdm_release::TreeRow {
                item: l.item,
                depth: 0,
                count: 1,
                again: false,
                interface: None,
            })
            .collect()
    } else {
        r.tree.clone()
    };
    let shown = if r.tree.is_empty() {
        (0..rows.len()).collect()
    } else {
        r.shown()
    };
    for i in shown {
        let row = rows[i];
        let Some(l) = plan.lines.iter().find(|l| l.item == row.item) else {
            continue;
        };
        let under = !r.tree.is_empty() && r.has_under(i);
        table = table.child(
            plan_row(state_entity, state, r, l, row, under, i)
                .border_t_1()
                .border_color(c(t.ui.border)),
        );
    }
    table.into_any_element()
}

const VERSION_W: f32 = 60.;
const NOW_W: f32 = 90.;
const BECOMES_W: f32 = 130.;
const OUTPUTS_W: f32 = 110.;

fn plan_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    r: &ReleaseDialog,
    l: &PlanLine,
    row: crate::pdm_release::TreeRow,
    under: bool,
    i: usize,
) -> gpui::Stateful<gpui::Div> {
    let t = &state.theme;
    let only_proto = l
        .problems
        .iter()
        .any(|p| matches!(p, Problem::OnlyPrototype { .. }));
    let unfixed = only_proto && !r.confirmed.contains(&l.item) && l.item != r.top.item;
    let editing = l.problems.iter().find_map(|p| match p {
        Problem::Editing { by } => Some(by.name.clone()),
        _ => None,
    });
    // released already and staying as it is, or listed above: faint
    let kept = l.becomes.is_none() && l.now.is_some();
    let faint = kept || row.again;
    let ink = if faint { t.ui.text_muted } else { t.ui.text };
    let now: AnyElement = if row.again {
        div()
            .text_size(px(12.))
            .text_color(c(t.ui.text_muted))
            .child(words::AS_ABOVE.text())
            .into_any_element()
    } else {
        match &l.now {
            Some(rv) => rev_label(t, rv, 12., false).into_any_element(),
            None => state_mark(t, crate::pdm_view::ItemState::Draft, 11.5).into_any_element(),
        }
    };
    let becomes: AnyElement = if row.again {
        div().into_any_element()
    } else if unfixed {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(11.5))
            .text_color(c(t.ui.warning))
            .child(ic("warn", 12., t.ui.warning))
            .child(words::NEEDS_PRODUCTION.text())
            .into_any_element()
    } else {
        match (&l.becomes, &l.now) {
            (Some(b), _) => div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child("→")
                .child(mono(
                    t,
                    r.labels.get(&l.item).cloned().unwrap_or_else(|| b.clone()),
                    12.,
                    t.ui.success,
                ))
                .into_any_element(),
            (None, Some(n)) => div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(words::STAYS.text())
                .child(mono(t, n.label.clone(), 12., t.ui.text_muted))
                .into_any_element(),
            (None, None) => mono(
                t,
                r.labels
                    .get(&l.item)
                    .cloned()
                    .unwrap_or_else(|| words::TYPE_IT.text().into()),
                12.,
                t.ui.warning,
            )
            .into_any_element(),
        }
    };
    let outputs = if row.again {
        String::new()
    } else if kept {
        words::KEPT.text().to_owned()
    } else {
        match l.kind {
            ItemKind::Drawing => words::PDF_PICTURES.text().into(),
            _ => words::STEP_PICTURES.text().into(),
        }
    };
    let folded = r.folded.contains(&l.item);
    let chevron = if under {
        div()
            .id(gpui::SharedString::from(format!("release-fold-{i}")))
            .size(px(16.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(ic(
                if folded {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                11.,
                t.ui.text_muted,
            ))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(crate::kit::command(
                state_entity,
                "pdm.dialog",
                json!({ "what": "fold", "item": l.item }),
            ))
            .into_any_element()
    } else {
        div().w(px(16.)).flex_none().into_any_element()
    };
    let count = match row.count {
        0 | 1 => String::new(),
        n => format!("×{n}"),
    };
    let warn = ((unfixed || l.problems.iter().any(|p| p.blocks())) && !row.again).then(|| {
        let theme = t.clone();
        div()
            .id(gpui::SharedString::from(format!("release-warn-{i}")))
            .flex_none()
            .child(ic("warn", 13., t.ui.warning))
            .tooltip(move |_, cx| {
                crate::kit::Tooltip::view(
                    words::A_PROBLEM_TO_FIX_SEE_BELOW.text(),
                    None,
                    &theme,
                    cx,
                )
            })
    });
    let noted = !row.again
        && !kept
        && !state
            .pdm
            .view
            .text(&crate::pdm_release::note_key(l.item))
            .trim()
            .is_empty();
    let note = noted.then(|| {
        let theme = t.clone();
        div()
            .id(gpui::SharedString::from(format!("release-note-{i}")))
            .ml_auto()
            .flex_none()
            .child(ic("sticky-note", 14., t.ui.warning))
            .tooltip(move |_, cx| {
                crate::kit::Tooltip::view(words::HAS_A_NOTE_OF_ITS_OWN.text(), None, &theme, cx)
            })
    });
    let title = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6.))
        .pl(px(row.depth as f32 * 22.))
        .child(chevron)
        .child(ic(
            kind_icon(l.kind),
            13.,
            if faint {
                t.ui.text_faint
            } else {
                t.ui.text_muted
            },
        ))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(13.))
                .text_color(c(ink))
                .child(l.title.clone()),
        )
        // why a part nothing here uses is in the release
        .children(row.interface.and_then(|user| r.line(user)).map(|user| {
            div()
                .min_w_0()
                .truncate()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(cad_words::ui::pdm_interfaces::interface_used_by(&user.title).to_string())
        }))
        .child(
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(count),
        )
        .children(warn)
        .children(editing.map(|who| crate::pdm_marks::lock_mark(t, false, &who, 11.)))
        .children(note);
    let picked = r.picked == Some(l.item) && !row.again;
    let mut line = div()
        .id(gpui::SharedString::from(format!("release-row-{i}")))
        .min_h(px(34.))
        .px(px(10.))
        .py(px(4.))
        .flex()
        .items_center()
        .gap(px(10.))
        .child(title)
        .child(
            div()
                .w(px(VERSION_W))
                .flex_none()
                .text_size(px(12.))
                .text_color(c(ink))
                .child(format!("v{}", l.number)),
        )
        .child(div().w(px(NOW_W)).flex_none().child(now))
        .child(div().w(px(BECOMES_W)).flex_none().child(becomes))
        .child(
            div()
                .w(px(OUTPUTS_W))
                .flex_none()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(outputs),
        );
    if unfixed {
        line = line.bg(c(t.ui.warning_bg));
    } else if picked {
        line = line
            .bg(c(t.ui.bg_selected))
            .border_l_2()
            .border_color(c(t.ui.accent));
    }
    // an item released anew picks for a message of its own (again: none;
    // alone: the release's message is its own)
    if !faint && r.alone().is_none() {
        line = line.cursor_pointer().on_click(crate::kit::command(
            state_entity,
            "pdm.dialog",
            json!({ "what": "pick", "item": l.item }),
        ));
    }
    line
}

/// The picked item's group under the tree: the versions that go into its
/// revision and its own message; none picked, what a click does. A
/// release of one item (a part alone) shows its versions at once and no
/// second message: the one over the tree is its.
fn release_group(
    state_entity: &Entity<AppState>,
    state: &AppState,
    r: &ReleaseDialog,
) -> AnyElement {
    let t = &state.theme;
    let frame = div()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(t.ui.border))
        .bg(c(t.ui.bg_base));
    let alone = r.alone();
    let Some(l) = alone.or(r.picked).and_then(|p| r.line(p)) else {
        return frame
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(12.))
                    .py(px(8.))
                    .text_size(px(12.5))
                    .text_color(c(t.ui.text_muted))
                    .child(ic("chevron-right", 11., t.ui.text_muted))
                    .child(words::SELECT_AN_ITEM_TO_ADD_A.text()),
            )
            .into_any_element();
    };
    let label = r
        .labels
        .get(&l.item)
        .filter(|t| !t.trim().is_empty())
        .cloned()
        .or_else(|| l.becomes.clone());
    let since = match label {
        Some(b) => words::what_goes_into_rev_b(&b).to_string(),
        None => words::WHAT_GOES_INTO_ITS_REVISION.text().to_owned(),
    };
    let mut went: Vec<String> = match r.history.get(&l.item) {
        Some((v, more)) => {
            let mut out: Vec<String> = v
                .iter()
                .map(|(n, m)| {
                    if m.trim().is_empty() {
                        format!("v{n}")
                    } else {
                        words::vn_message(m.trim(), n).to_string()
                    }
                })
                .collect();
            if *more {
                out.push(words::AND_THE_VERSIONS_BEFORE_THEM.text().into());
            }
            out
        }
        None => vec![format!("v{}", l.number)],
    };
    // a part revised: what its features changed since its revision now, after its versions
    if let (Some(now), Some(_)) = (&l.now, &l.becomes)
        && l.kind == ItemKind::Part
        && now.version != l.version
    {
        let line = match changes(state, now.version, l.version) {
            Changes::Read(d) => Some(words::since_label_change_words(
                &change_words(d),
                &now.label,
            )),
            Changes::Lines(d) => Some(words::since_label_lines_words(&now.label, &lines_words(d))),
            Changes::Reading => Some(words::since_label_reading(&now.label)),
            Changes::Failed(_) => Some(words::since_label_not_read(&now.label)),
            Changes::NotAPart => None,
        };
        if let Some(line) = line {
            went.push(line.to_string());
        }
    }
    // the versions: plain lines, no change's mark
    let mut changes = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(10.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_surface));
    for w in went {
        changes = changes.child(
            div()
                .min_w_0()
                .text_size(px(12.5))
                .text_color(c(t.ui.text))
                .child(w),
        );
    }
    let versions = div()
        .text_size(px(12.))
        .text_color(c(t.ui.text_muted))
        .child(since);
    let mut inside = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(12.))
        .pt(px(10.))
        .pb(px(12.))
        .child(versions)
        .child(div().max_h(px(160.)).child(changes));
    if alone.is_some() {
        return frame.child(inside).into_any_element();
    }
    inside = inside
        .child(
            div()
                .mt(px(6.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(words::RELEASE_MESSAGE_OPTIONAL.text()),
        )
        .child(input(
            state_entity,
            state,
            &crate::pdm_release::note_key(l.item),
            &words::anything_that_applies_to_title(&l.title).to_string(),
            None,
            2,
        ));
    frame
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(c(t.ui.border))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text))
                .child(ic("chevron-down", 11., t.ui.text_muted))
                .child(l.title.clone()),
        )
        .child(inside)
        .into_any_element()
}

/// What a production release goes on main as, and what it is based on.
fn based_on_note(state: &AppState, r: &ReleaseDialog, plan: &pdm_protocol::Plan) -> AnyElement {
    let t = &state.theme;
    let text = if r.level == Level::Production {
        let mut s = words::EACH_GOES_ON_MAIN_AS_ITS.text().to_owned();
        if let Some(l) = plan.lines.iter().find(|l| l.item == r.top.item)
            && let (Some(b), Some(base)) = (&l.becomes, &l.based_on)
        {
            let from = state
                .pdm
                .details
                .get(&l.item)
                .and_then(|d| d.version(base.version))
                .map(|v| format!("v{}", v.number))
                .unwrap_or_else(|| words::AN_EARLIER_VERSION.text().into());
            s.push_str(
                &words::title_b_is_v_number_label(&b, &from, &base.label, &l.number, &l.title)
                    .to_string(),
            );
        }
        s
    } else {
        words::PROTOTYPE_RELEASES_STAY_ON_THEIR_BRANCHES
            .text()
            .into()
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(ic("info", 12., t.ui.text_faint))
        .child(text)
        .into_any_element()
}

/// What stands in the way, each with its fix; and what is only said.
fn problems(
    state_entity: &Entity<AppState>,
    state: &AppState,
    r: &ReleaseDialog,
    plan: &pdm_protocol::Plan,
) -> Vec<AnyElement> {
    let t = &state.theme;
    let mut cards = Vec::new();
    let blocking = r.blocking().len();
    let any = plan.lines.iter().any(|l| {
        l.problems
            .iter()
            .any(|p| !(matches!(p, Problem::OnlyPrototype { .. }) && l.item == r.top.item))
    });
    if !any {
        return cards;
    }
    cards.push(
        div()
            .text_size(px(11.5))
            .text_color(c(t.ui.text_muted))
            .child(match blocking {
                0 if plan.lines.iter().any(|l| {
                    l.problems.iter().any(|p| {
                        !matches!(p, Problem::Editing { .. } | Problem::InterfaceUsers { .. })
                    })
                }) =>
                {
                    words::FIXED_READY_TO_SUBMIT.text().to_owned()
                }
                0 => words::BEFORE_YOU_RELEASE.text().to_owned(),
                n => words::n_problems_to_fix_before_submitting(&n).to_string(),
            })
            .into_any_element(),
    );
    let card = |t: &Theme, tone: Option<cad_theme::Rgba>| {
        let mut d = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(10.))
            .rounded(crate::kit::radius(8.));
        d = match tone {
            Some(bg) => d.bg(c(bg)),
            None => d.border_1().border_color(c(t.ui.border)),
        };
        d
    };
    let words = |head: String, sub: String| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(head),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(sub),
            )
    };
    for l in &plan.lines {
        for p in &l.problems {
            if matches!(p, Problem::OnlyPrototype { .. }) && l.item == r.top.item {
                continue;
            }
            let el = match p {
                Problem::OnlyPrototype { label } if r.confirmed.contains(&l.item) => card(t, None)
                    .child(ic("check-circle", 14., t.ui.text_faint))
                    .child(words(
                        format!(
                            "{} {label} → {}",
                            l.title,
                            l.becomes.clone().unwrap_or_default()
                        ),
                        String::new(),
                    ))
                    .child(crate::pdm_marks::btn(
                        state_entity,
                        t,
                        format!("pdm-undo-fix-{}", l.item.0),
                        words::UNDO.text(),
                        None,
                        Btn::Outline,
                        "pdm.dialog",
                        json!({ "what": "undo_fix", "item": l.item }),
                    ))
                    .into_any_element(),
                Problem::OnlyPrototype { label } => card(t, Some(t.ui.warning_bg))
                    .child(ic("warn", 14., t.ui.warning))
                    .child(words(
                        words::title_is_only_released_as_a(&label, &l.title).to_string(),
                        words::a_production_release_can_only_use(&l.title).to_string(),
                    ))
                    .child(crate::pdm_marks::btn(
                        state_entity,
                        t,
                        format!("pdm-release-with-{}", l.item.0),
                        words::release_revision_clone(&l.becomes.clone().unwrap_or_default())
                            .to_string(),
                        None,
                        Btn::Primary,
                        "pdm.release_with",
                        json!({ "item": l.item }),
                    ))
                    .child(crate::pdm_marks::btn(
                        state_entity,
                        t,
                        format!("pdm-replace-{}", l.item.0),
                        words::USE_ANOTHER_PART.text(),
                        None,
                        Btn::Outline,
                        "pdm.replace_component",
                        json!({ "item": l.item }),
                    ))
                    .into_any_element(),
                Problem::Editing { by } => {
                    let who = by
                        .name
                        .split_whitespace()
                        .next()
                        .unwrap_or(&by.name)
                        .to_owned();
                    let branch = state
                        .pdm
                        .details
                        .get(&l.item)
                        .and_then(|d| d.item.as_ref())
                        .and_then(|i| {
                            i.branches
                                .iter()
                                .find(|b| b.lock.as_ref().is_some_and(|k| k.user.id == by.id))
                        })
                        .map(|b| b.id);
                    let mut c0 =
                        card(t, None)
                            .child(ic("info", 14., t.ui.text_faint))
                            .child(words(
                                words::name_is_editing_title(&by.name, &l.title).to_string(),
                                words::RECENT_EDITS_WONT_BE_USED_IN.text().into(),
                            ));
                    if let Some(b) = branch {
                        c0 = c0.child(crate::pdm_marks::btn(
                            state_entity,
                            t,
                            format!("pdm-ask-commit-{}", l.item.0),
                            words::ask_who_to_commit(&who).to_string(),
                            Some("message"),
                            Btn::Outline,
                            "pdm.ask_commit",
                            json!({ "branch": b, "who": who }),
                        ));
                    }
                    c0.into_any_element()
                }
                Problem::InReview { .. } => card(t, Some(t.ui.error_bg))
                    .child(ic("eye", 14., t.ui.error))
                    .child(words(
                        words::title_is_in_another_release_waiting(&l.title).to_string(),
                        words::IT_CAN_BE_IN_NO_OTHER.text().into(),
                    ))
                    .into_any_element(),
                Problem::TwoVersions { .. } => card(t, Some(t.ui.error_bg))
                    .child(ic("error-circle", 14., t.ui.error))
                    .child(words(
                        words::two_versions_of_title_are_used(&l.title).to_string(),
                        words::PIN_ONE_IN_WHAT_USES_IT.text().into(),
                    ))
                    .into_any_element(),
                Problem::NeedsLabel => card(t, Some(t.ui.warning_bg))
                    .child(ic("tag", 14., t.ui.warning))
                    .child(words(
                        words::title_needs_its_revision_typed(&l.title).to_string(),
                        words::ITS_SCHEME_IS_FREE_TEXT.text().into(),
                    ))
                    .into_any_element(),
                // required properties not set: a card each, Show in Table at
                // the model's table
                Problem::RequiredUnset { unset } => {
                    let mut col = div().flex().flex_col().gap(px(6.));
                    for (k, u) in unset.iter().enumerate() {
                        col = col.child(
                            card(t, Some(t.ui.warning_bg))
                                .child(ic("warn", 14., t.ui.warning))
                                .child(words(
                                    cad_words::app::label_value(&l.title, &u.name).to_string(),
                                    crate::pdm_release::unset_words(u),
                                ))
                                .child(crate::pdm_marks::btn(
                                    state_entity,
                                    t,
                                    format!("pdm-unset-{}-{k}", l.item.0),
                                    words::SHOW_IN_TABLE.text(),
                                    None,
                                    Btn::Outline,
                                    "property.missing_table",
                                    json!({ "item": l.item }),
                                )),
                        );
                    }
                    col.into_any_element()
                }
                // part numbers given to bodies of different shapes: a card each, Show in Table at the
                // part's bodies
                Problem::BodyNumbersClash { clashes } => {
                    let mut col = div().flex().flex_col().gap(px(6.));
                    for (k, x) in clashes.iter().enumerate() {
                        col = col.child(
                            card(t, Some(t.ui.warning_bg))
                                .child(ic("warn", 14., t.ui.warning))
                                .child(words(
                                    cad_words::app::label_value(&l.title, &x.number).to_string(),
                                    crate::pdm_release::clash_words(x),
                                ))
                                .child(crate::pdm_marks::btn(
                                    state_entity,
                                    t,
                                    format!("pdm-clash-{}-{k}", l.item.0),
                                    words::SHOW_IN_TABLE.text(),
                                    None,
                                    Btn::Outline,
                                    "property.body_table",
                                    json!({ "item": l.item }),
                                )),
                        );
                    }
                    col.into_any_element()
                }
                // its part numbers held by other items: a
                // card each
                Problem::NumberHeld { holders } => {
                    let mut col = div().flex().flex_col().gap(px(6.));
                    for h in holders {
                        col = col.child(
                            card(t, Some(t.ui.warning_bg))
                                .child(ic("warn", 14., t.ui.warning))
                                .child(words(
                                    cad_words::app::label_value(&l.title, &h.number).to_string(),
                                    crate::pdm_release::held_words(h).to_string(),
                                )),
                        );
                    }
                    col.into_any_element()
                }
                // configurations of it sharing a part number
                Problem::ConfigurationsShareNumber { shared } => {
                    let mut col = div().flex().flex_col().gap(px(6.));
                    for x in shared {
                        col = col.child(
                            card(t, Some(t.ui.warning_bg))
                                .child(ic("warn", 14., t.ui.warning))
                                .child(words(
                                    cad_words::app::label_value(&l.title, &x.number).to_string(),
                                    crate::pdm_release::shared_words(x).to_string(),
                                )),
                        );
                    }
                    col.into_any_element()
                }
                // an algorithmic part whose script does not build at its
                // defaults
                // copies of another part's items that part has changed since
                Problem::InterfaceMoved {
                    title,
                    changed,
                    gone,
                    ..
                } => {
                    use cad_words::{few_names_text, ui::pdm_interfaces as interfaces};
                    let all: Vec<&String> = changed.iter().chain(gone).collect();
                    let why = match gone.is_empty() {
                        true => interfaces::has_changed_since(title, &l.title),
                        false => {
                            interfaces::no_longer_offers(few_names_text(gone), title, &l.title)
                        }
                    };
                    card(t, Some(t.ui.warning_bg))
                        .child(ic("warn", 14., t.ui.warning))
                        .child(words(
                            interfaces::update_items_in_title(few_names_text(&all), &l.title)
                                .to_string(),
                            why.to_string(),
                        ))
                        .into_any_element()
                }
                // released parts that still have its old items: listed, and
                // it can be released all the same
                Problem::InterfaceUsers { users } => {
                    use cad_words::{and_list_text, ui::pdm_interfaces as interfaces};
                    let hidden = users.iter().filter(|u| u.title.is_empty()).count();
                    let row = |name: String, items: String| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .child(ic("part", 12., t.ui.text_muted))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(c(t.ui.text))
                                    .child(name),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(c(t.ui.text_faint))
                                    .child(items),
                            )
                    };
                    let mut list = div()
                        .id(gpui::SharedString::from(format!(
                            "release-users-{}",
                            l.item.0
                        )))
                        .pl(px(24.))
                        .max_h(px(132.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(4.));
                    for u in users.iter().filter(|u| !u.title.is_empty()) {
                        list = list.child(row(
                            interfaces::part_at_revision(&u.revision, &u.title).to_string(),
                            interfaces::uses_items(and_list_text(&u.items)).to_string(),
                        ));
                    }
                    if hidden > 0 {
                        list = list.child(row(
                            interfaces::n_parts_in_other_projects(hidden).to_string(),
                            String::new(),
                        ));
                    }
                    card(t, Some(t.ui.warning_bg))
                        .flex_col()
                        .items_stretch()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(ic("warn", 14., t.ui.warning))
                                .child(words(
                                    interfaces::parts_use_the_old_interface(users.len(), &l.title)
                                        .to_string(),
                                    interfaces::update_and_release_them_too(users.len(), &l.title)
                                        .to_string(),
                                )),
                        )
                        .child(list)
                        .into_any_element()
                }
                Problem::ScriptRefused { why } => card(t, Some(t.ui.warning_bg))
                    .child(ic("warn", 14., t.ui.warning))
                    .child(words(
                        words::title_cannot_be_released(&l.title).to_string(),
                        crate::pdm_release::script_words(why),
                    ))
                    .into_any_element(),
            };
            cards.push(el);
        }
    }
    cards
}

// ------------------------------------------------------------ a review

/// A review's header in place of the command bar: what is reviewed and
/// which of its versions shows, stepping through them, who approved,
/// Reject… and Approve All.
pub fn review_header(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let r = state.pdm_review_here()?;
    let t = &state.theme;
    let rel = &r.release;
    let doc = state.active()?.id;
    let l = state.pdm_link(doc)?;
    let index = rel
        .lines
        .iter()
        .position(|x| x.item == l.item && x.version == l.version)
        .unwrap_or(r.index);
    let line = &rel.lines[index];
    let before = previous_revision(state, line.item, rel);
    let level_col = match rel.level {
        Level::Production => t.pdm.production,
        Level::Prototype => t.pdm.prototype,
    };
    let mine = state.pdm.me_id() == Some(rel.submitted_by.id);
    let waiting = rel.state == ReleaseState::InReview;
    let approved = rel.approvals.len();
    // who approves it, as its level said when it was submitted
    let admins = rel.approved_by == pdm_protocol::Role::Admin;
    let count = |n: usize| {
        words::n_of_approvers_needed_approved_else(
            &rel.approvers_needed,
            &(if admins {
                words::ADMINS_ONLY.text()
            } else {
                ""
            }),
            &n,
        )
        .to_string()
    };
    // the caller's role in its project: Approve offered only where it works
    // (a project not listed: offered, and the server says)
    let may_approve = state
        .pdm
        .projects
        .iter()
        .find(|p| p.id == rel.project)
        .is_none_or(|p| p.role >= rel.approved_by);
    let mut right = div().flex().items_center().gap(px(10.));
    if let Some(a) = rel.approvals.first() {
        right = right.child(crate::pdm_tab::person(t, &a.by.name, count(approved)));
    } else if waiting {
        right = right.child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(count(0)),
        );
    }
    if waiting && !mine && !may_approve {
        right = right.child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(if admins {
                    words::AN_ADMIN_MUST_APPROVE_IT.text()
                } else {
                    words::AN_APPROVER_MUST_APPROVE_IT.text()
                }),
        );
    } else if waiting && !mine {
        right = right
            .child(crate::pdm_marks::btn(
                state_entity,
                t,
                "pdm-review-reject",
                words::REJECT.text(),
                Some("x"),
                Btn::Danger,
                "pdm.reject",
                json!({ "release": rel.id }),
            ))
            .child(crate::pdm_marks::btn(
                state_entity,
                t,
                "pdm-review-approve",
                words::approve_all_count(&rel.lines.len()).to_string(),
                Some("check"),
                Btn::Primary,
                "pdm.approve",
                json!({ "release": rel.id }),
            ));
    } else if !waiting {
        right = right.child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(match rel.state {
                    ReleaseState::Released => words::RELEASED.text(),
                    ReleaseState::Baking => words::RELEASING.text(),
                    ReleaseState::NotReleased => words::NOT_RELEASED.text(),
                    _ => words::REJECTED.text(),
                }),
        );
    }
    let step = |id: &'static str, icon: &'static str, cmd: &'static str| {
        div()
            .id(id)
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(4.))
            .cursor_pointer()
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .child(ic(icon, 12., t.ui.text_muted))
            .on_click(crate::kit::command(state_entity, cmd, json!({})))
    };
    Some(
        div()
            .flex_none()
            .h(crate::kit::dense(58.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(14.))
            .bg(c(t.ui.bg_surface))
            .rounded(crate::kit::radius(10.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(ic("eye", 14., t.pdm.review))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(t.ui.text_strong))
                                    .child(words::review_rel(&release_name(rel)).to_string()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .text_size(px(11.5))
                                    .text_color(c(t.ui.text_muted))
                                    .child(div().size(px(6.)).rounded_full().bg(c(level_col)))
                                    .child(level_word(rel.level)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_muted))
                            .child(div().text_color(c(t.ui.text)).child(line.title.clone()))
                            .child(
                                words::v_number_revision(&line.number, &line.revision).to_string(),
                            )
                            .children(before.as_ref().map(|(label, n)| {
                                div()
                                    .text_color(c(t.ui.text_faint))
                                    .child(words::compared_with_label_v_n(&label, &n).to_string())
                            })),
                    ),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(step("pdm-review-prev", "arrow-left", "pdm.review_previous"))
                    .child(words::index_of_count(&rel.lines.len(), &(index + 1)).to_string())
                    .child(step("pdm-review-next", "chevron-right", "pdm.review_next")),
            )
            .child(div().flex_1())
            .child(right)
            .into_any_element(),
    )
}

/// The revision released before this release, at its level: its label and
/// its version's number.
fn previous_revision(
    state: &AppState,
    item: pdm_protocol::ItemId,
    rel: &Release,
) -> Option<(String, u32)> {
    let r = state.pdm_revision_before(item, rel)?;
    let n = state.pdm.details.get(&item)?.version(r.version)?.number;
    Some((r.label, n))
}

/// Where what changed in a part from one version to another stands.
enum Changes<'a> {
    Reading,
    Read(&'a crate::pdm_diff::Diff),
    /// One of the two could not be read: why.
    Failed(cad_words::Text),
    /// Not a part after all: its features are not compared.
    NotAPart,
    /// An algorithmic part's script, line by line.
    Lines(&'a crate::pdm_script_diff::ScriptDiff),
}

fn changes(
    state: &AppState,
    from: pdm_protocol::VersionId,
    to: pdm_protocol::VersionId,
) -> Changes<'_> {
    use crate::pdm_compare::Described;
    let c = &state.pdm.compared;
    if let Some(d) = c.changes.get(&(from, to)) {
        return Changes::Read(d);
    }
    if let Some(d) = c.scripts.get(&(from, to)) {
        return Changes::Lines(d);
    }
    for v in [from, to] {
        match c.versions.get(&v) {
            Some(Described::Failed(e)) => return Changes::Failed(e.clone()),
            Some(Described::NotAPart) => return Changes::NotAPart,
            _ => {}
        }
    }
    Changes::Reading
}

/// What changed in a script, in a few words: "3 lines added, 2 removed";
/// "nothing changed".
fn lines_words(d: &crate::pdm_script_diff::ScriptDiff) -> String {
    match (d.added, d.removed) {
        (0, 0) => words::NOTHING_CHANGED.text().into(),
        _ => d.words(),
    }
}

/// What changed, in a few words, what is none left out: "1 added · 2
/// moved · variables changed"; "nothing changed". Features moved, and
/// variables and bodies, count as well as features added, changed and
/// removed: an approver reads this.
fn change_words(d: &crate::pdm_diff::Diff) -> String {
    use crate::pdm_diff::Change;
    let (a, ch, r) = d.counts();
    let moved = d
        .features
        .iter()
        .filter(|f| f.change == Change::Same && f.moved.is_some())
        .count();
    // each the message's choice
    let mut words: Vec<String> = [
        (a, "added"),
        (ch, "changed"),
        (r, "removed"),
        (moved, "moved"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, w)| words::n_features_change(w, &n).to_string())
    .collect();
    if d.variables.iter().any(|v| v.differs) {
        words.push(words::VARIABLES_CHANGED.text().into());
    }
    if d.bodies.iter().any(|b| b.differs) {
        words.push(words::BODIES_CHANGED.text().into());
    }
    if words.is_empty() {
        words::NOTHING_CHANGED.text().into()
    } else {
        words.join(cad_words::app::CLAUSE_SEPARATOR.text())
    }
}

/// Review's features: each feature of the
/// line added, changed or removed since the revision before, what changed
/// in a few words, and Compare in Detail for the whole of it on the item's
/// page; an assembly's components and mates the same way. A
/// drawing compares its properties.
fn feature_changes(
    state_entity: &Entity<AppState>,
    state: &AppState,
    line: &pdm_protocol::ReleaseLine,
    before: &pdm_protocol::Revision,
) -> Option<AnyElement> {
    let title = match line.kind {
        pdm_protocol::ItemKind::Part => words::FEATURES,
        pdm_protocol::ItemKind::Assembly => words::COMPONENTS_AND_MATES,
        pdm_protocol::ItemKind::Drawing => return None,
    };
    let from = before.version;
    let t = &state.theme;
    const SHOWN: usize = 12;
    let muted = |s: String| {
        div()
            .text_size(px(11.5))
            .text_color(c(t.ui.text_muted))
            .child(s)
            .into_any_element()
    };
    // released at this very version before: nothing to compare
    let now = if from == line.version {
        None
    } else {
        Some(changes(state, from, line.version))
    };
    let body = match &now {
        None => muted(words::label_is_this_version_nothing_changed(&before.label).to_string()),
        Some(Changes::NotAPart) => return None,
        Some(Changes::Reading) => muted(words::READING_WHAT_CHANGED.text().into()),
        Some(Changes::Failed(e)) => muted(words::not_read_e(e.clone()).to_string()),
        Some(Changes::Lines(d)) => {
            muted(words::its_script_lines_words(&lines_words(d)).to_string())
        }
        Some(Changes::Read(d)) => {
            match crate::pdm_compare_views::feature_change_rows(t, d, SHOWN, false) {
                Some(list) => list,
                None => muted(if d.is_empty() {
                    words::NOTHING_CHANGED_2.text().into()
                } else if line.kind == pdm_protocol::ItemKind::Assembly {
                    words::NO_COMPONENT_OR_MATE_CHANGED.text().into()
                } else {
                    words::NO_FEATURE_ADDED_CHANGED_REMOVED_OR.text().into()
                }),
            }
        }
    };
    let summary = match &now {
        Some(Changes::Read(d)) => Some(change_words(d)),
        Some(Changes::Lines(d)) => Some(lines_words(d)),
        _ => None,
    };
    Some(
        div()
            .mt(px(6.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(t.ui.text_strong))
                                    .child(title.text()),
                            )
                            .children(summary.map(|w| {
                                div()
                                    .text_size(px(11.))
                                    .text_color(c(t.ui.text_faint))
                                    .child(w)
                            })),
                    )
                    .child(btn(
                        state_entity,
                        t,
                        "pdm-review-compare",
                        words::COMPARE_IN_DETAIL.text(),
                        Some("compare"),
                        Btn::Quiet,
                        "pdm.compare_versions",
                        json!({ "item": line.item, "versions": [from, line.version] }),
                    )),
            )
            .child(body)
            .into_any_element(),
    )
}

/// The right pane while reviewing ("Comparing with the revision
/// before"): the properties side by side, what differs marked, and the
/// submitter's message.
pub fn compare_pane(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let r = state.pdm_review_here()?;
    let t = &state.theme;
    let rel = &r.release;
    let doc = state.active()?.id;
    let l = state.pdm_link(doc)?;
    let line = rel
        .lines
        .iter()
        .find(|x| x.item == l.item && x.version == l.version)?;
    let d = state.pdm.details.get(&line.item);
    let now = d
        .and_then(|d| d.version(line.version))
        .map(|v| v.manifest.clone());
    let before = previous_revision(state, line.item, rel);
    let before_m = before.as_ref().and_then(|(label, _)| {
        let d = d?;
        let r = d
            .revisions
            .iter()
            .find(|r| &r.label == label && r.level == rel.level)?;
        d.version(r.version).map(|v| v.manifest.clone())
    });
    let mut rows: Vec<(String, String, String)> = Vec::new();
    if let Some(m) = &now {
        let b = before_m.clone().unwrap_or_default();
        rows.push((words::TITLE.text().into(), b.title.clone(), m.title.clone()));
        rows.push((
            words::PART_NUMBER.text().into(),
            b.part_number.clone().unwrap_or_default(),
            m.part_number.clone().unwrap_or_default(),
        ));
        let mut keys: std::collections::BTreeSet<String> = m.properties.keys().cloned().collect();
        keys.extend(b.properties.keys().cloned());
        for k in keys {
            let mut name = k.clone();
            if let Some(f) = name.get_mut(..1) {
                f.make_ascii_uppercase();
            }
            rows.push((
                name,
                b.properties.get(&k).cloned().unwrap_or_default(),
                m.properties.get(&k).cloned().unwrap_or_default(),
            ));
        }
        if m.mass_kg.is_some() || b.mass_kg.is_some() {
            let units = state.units();
            let kg = |x: Option<f64>| {
                x.map(|v| units.show(v, cad_core::units::Quantity::Mass))
                    .unwrap_or_default()
            };
            rows.push((
                words::MASS.text().into(),
                kg(b.mass_kg).to_string(),
                kg(m.mass_kg).to_string(),
            ));
        }
        let items = |n: usize| words::n_items(&n).to_string();
        rows.push((
            words::USES.text().into(),
            if before_m.is_some() {
                items(b.references.len())
            } else {
                String::new()
            },
            items(m.references.len()),
        ));
    }
    let (bl, bn) = before.clone().unwrap_or(("—".into(), 0));
    let mut table = div().flex().flex_col();
    table = table.child(
        div()
            .h(px(26.))
            .flex()
            .items_center()
            .text_size(px(10.5))
            .text_color(c(t.ui.text_faint))
            .child(div().w(px(80.)).flex_none())
            .child(div().flex_1().child(if bn > 0 {
                words::bl_v_bn(&bl, &bn).to_string()
            } else {
                words::BEFORE_NONE.text().into()
            }))
            .child(
                div()
                    .flex_1()
                    .child(words::revision_v_number(&line.number, &line.revision).to_string()),
            ),
    );
    for (k, a, b) in rows {
        let differs = before_m.is_some() && a != b;
        table = table.child(
            div()
                .min_h(px(24.))
                .flex()
                .items_center()
                .border_t_1()
                .border_color(c(t.ui.border))
                .text_size(px(11.5))
                .child(
                    div()
                        .w(px(80.))
                        .flex_none()
                        .text_color(c(t.ui.text_faint))
                        .child(k),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(c(t.ui.text_muted))
                        .child(a),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .text_color(c(if differs {
                            t.ui.text_strong
                        } else {
                            t.ui.text_muted
                        }))
                        .when_some_dot(differs, t.pdm.review)
                        .child(b),
                ),
        );
    }
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(12.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::compared_with_bl(&bl).to_string()),
        )
        .child(table);
    if let Some(before) = state.pdm_revision_before(line.item, rel) {
        col = col.children(feature_changes(state_entity, state, line, &before));
    }
    if !rel.message.is_empty() {
        let who = rel
            .submitted_by
            .name
            .split_whitespace()
            .next()
            .unwrap_or(words::THEIR.text())
            .to_owned();
        col = col
            .child(
                div()
                    .mt(px(6.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(words::who_s_message(&who).to_string()),
            )
            .child(
                div()
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(crate::kit::radius(6.))
                    .bg(c(t.ui.bg_base))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .child(format!("\u{201c}{}\u{201d}", rel.message)),
            );
    }
    // the line's own message, for this item alone
    if let Some(m) = &line.message {
        let who = rel
            .submitted_by
            .name
            .split_whitespace()
            .next()
            .unwrap_or(words::THEIR.text())
            .to_owned();
        col = col
            .child(
                div()
                    .mt(px(6.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(words::who_s_message_for_title(&line.title, &who).to_string()),
            )
            .child(
                div()
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(crate::kit::radius(6.))
                    .bg(c(t.ui.bg_base))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .child(format!("\u{201c}{m}\u{201d}")),
            );
    }
    Some(
        div()
            .w(crate::pdm_pane::width(state))
            .flex_none()
            .bg(c(t.ui.bg_surface))
            .rounded(crate::kit::radius(10.))
            .child(col)
            .into_any_element(),
    )
}

trait DotExt {
    fn when_some_dot(self, on: bool, col: cad_theme::Rgba) -> Self;
}

impl DotExt for gpui::Div {
    fn when_some_dot(self, on: bool, col: cad_theme::Rgba) -> Self {
        if on {
            self.child(div().size(px(6.)).flex_none().rounded_full().bg(c(col)))
        } else {
            self
        }
    }
}

/// Reject with a comment: under Reject…, what goes back to Draft and
/// who is told.
pub fn reject_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let Some(Dialog::Reject { release }) = state.pdm.view.dialog.clone() else {
        return None;
    };
    let t = &state.theme;
    let rel = state
        .pdm
        .view
        .review
        .as_ref()
        .map(|r| r.release.clone())
        .filter(|r| r.id == release)
        .or_else(|| {
            let r = &state.pdm.reviews;
            r.waiting
                .iter()
                .chain(r.submitted.iter())
                .find(|x| x.id == release)
                .cloned()
        })?;
    let n = rel.lines.len();
    let count = words::n_items_go(&n).to_string();
    Some(
        gpui::deferred(
            div()
                .absolute()
                .top(px(110.))
                .right(px(state_right_offset(state)))
                .w(px(380.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(14.))
                .rounded(crate::kit::radius(10.))
                .bg(c(t.ui.bg_elevated))
                .border_1()
                .border_color(c(t.ui.border))
                .shadow(crate::kit::float_shadow(t, 8., 24.))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(words::reject_rel(&release_name(&rel)).to_string()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(
                            words::count_back_to_draft_name_is(&count, &rel.submitted_by.name)
                                .to_string(),
                        ),
                )
                .child(input(
                    state_entity,
                    state,
                    "reject.comment",
                    words::WHY_IT_IS_REJECTED.text(),
                    None,
                    3,
                ))
                .children(crate::pdm_doc_views::dialog_error(state))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(crate::pdm_marks::btn(
                            state_entity,
                            t,
                            "pdm-reject-cancel",
                            cad_words::app::CANCEL.text(),
                            None,
                            Btn::Outline,
                            "pdm.dismiss",
                            json!({}),
                        ))
                        .child(crate::pdm_marks::btn(
                            state_entity,
                            t,
                            "pdm-reject-go",
                            words::REJECT_2.text(),
                            Some("x"),
                            Btn::Danger,
                            "pdm.dialog",
                            json!({ "what": "go" }),
                        )),
                ),
        )
        .priority(4)
        .into_any_element(),
    )
}

/// How far from the window's right a popover under the view's top right
/// sits: past the right pane when it shows.
fn state_right_offset(state: &AppState) -> f32 {
    if state.show_properties {
        f32::from(crate::pdm_pane::width(state)) + 40.
    } else {
        30.
    }
}

/// Words for a level, plain.
#[allow(dead_code)]
fn level_text(l: Level) -> &'static str {
    level_word(l)
}

/// The kind's icon beside a line.
#[allow(dead_code)]
fn kind_of(k: ItemKind) -> &'static str {
    kind_icon(k)
}

/// Make Obsolete's question: never undone, so why.
pub fn obsolete_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let Some(Dialog::Obsolete { item, revision, .. }) = state.pdm.view.dialog.clone() else {
        return None;
    };
    let t = &state.theme;
    let title = state
        .pdm
        .summary(item)
        .map(|s| s.title.clone())
        .unwrap_or_else(|| words::THE_ITEM.text().into());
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
            .child(
                div()
                    .w(px(420.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(18.))
                    .rounded(crate::kit::radius(12.))
                    .bg(c(t.ui.bg_surface))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(crate::kit::float_shadow(t, 12., 36.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(ic("ban", 15., t.pdm.obsolete))
                            .child(
                                words::make_title_revision_obsolete(&revision, &title).to_string(),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c(t.ui.text_muted))
                            .child(
                                words::this_cannot_be_undone_revision_stays(&revision).to_string(),
                            ),
                    )
                    .child(input(
                        state_entity,
                        state,
                        "obsolete.reason",
                        words::WHY_IT_IS_OBSOLETE.text(),
                        None,
                        3,
                    ))
                    .children(crate::pdm_doc_views::dialog_error(state))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(crate::pdm_marks::btn(
                                state_entity,
                                t,
                                "pdm-obsolete-cancel",
                                cad_words::app::CANCEL.text(),
                                None,
                                Btn::Outline,
                                "pdm.dismiss",
                                json!({}),
                            ))
                            .child(crate::pdm_marks::btn(
                                state_entity,
                                t,
                                "pdm-obsolete-go",
                                words::MAKE_OBSOLETE.text(),
                                Some("ban"),
                                Btn::Danger,
                                "pdm.dialog",
                                json!({ "what": "go" }),
                            )),
                    ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdm_diff::{Diff, Pair};

    /// An approver reads the summary: a variable changed is said, not
    /// "nothing changed".
    #[test]
    fn what_changed_names_variables_and_bodies_as_well_as_features() {
        let pair = |differs| Pair {
            label: "Width".into(),
            before: Some("10 mm".into()),
            after: Some("12 mm".into()),
            differs,
        };
        let mut d = Diff {
            features: vec![],
            bodies: vec![],
            variables: vec![pair(false)],
            kept_bodies: vec![],
        };
        assert_eq!(change_words(&d), "nothing changed");
        d.variables = vec![pair(true)];
        assert_eq!(change_words(&d), "variables changed");
    }
}
