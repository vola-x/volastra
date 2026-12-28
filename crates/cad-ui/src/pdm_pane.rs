//! The right pane under the PDM: This Part (This Assembly) says what the open document is
//! (its item, its branch and version, its lock, a note), what can be
//! done (Commit, Release, Carry On, New Branch, Ask to Unlock), its
//! versions, and where it is used or what it holds; Browse finds items
//! in a project, opens them, and goes to their pages. Views only.

use crate::app_state::AppState;
use crate::kit::{c, command, ic};
use crate::pdm_browse::Scope;
use crate::pdm_docs::{Access, CommitState, Line};
use crate::pdm_marks::{
    Btn, btn, btn_off, btn_opens, dropdown, heading, input, kind_icon, lock_mark, mono, revision,
    sep, state_mark, thumb,
};
use crate::pdm_tab::{identity_line, row_state, version_list};
use crate::pdm_tree::{Adding, Doing};
use crate::pdm_view::{Others, PaneTab, Versions, passes, words_find};
use crate::targets::Named as _;
use cad_brand::pdm;
use cad_theme::Theme;
use cad_words::ui::pdm_pane as words;
use cad_words::ui::virtual_docs as virtual_words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use pdm_protocol::{ItemKind, ItemSummary};
use serde_json::json;

/// The pane's width, as the property pane's: the right pane's, which
/// its edge drags (kept at Regular density, scaled as before).
pub fn width(state: &AppState) -> gpui::Pixels {
    gpui::px(state.panel_w.get())
}

pub fn render(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let tab = state.pdm.view.pane;
    // the document showing as the PDM has it: a drawing too
    let this = match state.pdm_active_doc().map(|d| state.pdm_doc_kind(d)) {
        Some(ItemKind::Assembly) => words::THIS_ASSEMBLY.text(),
        Some(ItemKind::Drawing) => words::THIS_DRAWING.text(),
        _ => words::THIS_PART.text(),
    };
    let st = state_entity.clone();
    let tabs = crate::controls::segmented(
        "pdm-pane-tabs",
        t,
        crate::controls::Tone::Subtle,
        vec![
            crate::controls::Segment::new(PaneTab::ThisPart, this),
            crate::controls::Segment::new(PaneTab::Browse, words::BROWSE.text()),
        ],
        Some(&tab),
        move |v, _, cx| {
            st.update(cx, |s, cx| {
                s.run(
                    "pdm.ui",
                    json!({ "what": "pane", "value": if v == PaneTab::Browse { "browse" } else { "this" } }),
                );
                cx.notify();
            })
        },
    );
    // a server of another version: the pane says so, as the tab does,
    // rather than offer what every command would refuse
    let body = match (state.pdm_mismatch_words(), tab) {
        (Some(m), _) => mismatch(state_entity, t, &m),
        (None, PaneTab::ThisPart) => this_part(state_entity, state),
        (None, PaneTab::Browse) => browse(state_entity, state),
    };
    div()
        .w(width(state))
        .flex_none()
        .flex()
        .flex_col()
        .bg(c(t.ui.bg_surface))
        .rounded(crate::kit::radius(10.))
        .overflow_hidden()
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_between()
                .px(px(12.))
                .py(px(8.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(pdm!()),
                )
                .child(tabs),
        )
        .child(body)
        .into_any_element()
}

/// The PDM's This Part panel, or its Browse panel (`browsing`): each a
/// panel of its own in the docks, the dock's
/// header naming it, so neither has the pane's title or switch.
pub fn panel(state_entity: &Entity<AppState>, state: &AppState, browsing: bool) -> AnyElement {
    let t = &state.theme;
    let body = match (state.pdm_mismatch_words(), browsing) {
        (Some(m), _) => mismatch(state_entity, t, &m),
        (None, false) => this_part(state_entity, state),
        (None, true) => browse(state_entity, state),
    };
    div()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .flex()
        .flex_col()
        .child(body)
        .into_any_element()
}

/// The pane while the server speaks another version: the tab's card in
/// short, Check Again, and the tab for the rest.
fn mismatch(
    state_entity: &Entity<AppState>,
    t: &Theme,
    m: &crate::pdm_version::Mismatch,
) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .p(px(12.))
        .child(
            div()
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .rounded(crate::kit::radius(8.))
                .border_1()
                .border_color(c(t.ui.error))
                .bg(c(t.ui.error_bg))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(8.))
                        .child(ic("warn", 15., t.ui.error))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(m.title.render().into_owned()),
                        ),
                )
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(11.5))
                        .line_height(px(17.))
                        .text_color(c(t.ui.text))
                        .child(m.body.render().into_owned()),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .child(btn(
                            state_entity,
                            t,
                            "pdm-pane-check-again",
                            words::CHECK_AGAIN.text(),
                            None,
                            Btn::Outline,
                            "pdm.check_server",
                            json!({}),
                        ))
                        .child(btn(
                            state_entity,
                            t,
                            "pdm-pane-open-tab",
                            words::OPEN_IMBREX.text(),
                            None,
                            Btn::Quiet,
                            "pdm.show",
                            json!({}),
                        )),
                ),
        )
        .into_any_element()
}

/// An extension's tab under the PDM: its report and the PDM share the
/// right pane, a tab row over them.
pub fn shared(
    state_entity: &Entity<AppState>,
    state: &AppState,
    report: Option<AnyElement>,
) -> AnyElement {
    let on_report = !state.pdm.view.ext_pane_pdm && report.is_some();
    tabbed(
        state_entity,
        state,
        Own {
            id: "pdm-ext-pane",
            label: words::REPORT.text(),
            what: "ext_pane",
            value: "report",
        },
        on_report,
        report,
        crate::extension_views::report_width(state),
    )
}

/// A sketch open under the PDM: the solver's details
/// and the PDM share the right pane as an extension's report does, the
/// details first; the verdict dock opens them.
pub fn shared_sketch(
    state_entity: &Entity<AppState>,
    state: &AppState,
    details: Option<AnyElement>,
) -> AnyElement {
    tabbed(
        state_entity,
        state,
        Own {
            id: "pdm-sketch-pane",
            label: words::SKETCH.text(),
            what: "sketch_pane",
            value: "sketch",
        },
        !state.pdm.view.sketch_pane_pdm,
        details,
        width(state),
    )
}

/// What shares the right pane with the PDM: its tab's id and label, and
/// the `pdm.ui` switch that picks it.
struct Own {
    id: &'static str,
    label: &'static str,
    what: &'static str,
    value: &'static str,
}

fn tabbed(
    state_entity: &Entity<AppState>,
    state: &AppState,
    own: Own,
    on_own: bool,
    body: Option<AnyElement>,
    w: gpui::Pixels,
) -> AnyElement {
    let t = &state.theme;
    let on_own = on_own && body.is_some();
    let st = state_entity.clone();
    let tabs = crate::controls::segmented(
        own.id,
        t,
        crate::controls::Tone::Pane,
        vec![
            crate::controls::Segment::new(true, own.label),
            crate::controls::Segment::new(false, pdm!()),
        ],
        Some(&on_own),
        move |v, _, cx| {
            st.update(cx, |s, cx| {
                s.run(
                    "pdm.ui",
                    json!({ "what": own.what, "value": if v { own.value } else { "pdm" } }),
                );
                cx.notify();
            })
        },
    );
    // the PDM's side is what the pane shows alone: a review's compare,
    // else This Part and Browse
    let body = match (on_own, body) {
        (true, Some(b)) => b,
        _ => crate::pdm_release_views::compare_pane(state_entity, state)
            .unwrap_or_else(|| render(state_entity, state)),
    };
    div()
        .w(w)
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex_none()
                .p(px(4.))
                .rounded(crate::kit::radius(10.))
                .bg(c(t.ui.bg_surface))
                .child(tabs),
        )
        .child(div().flex_1().min_h_0().flex().child(body))
        .into_any_element()
}

/// Another branch merged into the one shown, whether or not it
/// is locked; none where the part has no other.
fn merge_btn(
    state_entity: &Entity<AppState>,
    state: &AppState,
    doc: cad_core::ids::DocId,
) -> Option<AnyElement> {
    use cad_words::ui::pdm_merge as merge;
    let t = &state.theme;
    let (item, into) = state.merge_branch_of(doc)?;
    if !state.merge_offered(item, Some(doc)) {
        return None;
    }
    let why = state.merge_into_refused(item, into).or_else(|| {
        state
            .merge_choices(item, into)
            .is_empty()
            .then(|| merge::THE_OTHER_BRANCHES_HAVE_NOTHING_NEW.into())
    });
    Some(match why {
        None => btn_opens(
            state_entity,
            t,
            "pdm-pane-merge",
            merge::MERGE_DOTS.text(),
            Some("branch"),
            Btn::Outline,
            "pdm.merge",
            json!({ "item": item, "into": into }),
        )
        .into_any_element(),
        Some(why) => btn_off(
            t,
            "pdm-pane-merge",
            merge::MERGE_DOTS.text(),
            Some(ic("branch", 13., t.ui.text_faint).into_any_element()),
            why.render().into_owned(),
        )
        .into_any_element(),
    })
}

/// A line of the identity section: an icon, words, and what sits at its
/// right.
/// This part's Release… button, greyed with the reason while its part
/// numbers clash: Volastra knows before the server is
/// asked, and the server refuses it too.
fn release_btn(
    state_entity: &Entity<AppState>,
    state: &AppState,
    doc: cad_core::ids::DocId,
    label: impl Into<String>,
    args: serde_json::Value,
) -> AnyElement {
    let t = &state.theme;
    match state.pdm_numbers_refused(doc) {
        Some((why, fix)) => btn_off(
            t,
            "pdm-pane-release",
            label,
            None,
            crate::pdm_release::numbers_refusal(why, fix).to_string(),
        )
        .into_any_element(),
        None => btn(
            state_entity,
            t,
            "pdm-pane-release",
            label,
            None,
            Btn::Outline,
            "pdm.release",
            args,
        )
        .into_any_element(),
    }
}

fn fact_line(t: &Theme, icon: &str, text: String, right: Option<AnyElement>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(ic(icon, 12., t.ui.text_faint))
        .child(div().flex_1().min_w_0().truncate().child(text))
        .children(right)
}

/// How far a document's Add is, under This Part's heading while it goes: what it does now, its upload's bar, bytes and time
/// left, and the Add's tree's count with Show Progress when it is in one.
fn adding_block(
    state_entity: &Entity<AppState>,
    state: &AppState,
    doc: cad_core::ids::DocId,
    a: Adding,
) -> AnyElement {
    use crate::pdm_transfers as tr;
    let t = &state.theme;
    let ts = tr::shown(&state.pdm.transfers, std::time::Instant::now());
    let (said, share, detail): (String, _, Option<String>) = match a {
        Adding::Tree { added, of } => {
            let (rate, left) = state.pdm_tree_pace();
            (
                words::added_of_added(added, of).to_string(),
                Some(added as f32 / of.max(1) as f32),
                Some(crate::pdm_tree_view::pace_words(rate, left).to_string()),
            )
        }
        Adding::Waiting => (words::WAITING.text().to_owned(), None, None),
        Adding::Doing(d, item) => {
            let x = item
                .and_then(|id| tr::sending(&ts, id))
                .filter(|x| x.finished.is_none());
            match (d, x) {
                (Doing::Uploading(p), Some(x)) => {
                    let (done, total) = (tr::bytes_words(x.done), tr::bytes_words(x.total));
                    let more = match x.left {
                        Some(l) => words::done_of_total_left(&done, &tr::wait_words(l), &total),
                        None => words::done_of_total(&done, &total),
                    };
                    (
                        words::uploading_p(p).to_string(),
                        Some(tr::fraction(x)),
                        Some(more.to_string()),
                    )
                }
                _ => (
                    crate::pdm_tree_view::doing_words(d, false).to_string(),
                    None,
                    None,
                ),
            }
        }
    };
    // the Add's tree the document is in, reopened at where it is
    let tree = state
        .pdm
        .tree
        .as_ref()
        .filter(|t| t.running && (t.top == doc || t.items.iter().any(|i| i.doc == Some(doc))))
        .map(|t| t.top);
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .when(share.is_none(), |d| {
                    d.child(crate::kit::spinner("pdm-pane-adding", 13., t.ui.text_faint))
                })
                .child(said),
        )
        .children(share.map(|share| {
            div()
                .w_full()
                .h(px(4.))
                .rounded(px(2.))
                .overflow_hidden()
                .bg(c(t.ui.bg_selected))
                .child(div().h_full().w(gpui::relative(share)).bg(c(t.ui.info)))
        }))
        .children(detail.map(|d| {
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(d)
        }))
        .children(tree.map(|top| {
            div().pt(px(4.)).child(btn(
                state_entity,
                t,
                "pdm-pane-progress",
                words::SHOW_PROGRESS.text(),
                None,
                Btn::Outline,
                "pdm.commit",
                json!({ "doc": top.0 }),
            ))
        }))
        .into_any_element()
}

/// This Part: the open document in the PDM.
fn this_part(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    // the drawing showing, else the part or assembly (a drawing is an item as a part is)
    let Some(doc) = state.pdm_active_doc() else {
        return empty(t, words::OPEN_A_PART_ASSEMBLY_OR_DRAWING.text());
    };
    // its file on its way from Imbrex, or being read: what it is in Imbrex
    // is known once it is open
    if state.tab_waits_for_file() {
        return empty(t, words::OPENING.text());
    }
    let access = state.pdm_access(doc);
    let kind = state.pdm_doc_kind(doc);
    let label = state.pdm_doc_label(doc).unwrap_or_default();
    let mut col = div().flex().flex_col();
    let Some(l) = state.pdm_link(doc).cloned() else {
        // kept in its assembly's file: nothing of Imbrex's by itself
        let inside = state.doc(doc).and_then(|d| state.virtual_saved_in(d));
        // not in the PDM yet: its first commit adds it. While it goes,
        // how far it is, never the folder its file went to in the cache
        // (it looked unfinished)
        let adding = state.pdm_doc_adding(doc).or_else(|| {
            state
                .pdm
                .docs
                .committing
                .contains(&doc)
                .then_some(Adding::Doing(Doing::Adding, None))
        });
        return col
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(thumb(t, kind, 40.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(t.ui.text_strong))
                                            .child(label.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(c(t.ui.text_muted))
                                            .child(if adding.is_some() {
                                                words::ADDING_TO_IMBREX_NOW.text()
                                            } else if inside.is_some() {
                                                virtual_words::VIRTUAL.text()
                                            } else {
                                                words::NOT_IN_IMBREX.text()
                                            }),
                                    ),
                            ),
                    )
                    .children(adding.is_none().then(|| {
                        div()
                            .text_size(px(11.5))
                            .line_height(px(17.))
                            .text_color(c(t.ui.text_muted))
                            .child(match &inside {
                                Some(at) => at.to_string(),
                                None => match &state.pdm_doc_path(doc) {
                                    Some(p) if !state.pdm_in_cache(p) => {
                                        words::saved_in_p_add_it_to(
                                            &(crate::file_views::home_relative(
                                                p.parent().unwrap_or(p),
                                            )),
                                        )
                                        .to_string()
                                    }
                                    // a file in the cache: no folder of the user's
                                    Some(_) => words::ADD_IT_TO_IMBREX_FOR_VERSIONS.text().into(),
                                    None => words::NOT_SAVED_YET_ADD_IT_TO.text().into(),
                                },
                            })
                    }))
                    .child({
                        let p = &state.pdm;
                        if let Some(a) = adding {
                            // under way: saved, measured, sent
                            adding_block(state_entity, state, doc, a)
                        } else if inside.is_some() {
                            // Add refuses it: it has no file of its own yet
                            btn(
                                state_entity,
                                t,
                                "pdm-pane-save-out",
                                virtual_words::SAVE_TO_ITS_OWN_FILE.text(),
                                None,
                                Btn::Primary,
                                "assembly.save_out",
                                json!({}),
                            )
                            .into_any_element()
                        } else if p.projects_loaded && p.projects.is_empty() && !p.org_admin() {
                            // said here, not only in the status bar: Add
                            // would refuse
                            div()
                                .text_size(px(11.5))
                                .line_height(px(17.))
                                .text_color(c(t.ui.warning))
                                .child(words::YOU_ARE_IN_NO_PROJECT_YET.text())
                                .into_any_element()
                        } else {
                            btn(
                                state_entity,
                                t,
                                "pdm-pane-add",
                                words::ADD_TO_IMBREX.text(),
                                Some("upload"),
                                Btn::Primary,
                                "pdm.commit",
                                json!({ "doc": doc.0 }),
                            )
                            .into_any_element()
                        }
                    }),
            )
            .into_any_element();
    };
    let item = l.item;
    let p = &state.pdm;
    let detail = p.details.get(&item);
    let s = p.summary(item);
    let n = detail
        .and_then(|d| d.version(l.version))
        .map(|v| v.number)
        .unwrap_or(0);
    let branch = state.pdm_branch_of(&l);
    let branch_obj = branch.and_then(|b| {
        detail
            .and_then(|d| d.item.as_ref())
            .and_then(|i| i.branches.iter().find(|x| x.id == b))
    });
    // a branch is nobody's: it goes by its name
    let branch_name = branch_obj.map_or("branch", |b| b.name.as_str());
    let changed = state.pdm_has_changes(doc);
    let me = p.me_id();
    let first = |name: &str| name.split_whitespace().next().unwrap_or(name).to_owned();
    // where a commit is (the changes going, one under way, one done)
    let mut status: Option<AnyElement> = None;
    // the line under the name: where it is and what it is
    let (where_text, right, note, buttons): (
        String,
        Option<AnyElement>,
        Option<String>,
        Vec<AnyElement>,
    ) = match &access {
        Access::Editing { .. } => {
            // the button says what Commit would do, and cannot be pressed
            // when it would do nothing (a Commit that said nothing when
            // nothing had changed)
            let cs = state.pdm_commit_state(doc);
            let next = detail
                .map(|d| d.versions.iter().map(|v| v.number).max().unwrap_or(0) + 1)
                .unwrap_or(n + 1);
            status = Some(commit_status(t, &cs, n, next));
            let commit = match &cs {
                CommitState::Changed(_) => btn(
                    state_entity,
                    t,
                    "pdm-pane-commit",
                    format!("{}…", cs.label()),
                    Some("upload"),
                    Btn::Primary,
                    "pdm.commit",
                    json!({ "doc": doc.0 }),
                )
                .into_any_element(),
                CommitState::Committing => btn_off(
                    t,
                    "pdm-pane-commit",
                    cs.label(),
                    Some(crate::kit::spinner(
                        "pdm-pane-commit-spin",
                        13.,
                        t.ui.text_faint,
                    )),
                    words::SAVING_IT_AND_SENDING_THE_NEW.text(),
                )
                .into_any_element(),
                CommitState::Nothing | CommitState::Done(_) => btn_off(
                    t,
                    "pdm-pane-commit",
                    cs.label(),
                    Some(ic("upload", 13., t.ui.text_faint).into_any_element()),
                    words::NOTHING_CHANGED_SINCE_THE_LAST_COMMIT.text(),
                )
                .into_any_element(),
            };
            let mut b = vec![commit];
            b.push(release_btn(
                state_entity,
                state,
                doc,
                words::RELEASE.text(),
                json!({ "doc": doc.0 }),
            ));
            (
                words::branch_name_v_n_else(
                    &branch_name,
                    &(if changed { words::CHANGED.text() } else { "" }),
                    &n,
                )
                .to_string(),
                Some(lock_mark(t, true, "", 11.5).into_any_element()),
                None,
                b,
            )
        }
        // a lock is the person's: carried on here
        Access::Locked { branch, lock } if Some(lock.user.id) == me => (
            words::branch_name_v_n_on_name(&branch_name, &n, &lock.device.name).to_string(),
            Some(lock_mark(t, true, "", 11.5).into_any_element()),
            Some(words::you_have_this_branch_locked_on(&n, &lock.device.name).to_string()),
            vec![
                btn(
                    state_entity,
                    t,
                    "pdm-pane-carry",
                    words::CARRY_ON_HERE.text(),
                    Some("lock"),
                    Btn::Primary,
                    "pdm.lock",
                    json!({ "doc": doc.0, "branch": branch }),
                )
                .into_any_element(),
                btn_opens(
                    state_entity,
                    t,
                    "pdm-pane-branch",
                    words::new_branch_from_v_n(&n).to_string(),
                    Some("branch"),
                    Btn::Outline,
                    "pdm.branch",
                    json!({ "doc": doc.0 }),
                )
                .into_any_element(),
            ],
        ),
        Access::Locked { branch, lock } => {
            let who = first(&lock.user.name);
            (
                words::who_s_branch_v_n_read(&n, &who).to_string(),
                Some(lock_mark(t, false, &lock.user.name, 11.5).into_any_element()),
                Some(
                    if state.pdm_nothing_committed(doc) {
                        words::name_has_it_locked_nothing_committed
                    } else {
                        words::name_has_had_this_branch_locked
                    }(
                        &n,
                        &lock.user.name,
                        &(crate::pdm_time::when(lock.taken_at, crate::pdm_time::now_ms())),
                    )
                    .to_string(),
                ),
                vec![
                    btn_opens(
                        state_entity,
                        t,
                        "pdm-pane-branch",
                        words::new_branch_from_v_n(&n).to_string(),
                        Some("branch"),
                        Btn::Primary,
                        "pdm.branch",
                        json!({ "doc": doc.0 }),
                    )
                    .into_any_element(),
                    btn(
                        state_entity,
                        t,
                        "pdm-pane-ask",
                        words::ask_who_to_unlock(&who).to_string(),
                        Some("message"),
                        Btn::Outline,
                        "pdm.ask_unlock",
                        json!({ "branch": branch, "who": who }),
                    )
                    .into_any_element(),
                ],
            )
        }
        Access::Released { label } => {
            let r = detail
                .and_then(|d| d.version(l.version))
                .and_then(|v| v.revisions.iter().max_by_key(|r| r.at))
                .cloned();
            let approved = r
                .as_ref()
                .and_then(|r| {
                    p.reviews
                        .done
                        .iter()
                        .chain(p.reviews.submitted.iter())
                        .find(|x| x.id == r.release)
                })
                .map(|x| {
                    x.approvals
                        .iter()
                        .map(|a| a.by.name.clone())
                        .collect::<Vec<_>>()
                        .join(cad_words::app::LIST_SEPARATOR.text())
                })
                .filter(|a| !a.is_empty());
            let note = words::released_at_a_a_release_never(
                &(approved
                    .map(|a| words::approved_by_a(&a).to_string())
                    .unwrap_or_default()),
                &(r.as_ref()
                    .map(|r| crate::pdm_time::date(r.at))
                    .unwrap_or_default()),
            )
            .to_string();
            let mut b = vec![
                btn_opens(
                    state_entity,
                    t,
                    "pdm-pane-branch",
                    words::new_branch_from_label(&label).to_string(),
                    Some("branch"),
                    Btn::Primary,
                    "pdm.branch",
                    json!({ "doc": doc.0 }),
                )
                .into_any_element(),
            ];
            // a prototype goes on to production from here: the same
            // version released again
            let revisions = detail
                .and_then(|d| d.version(l.version))
                .map(|v| v.revisions.clone())
                .unwrap_or_default();
            if let Some((label, Some(level))) = crate::pdm_release::release_offer(&revisions) {
                b.push(release_btn(
                    state_entity,
                    state,
                    doc,
                    label,
                    json!({ "doc": doc.0, "level": level.as_str() }),
                ));
            }
            b.extend(crate::pdm_doc_views::open_locked(
                state_entity,
                state,
                item,
                "pdm-pane-locked",
            ));
            (
                words::v_n_released_label(&label, &n).to_string(),
                None,
                Some(note),
                b,
            )
        }
        // carrying the branch on and a new branch, the buttons Start
        // Editing's card offers, side by side
        Access::Unlocked { .. } | Access::Committed => {
            let se = state.pdm_start_editing(doc, item, l.version, state.pdm_carry_of(doc));
            let mut b: Vec<AnyElement> = se
                .choices
                .into_iter()
                .map(|ch| {
                    let label = match (ch.id, ch.cmd) {
                        (_, "pdm.open_branch_head") => words::OPEN_LOCKED_BRANCH.text(),
                        ("pdm-edit-carry", _) => words::CARRY_ON.text(),
                        _ => words::NEW_BRANCH.text(),
                    };
                    let theme = t.clone();
                    let tip = ch.sub.clone();
                    btn(
                        state_entity,
                        t,
                        format!("pdm-pane-{}", ch.id.trim_start_matches("pdm-")),
                        label,
                        Some(ch.icon),
                        if ch.main { Btn::Primary } else { Btn::Outline },
                        ch.cmd,
                        ch.args,
                    )
                    .tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx))
                    .into_any_element()
                })
                .collect();
            b.push(release_btn(
                state_entity,
                state,
                doc,
                words::RELEASE.text(),
                json!({ "doc": doc.0 }),
            ));
            match &access {
                Access::Unlocked { .. } => (
                    words::branch_name_v_n(&branch_name, &n).to_string(),
                    Some(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_faint))
                            .child(ic("lock-open", 11.5, t.ui.text_faint))
                            .child(words::NOT_LOCKED.text())
                            .into_any_element(),
                    ),
                    None,
                    b,
                ),
                _ => (
                    if l.line == Line::Main {
                        words::main_v_n(&n).to_string()
                    } else {
                        words::v_n_committed(&n).to_string()
                    },
                    None,
                    Some(
                        se.note
                            .unwrap_or_else(|| words::v_n_is_committed_and_cannot(&n).to_string()),
                    ),
                    b,
                ),
            }
        }
        Access::Local => (String::new(), None, None, vec![]),
    };
    let identity = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(12.))
        .pb(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(crate::pdm_marks::thumb_at(
                    state, l.item, l.version, kind, 40.,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .truncate()
                                .child(s.map(|s| s.title.clone()).unwrap_or_else(|| label.clone())),
                        )
                        .child(identity_line(state, item, 11.)),
                ),
        )
        .child(fact_line(t, "branch", where_text, right))
        .children(note.map(|n| {
            div()
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(c(t.ui.text_muted))
                .child(n)
        }))
        .children(status)
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .children(buttons)
                .children(merge_btn(state_entity, state, doc))
                .child(div().flex_1())
                .child(btn(
                    state_entity,
                    t,
                    "pdm-pane-more",
                    "",
                    Some("more"),
                    Btn::Quiet,
                    "pdm.open_item",
                    json!({ "item": item }),
                )),
        );
    col = col.child(identity).child(rule(t));
    // versions
    let mode = p.view.pane_versions;
    let st = state_entity.clone();
    let tabs = crate::controls::segmented(
        "pdm-pane-versions",
        t,
        crate::controls::Tone::Subtle,
        vec![
            crate::controls::Segment::new(Versions::All, words::ALL.text()),
            crate::controls::Segment::new(Versions::Revisions, words::REVISIONS.text()),
            crate::controls::Segment::new(Versions::Releases, words::RELEASES.text()),
        ],
        Some(&mode),
        move |m, _, cx| {
            st.update(cx, |s, cx| {
                s.run(
                    "pdm.ui",
                    json!({ "what": "pane_versions", "value": m.as_str() }),
                );
                cx.notify();
            })
        },
    );
    col = col
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(12.))
                .pt(px(8.))
                .pb(px(4.))
                .child(heading(t, words::VERSIONS.text()))
                .child(tabs),
        )
        // in line with Versions over it
        .child(div().px(px(2.)).child(crate::pdm_tab::branches_row(
            state_entity,
            t,
            "pane_branches",
            p.view.pane_branches,
        )))
        // a gap under the last row, so its highlight clears the rule
        .child(
            div().px(px(4.)).pb(px(8.)).child(version_list(
                state_entity,
                state,
                item,
                mode,
                Others::Folded,
                // what shows is the document's own: nothing to select
                crate::pdm_tab::Selection::Off,
                "pane_version",
                true,
                Some(doc),
                // the document's branch and where it came from
                p.view
                    .pane_branches
                    .then(|| state.pdm_branch_of(&l))
                    .flatten(),
                None,
            )),
        )
        .child(rule(t));
    // its configurations, folded until asked for: one item, one revision
    // and one lock hold them all
    if let Some(section) = crate::configurations_view::pdm_section(state_entity, state, doc) {
        col = col.child(section).child(rule(t));
    }
    // what uses it, or (an assembly) what it holds; nothing uses a
    // drawing, and what it shows is its Models tab's
    if kind != ItemKind::Drawing {
        col = col.child(crate::pdm_refs_views::uses_section(
            state_entity,
            state,
            doc,
            item,
        ));
    }
    let (pane, scroll) = crate::controls::scroll_y("pdm-pane");
    let pane = pane.size_full().child(col);
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_1()
                .min_h_0()
                .child(crate::controls::with_thumb(pane, scroll, true, t)),
        )
        .child(
            div()
                .id("pdm-pane-item-page")
                .flex_none()
                .h(px(38.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .border_t_1()
                .border_color(c(t.ui.border))
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .cursor_pointer()
                .hover(|x| x.bg(c(t.ui.bg_hover)))
                .child(ic("layers", 13., t.ui.text_muted))
                .child(div().flex_1().child(words::OPEN_ITEM_PAGE.text()))
                .child(ic("chevron-right", 12., t.ui.text_faint))
                .on_click(command(
                    state_entity,
                    "pdm.open_item",
                    json!({ "item": item }),
                )),
        )
        .into_any_element()
}

pub(crate) fn rule(t: &Theme) -> Div {
    div().h(px(1.)).flex_none().bg(c(t.ui.border))
}

fn empty(t: &Theme, text: &str) -> AnyElement {
    div()
        .flex_1()
        .p(px(16.))
        .text_size(px(12.))
        .text_color(c(t.ui.text_faint))
        .child(text.to_owned())
        .into_any_element()
}

/// The search field of Insert from the PDM's dialog (its own: the pane's
/// Browse keeps what it had).
pub const INSERT_SEARCH: &str = "insert.search";

/// The search field of the start page's Browse (its own, as the dialog's).
pub const START_SEARCH: &str = "start.search";

/// Where the PDM's library is drawn: the right pane's Browse, Insert from
/// the PDM's dialog, or the start page's Browse. One list
/// for all, each with its own search and selection; the project and the
/// filters are the pane's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Library {
    Pane,
    Insert,
}

impl Library {
    fn search(self) -> &'static str {
        match self {
            Library::Pane => "pane.search",
            Library::Insert => INSERT_SEARCH,
        }
    }

    /// The word its element ids and names carry.
    fn word(self) -> &'static str {
        match self {
            Library::Pane => "browse",
            Library::Insert => "insert",
        }
    }

    fn selected(self, state: &AppState) -> Option<pdm_protocol::ItemId> {
        let v = &state.pdm.view;
        match self {
            Library::Pane => v.pane_selected,
            Library::Insert => v.insert_selected,
        }
    }

    /// The `pdm.ui` word that selects a row.
    fn select(self) -> &'static str {
        match self {
            Library::Pane => "pane_select",
            Library::Insert => "insert_select",
        }
    }

    /// The items it lists of a project's: in the dialog, only what goes into
    /// an assembly, or parts for an Import (`import`).
    fn takes(self, s: &ItemSummary, import: bool) -> bool {
        match self {
            Library::Insert if import => s.kind == ItemKind::Part,
            Library::Insert => s.kind != ItemKind::Drawing,
            _ => true,
        }
    }
}

/// Browse: a project's items, searched, filtered; the one selected with
/// Open, Open Version… and Item Page under the list.
fn browse(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    browse_at(state_entity, state, Library::Pane)
}

/// Browse where `at` says: the library, the item selected under it.
fn browse_at(state_entity: &Entity<AppState>, state: &AppState, at: Library) -> AnyElement {
    let selected = at
        .selected(state)
        .and_then(|i| state.pdm.lists.summary(i).cloned());
    library(state_entity, state, at)
        .children(selected.map(|s| selected_card(state_entity, state, &s, at)))
        .into_any_element()
}

/// The PDM's library (`at`: where it is drawn): the search field, the
/// project and the kinds shown, and the project's items, each with its
/// thumbnail, number, revision, state and lock. A click selects one; a
/// double-click opens it (the pane) or puts it in the assembly (the dialog).
/// The pane's rows drag into an assembly's view, which puts them where they
/// are let go.
pub(crate) fn library(state_entity: &Entity<AppState>, state: &AppState, at: Library) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let scope = p.view.pane_scope();
    let project = match scope {
        Some(Scope::Project(pr)) => Some(pr),
        _ => None,
    };
    let q = p.view.text(at.search()).to_owned();
    let words = !q.trim().is_empty();
    // the words find what the lists hold (titles, part numbers) at once,
    // and what the server finds (properties, titles near them) as it answers
    let pane_found = p.pane_found.get(at.search());
    let found = scope
        .and_then(|sc| pane_found.and_then(|f| f.for_now(sc, &q, &sc.filters(&p.view.filters))));
    let sending = found.is_none() && pane_found.is_some_and(|f| f.sending);
    let row_passes = |s: &ItemSummary| passes(s, row_state(state, s), &p.view.filters, p.me_id());
    let import = importing(state);
    // what the words find that a filter hides
    let mut hidden = 0usize;
    let items: Vec<ItemSummary> = match scope {
        None => Vec::new(),
        Some(Scope::Project(pr)) => p
            .lists
            .get(&pr)
            .map(|l| {
                l.iter()
                    .filter(|s| at.takes(s, import))
                    .filter(|s| words_find(s, &q) || found.is_some_and(|f| f.items.contains(&s.id)))
                    .filter(|s| {
                        let on = row_passes(s);
                        hidden += usize::from(!on);
                        on
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default(),
        // every project: what the server found, best first, then what the
        // lists here hold that it has not said (typed since, or added since)
        Some(Scope::All) => {
            let mut seen = std::collections::HashSet::new();
            let mut all: Vec<ItemSummary> = found
                .into_iter()
                .flat_map(|f| f.order.iter())
                .filter_map(|&id| p.lists.summary(id))
                .chain(p.lists.known().filter(|s| words_find(s, &q)))
                .filter(|s| seen.insert(s.id))
                .filter(|s| at.takes(s, import) && row_passes(s))
                .cloned()
                .collect();
            // no words: by title, as a project's list is
            if !words {
                all.sort_by_cached_key(|s| s.title.to_lowercase());
            }
            all
        }
    };
    let elsewhere: &[(pdm_protocol::ProjectId, u32)] =
        found.map(|f| f.elsewhere.as_slice()).unwrap_or_default();
    // every project's: the server answers the first of many
    let more = (scope == Some(Scope::All))
        .then(|| found.map(|f| f.total as usize))
        .flatten()
        .filter(|&n| n > items.len());
    let me = p.me_id();
    let chosen = at.selected(state);
    let mut list = div().flex().flex_col().px(px(6.)).gap(px(1.));
    for s in &items {
        let on = chosen == Some(s.id);
        let st = row_state(state, s);
        let id = s.id;
        let st2 = state_entity.clone();
        let mut row = div()
            .id(gpui::SharedString::from(format!(
                "pdm-{}-{}",
                at.word(),
                s.id.0
            )))
            .h(px(42.))
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(crate::kit::radius(6.))
            .cursor_pointer()
            .child(crate::pdm_marks::item_thumb(state, s, 30.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .text_size(px(12.5))
                            .text_color(c(t.ui.text_strong))
                            .child(ic(kind_icon(s.kind), 11., t.ui.text_faint))
                            .child(div().min_w_0().truncate().child(s.title.clone())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(mono(
                                t,
                                s.number_shown().unwrap_or_default().to_owned(),
                                10.5,
                                t.ui.text_faint,
                            ))
                            .children(s.revision.as_ref().map(|r| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .child(sep(t))
                                    .child(revision(t, r, 10.5, false))
                            }))
                            .child(sep(t))
                            .child(state_mark(t, st, 10.5))
                            .children((project.is_none()).then(|| {
                                div()
                                    .flex()
                                    .min_w_0()
                                    .items_center()
                                    .gap(px(4.))
                                    .child(sep(t))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(10.5))
                                            .text_color(c(t.ui.text_faint))
                                            .child(p.project_name(s.project)),
                                    )
                            })),
                    ),
            )
            .children(
                s.locks
                    .first()
                    .map(|l| lock_mark(t, Some(l.user.id) == me, &l.user.name, 10.5)),
            )
            .on_click(move |ev, _, cx| {
                st2.update(cx, |s, cx| {
                    match (ev.click_count() >= 2, at) {
                        (true, Library::Pane) => {
                            s.run("pdm.open_version", json!({ "item": id }));
                        }
                        (true, Library::Insert) => {
                            s.run("pdm.dialog", json!({ "what": "go" }));
                        }
                        _ => {
                            s.run("pdm.ui", json!({ "what": at.select(), "item": id }));
                        }
                    }
                    cx.notify();
                })
            });
        // the pane's rows drag into an assembly's view
        if at == Library::Pane && s.kind != ItemKind::Drawing {
            let theme = state.theme.clone();
            row = row.on_drag(
                crate::pdm_browse_views::ItemDrag {
                    item: s.id,
                    title: s.title.clone(),
                },
                move |d, _, _, cx| {
                    gpui::AppContext::new(cx, |_| {
                        crate::drawing_panels::StyleDragGhost::new(d.title.clone(), &theme)
                    })
                },
            );
        }
        row = if on {
            row.bg(c(t.ui.bg_selected))
        } else {
            row.hover(|x| x.bg(c(t.ui.bg_hover)))
        };
        list = list.child(row);
    }
    if items.is_empty() {
        let project_name = project.map(|pr| p.project_name(pr)).unwrap_or_default();
        let all = scope == Some(Scope::All);
        // every project's list comes filtered: a filter on may be why
        let filtered = hidden > 0 || (all && found.is_some() && p.view.filters.any());
        let said = match scope {
            None => words::NO_PROJECT_YET.text().to_owned(),
            Some(Scope::Project(pr)) if !p.lists.contains_key(&pr) => {
                words::LOADING.text().to_owned()
            }
            Some(Scope::All) if found.is_none() && !words => words::LOADING.text().to_owned(),
            _ if filtered && words => words::NOTHING_MATCHES_WITH_THE_FILTERS_ON.text().to_owned(),
            _ if filtered => words::NOTHING_PASSES_THE_FILTERS.text().to_owned(),
            _ if !words => words::NO_ITEMS_YET.text().to_owned(),
            _ if sending => words::SEARCHING.text().to_owned(),
            _ if !elsewhere.is_empty() => {
                words::nothing_matches_in_project_name(&project_name).to_string()
            }
            _ => words::NOTHING_MATCHES.text().to_owned(),
        };
        list = list.child(
            div()
                .p(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(div().flex_1().min_w_0().child(said))
                .children(filtered.then(|| {
                    btn(
                        state_entity,
                        t,
                        format!("pdm-clear-filters-{}", at.search()),
                        words::CLEAR_FILTERS.text(),
                        Some("x"),
                        Btn::Outline,
                        "pdm.ui",
                        json!({ "what": "clear_filters" }),
                    )
                })),
        );
    }
    if let Some(n) = more {
        list = list.child(
            div()
                .p(px(10.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(words::the_first_count_of_n_type(&items.len(), &n).to_string()),
        );
    }
    // the words find items in other projects: where, a click showing them
    if !elsewhere.is_empty() {
        list = list.child(
            div()
                .pt(px(10.))
                .px(px(4.))
                .pb(px(4.))
                .child(heading(t, words::IN_OTHER_PROJECTS.text())),
        );
        for &(pr, n) in elsewhere {
            let name = p.project_name(pr);
            let st2 = state_entity.clone();
            list = list.child(
                div()
                    .id(gpui::SharedString::from(format!(
                        "pdm-elsewhere-{}-{}",
                        at.search(),
                        pr.0
                    )))
                    .h(crate::kit::dense(28.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(crate::kit::radius(6.))
                    .text_size(px(12.5))
                    .text_color(c(t.ui.text))
                    .cursor_pointer()
                    .hover(|x| x.bg(c(t.ui.bg_hover)))
                    .child(ic("project", 13., t.ui.text_muted))
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_faint))
                            .child(words::n_items(&n).to_string()),
                    )
                    .on_click(move |_, _, cx| {
                        st2.update(cx, |s, cx| {
                            s.run("pdm.ui", json!({ "what": "pane_project", "project": pr.0 }));
                            cx.notify();
                        })
                    })
                    .named(move || format!("pane-elsewhere/{name}")),
            );
        }
    }
    let (pane, scroll) = crate::controls::scroll_y(match at {
        Library::Pane => "pdm-browse",
        Library::Insert => "pdm-insert",
    });
    let pane = pane.size_full().child(list);
    let project_name = project.map(|pr| p.project_name(pr)).unwrap_or_default();
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().px(px(10.)).child(input(
            state_entity,
            state,
            at.search(),
            words::SEARCH_TITLES_PART_NUMBERS_PROPERTIES.text(),
            Some("search"),
            1,
        )))
        .child(
            div()
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(dropdown(
                    state_entity,
                    t,
                    format!("pdm-project-{}", at.word()),
                    match project {
                        Some(_) => words::project_name_all_folders(&project_name).to_string(),
                        None => words::ALL_PROJECTS.text().to_owned(),
                    },
                    "pane_project",
                ))
                .child(div().flex_1())
                .child(filter_button(state_entity, state, at)),
        )
        // a flex column, so the list's frame (`with_thumb`'s flex_1) is
        // held to what is left and scrolls, the search and filters staying
        // at the top: a block let it grow to every row, out past Import
        // from the PDM's dialog
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(crate::controls::with_thumb(pane, scroll, true, t)),
        )
}

/// A library's filter button: Kind, State and Locked by, the project page's
/// filters, so one set there hides items here too; lit while any is on, its
/// tooltip naming them.
fn filter_button(state_entity: &Entity<AppState>, state: &AppState, at: Library) -> AnyElement {
    let t = &state.theme;
    let f = &state.pdm.view.filters;
    let b = dropdown(
        state_entity,
        t,
        format!("pdm-filters-{}", at.search()),
        "",
        "pane_filters",
    );
    if !f.any() {
        return b.into_any_element();
    }
    let tip = words::filters_on_said(&f.said()).to_string();
    let theme = t.clone();
    b.border_color(c(t.ui.accent))
        .bg(c(t.ui.accent_bg))
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx))
        .into_any_element()
}

/// Whether the dialog open is Import from the PDM's.
fn importing(state: &AppState) -> bool {
    matches!(
        state.pdm.view.dialog,
        Some(crate::pdm_dialogs::Dialog::Insert { import: true, .. })
    )
}

/// Insert from the PDM's dialog: the PDM's library, the
/// pane's Browse, over the window; Insert puts the one picked in, following
/// the pointer as Insert Components' list does. Only while the PDM is on and
/// the dialog is open. Import from the PDM's too:
/// parts alone, Import bringing the one picked in as an Import of its file.
pub fn insert_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let Some(crate::pdm_dialogs::Dialog::Insert { .. }) = &state.pdm.view.dialog else {
        return None;
    };
    let t = &state.theme;
    let import = importing(state);
    let (title, icon, go, note, wait) = if import {
        (
            words::IMPORT_FROM_IMBREX.text(),
            "import-bodies",
            words::IMPORT.text(),
            words::BRINGS_IN_THE_BODIES_OF_ITS.text(),
            words::PICK_A_PART_FIRST.text(),
        )
    } else {
        (
            words::INSERT_FROM_IMBREX.text(),
            "plus",
            words::INSERT.text(),
            words::A_RELEASED_PART_STAYS_ON_ITS.text(),
            words::PICK_A_PART_OR_AN_ASSEMBLY.text(),
        )
    };
    let picked = Library::Insert.selected(state).is_some();
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(18.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(note),
        )
        .child(btn(
            state_entity,
            t,
            "pdm-insert-cancel",
            cad_words::app::CANCEL.text(),
            None,
            Btn::Outline,
            "pdm.dismiss",
            json!({}),
        ))
        .child(if picked {
            btn(
                state_entity,
                t,
                "pdm-insert-go",
                go,
                Some(icon),
                Btn::Primary,
                "pdm.dialog",
                json!({ "what": "go" }),
            )
        } else {
            btn_off(
                t,
                "pdm-insert-go",
                go,
                Some(ic(icon, 12., t.ui.text_faint).into_any_element()),
                wait,
            )
        });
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
                    .h(px(600.))
                    .max_h(gpui::relative(0.85))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .py(px(18.))
                    .rounded(crate::kit::radius(12.))
                    .bg(c(t.ui.bg_surface))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(crate::kit::float_shadow(t, 12., 36.))
                    .child(
                        div()
                            .px(px(18.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(ic(icon, 15., t.ui.text_muted))
                            .child(title),
                    )
                    .child(
                        library(state_entity, state, Library::Insert)
                            .border_t_1()
                            .border_b_1()
                            .border_color(c(t.ui.border))
                            .pt(px(10.)),
                    )
                    .children(crate::pdm_doc_views::dialog_error(state))
                    .child(footer),
            )
            .into_any_element(),
    )
}

/// The item selected in Browse, at the pane's foot.
fn selected_card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    at: Library,
) -> AnyElement {
    let t = &state.theme;
    let opening = state.pdm.docs.opening.contains(&s.id);
    // open in a tab here: Opened, a click shows it
    let opened = {
        let (versions, work) = state.pdm_open_of(s.id, None);
        !versions.is_empty() || !work.is_empty()
    };
    let open_label = match (opening, opened) {
        (true, _) => words::OPENING.text(),
        (false, true) => words::OPENED.text(),
        (false, false) => words::OPEN.text(),
    };
    // a part or sub-assembly goes into the assembly open (pinned to its
    // release, or following its branch while it has none), or becomes a
    // model of the drawing showing
    let inserting = s.kind != pdm_protocol::ItemKind::Drawing
        && (state.drawing().is_some()
            || state.active().is_some_and(|d| d.state.assembly.is_some()));
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(10.))
        .border_t_1()
        .border_color(c(t.ui.border))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(crate::pdm_marks::item_thumb(state, s, 30.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(s.title.clone()),
                        )
                        .child(identity_line(state, s.id, 10.5)),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(6.))
                .children(inserting.then(|| {
                    btn(
                        state_entity,
                        t,
                        format!("pdm-{}-insert", at.word()),
                        words::INSERT.text(),
                        Some("plus"),
                        Btn::Primary,
                        "pdm.insert",
                        json!({ "item": s.id }),
                    )
                }))
                .child(btn(
                    state_entity,
                    t,
                    format!("pdm-{}-open", at.word()),
                    open_label,
                    Some("open"),
                    if inserting {
                        Btn::Outline
                    } else {
                        Btn::Primary
                    },
                    "pdm.open_version",
                    json!({ "item": s.id }),
                ))
                .child(btn(
                    state_entity,
                    t,
                    format!("pdm-{}-page", at.word()),
                    words::ITEM_PAGE.text(),
                    None,
                    Btn::Outline,
                    "pdm.open_item",
                    json!({ "item": s.id }),
                )),
        )
        .into_any_element()
}

/// Where a working copy's commit is, above its button: nothing changed,
/// the changes that would go (the first few), one under way, one done.
fn commit_status(t: &Theme, cs: &CommitState, n: u32, next: u32) -> AnyElement {
    let line = |icon: Option<AnyElement>, color, text: String| {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(11.5))
            .line_height(px(16.))
            .text_color(c(color))
            .children(icon)
            .child(text)
            .into_any_element()
    };
    match cs {
        CommitState::Nothing => line(
            None,
            t.ui.text_muted,
            words::nothing_changed_since_v_n(&n).to_string(),
        ),
        CommitState::Done(done) => line(
            Some(ic("check", 12., t.ui.success).into_any_element()),
            t.ui.text_muted,
            words::done_nothing_changed_since(done.clone()).to_string(),
        ),
        CommitState::Committing => line(
            Some(crate::kit::spinner(
                "pdm-pane-committing",
                12.,
                t.ui.text_muted,
            )),
            t.ui.text_muted,
            words::saving_and_committing_v_next(&next).to_string(),
        ),
        CommitState::Changed(changes) => div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(line(
                None,
                t.ui.text_muted,
                match changes.len() {
                    0 => words::changed_since_v_n_saved_and(&n).to_string(),
                    k => words::k_changes_since_v_n_not(&k, &n).to_string(),
                },
            ))
            .children(
                (!changes.is_empty()).then(|| crate::pdm_doc_views::change_rows(t, changes, 4)),
            )
            .into_any_element(),
    }
}
