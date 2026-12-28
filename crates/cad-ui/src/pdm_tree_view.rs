//! The Add's tree's dialog: an assembly and what it uses, a row each, its title, part number and
//! project typed or picked in the row; then each row as it goes. A Commit's: the commit's message
//! over the tree, a box on each changed row, and under it the picked item's group, what changed and
//! its note. While it goes, the rows alone, each with a tick or a spinner and what it is doing, its
//! upload's percent, and the speed and time left under the heading. Views only: the tree is
//! `pdm_tree`'s.

use crate::app_state::AppState;
use crate::import_edit::Ticks;
use crate::kit::{Tooltip, c, command, ic};
use crate::pdm_marks::{dropdown_for, input, kind_icon};
use crate::pdm_tree::{Doing, Goes, MESSAGE, State, Tree, note_key, number_key, title_key};
use cad_theme::{Rgba, Theme};
use cad_words::ui::pdm_doc_views as script_words;
use cad_words::ui::pdm_tree_view as words;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use pdm_protocol::ItemKind;
use serde_json::json;

const NUMBER_W: f32 = 160.;
const PROJECT_W: f32 = 150.;
const GOES_W: f32 = 150.;
/// A Commit's box column, and its wider Version column.
const BOX_W: f32 = 18.;
const VERSION_W: f32 = 190.;

/// What a row going says it is doing.
pub(crate) fn doing_words(d: Doing, commit: bool) -> cad_words::Text {
    match d {
        Doing::Opening => words::OPENING.into(),
        Doing::Saving => words::SAVING.into(),
        Doing::Measuring => words::MEASURING.into(),
        Doing::Uploading(p) => words::uploading_p(p),
        Doing::Adding if commit => words::COMMITTING.into(),
        Doing::Adding => words::ADDING.into(),
    }
}

/// A speed in bits a second, as a connection's is given: "48 Mbps", its
/// unit's notation the same in every language.
fn speed_words(bytes_a_second: f64) -> String {
    let bits = bytes_a_second * 8.;
    if bits >= 10e6 {
        format!("{:.0} Mbps", bits / 1e6)
    } else if bits >= 1e6 {
        cad_words::Shown::new(format!("{:.1} Mbps", bits / 1e6)).to_string()
    } else {
        format!("{:.0} kbps", (bits / 1e3).max(1.))
    }
}

/// The line under the heading while the tree goes: how fast, how long.
pub(crate) fn pace_words(rate: Option<f64>, left: Option<std::time::Duration>) -> cad_words::Text {
    let left = left.map(crate::pdm_transfers::wait_words);
    match (rate, left) {
        (Some(r), Some(l)) => words::speed_about_left_left(&l, &speed_words(r)),
        (Some(r), None) => words::speed_working_out_the_time(&speed_words(r)),
        (None, Some(l)) => words::about_left_left(&l),
        (None, None) => words::WORKING_OUT_THE_TIME_LEFT.into(),
    }
}

/// What a row's last column says, its ink and its ground.
fn goes_words(state: &AppState, t: &Theme, tree: &Tree, i: usize) -> (String, Rgba, Option<Rgba>) {
    let it = &tree.items[i];
    let going = tree.running || tree.items.iter().any(|x| x.state != State::Pending);
    match (&it.goes, &it.state) {
        (Goes::Kept(_), _) if going => ("–".into(), t.ui.text_faint, None),
        (Goes::Kept(_), _) => (
            state.pdm_tree_kept_words(i),
            t.ui.text_muted,
            Some(t.ui.bg_selected),
        ),
        (Goes::Missing, _) => (
            words::NOT_FOUND.text().into(),
            t.ui.error,
            Some(t.ui.error_bg),
        ),
        (Goes::New, State::Added) => (
            words::ADDED_AS_V1.text().into(),
            t.ui.success,
            Some(t.ui.success_bg),
        ),
        (Goes::New, State::Adding | State::Opening(_)) => {
            (words::ADDING.text().into(), t.ui.accent, None)
        }
        (Goes::New, State::Refused(_)) => (
            words::REFUSED.text().into(),
            t.ui.error,
            Some(t.ui.error_bg),
        ),
        (Goes::New, State::Waits) => (words::WAITS.text().into(), t.ui.text_faint, None),
        (Goes::New, State::Pending) if tree.running => {
            (words::PENDING.text().into(), t.ui.text_faint, None)
        }
        (Goes::New, State::Pending) => {
            (words::NEW.text().into(), t.ui.accent, Some(t.ui.accent_bg))
        }
        (Goes::Commit(_), State::Added) => match it.version {
            Some(n) => (
                words::committed_as_vn(n).to_string(),
                t.ui.success,
                Some(t.ui.success_bg),
            ),
            None => (words::NO_CHANGES.text().into(), t.ui.text_muted, None),
        },
        (Goes::Commit(_), _) if it.left && going => ("–".into(), t.ui.text_faint, None),
        (Goes::Commit(_), _) if it.left => (
            words::USES_LATEST_CHANGES_KEPT.text().into(),
            t.ui.text_muted,
            Some(t.ui.bg_selected),
        ),
        (Goes::Commit(_), State::Adding | State::Opening(_)) => {
            (words::COMMITTING.text().into(), t.ui.accent, None)
        }
        (Goes::Commit(_), State::Refused(_)) => (
            words::REFUSED.text().into(),
            t.ui.error,
            Some(t.ui.error_bg),
        ),
        (Goes::Commit(_), State::Waits) => (words::WAITS.text().into(), t.ui.text_faint, None),
        (Goes::Commit(_), State::Pending) if tree.running => {
            (words::PENDING.text().into(), t.ui.text_faint, None)
        }
        (Goes::Commit(_), State::Pending) => {
            // the info colour's tint, as the error's and success's are theirs
            let mut ground = t.ui.info;
            ground.a = 0.16;
            (
                state.pdm_tree_commit_words(i).to_string(),
                t.ui.info,
                Some(ground),
            )
        }
    }
}

/// One row: the item where it is used.
fn row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tree: &Tree,
    bad: &std::collections::BTreeSet<String>,
    r: usize,
) -> AnyElement {
    let t = &state.theme;
    let rw = &tree.rows[r];
    let i = rw.item;
    let it = &tree.items[i];
    let new = matches!(it.goes, Goes::New);
    // its fields typed in while nothing has gone
    let typed = new && !tree.running && it.state != State::Added;
    // a Commit's: a row with a new version picks, its group under the tree
    let goes = tree.goes_now(i);
    let faint = !goes;
    let ink = if faint { t.ui.text_muted } else { t.ui.text };
    // an assembly whose rows follow it: folds
    let has_rows = tree.rows.get(r + 1).is_some_and(|n| n.depth > rw.depth);
    let folded = tree.folded.contains(&i);
    let chevron = if has_rows {
        div()
            .id(gpui::SharedString::from(format!("tree-fold-{r}")))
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
            .on_click(command(
                state_entity,
                "pdm.dialog",
                json!({ "what": "fold", "item": i }),
            ))
            .into_any_element()
    } else {
        div().w(px(16.)).flex_none().into_any_element()
    };
    let name = if typed {
        div()
            .id(gpui::SharedString::from(format!("tree-title-{r}")))
            .flex_1()
            .min_w_0()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(input(
                state_entity,
                state,
                &title_key(i),
                words::TITLE.text(),
                None,
                1,
            ))
            .into_any_element()
    } else {
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_color(c(ink))
            .child(state.pdm.view.text(&title_key(i)).to_owned())
            .into_any_element()
    };
    let count = match rw.count {
        0 | 1 => String::new(),
        n => format!("×{n}"),
    };
    let item_cell = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6.))
        .pl(px(rw.depth as f32 * 22.))
        .child(chevron)
        .child(ic(
            kind_icon(it.kind),
            13.,
            if faint {
                t.ui.text_faint
            } else {
                t.ui.text_muted
            },
        ))
        .child(name)
        .child(
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(count),
        )
        .children(follows_mark(state, tree, i, r))
        .children(note_mark(state, i, r));
    let number = state.pdm.view.text(&number_key(i)).to_owned();
    let by_configuration = (it.goes.item())
        .and_then(|item| state.pdm.summary(item))
        .filter(|s| s.part_number.as_deref().is_none_or(|n| n.trim().is_empty()))
        .and_then(|s| s.number_shown());
    // a changed item's number too, to change for its version: a drawing has nowhere else to change it
    let number_typed =
        !it.scripted && (typed || (goes && !new && !tree.running && it.state != State::Added));
    let number_cell = if number_typed {
        // none given, or one another has: its
        // own, or one of its configurations' or bodies'
        let bad = state.pdm_tree_row_bad(i, bad);
        let mut field = input(
            state_entity,
            state,
            &number_key(i),
            // none of its own, its configurations having theirs
            by_configuration.unwrap_or(words::PART_NUMBER.text()),
            None,
            1,
        );
        if bad {
            field = field.border_color(c(t.ui.error));
        }
        div()
            .id(gpui::SharedString::from(format!("tree-number-{r}")))
            .w(px(NUMBER_W))
            .flex_none()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(field)
            .into_any_element()
    } else {
        // an algorithmic part's is its script's base number, which says so
        // as it is pointed at, and where it has none
        let number = match by_configuration {
            Some(n) if number.is_empty() => n.to_owned(),
            _ => number,
        };
        let none = number.is_empty();
        let theme = t.clone();
        div()
            .id(gpui::SharedString::from(format!("tree-number-{r}")))
            .w(px(NUMBER_W))
            .flex_none()
            .pl(px(9.))
            .truncate()
            .text_color(c(if none && goes && it.scripted {
                t.ui.error
            } else {
                ink
            }))
            .child(match none {
                true if goes && it.scripted => script_words::NOT_GIVEN.text().to_owned(),
                true => "—".to_owned(),
                false => number,
            })
            .when(it.scripted && goes, |d| {
                d.tooltip(move |_, cx| {
                    Tooltip::view(
                        script_words::THE_SCRIPTS_BASE_NUMBER.text().to_owned(),
                        None,
                        &theme,
                        cx,
                    )
                })
            })
            .into_any_element()
    };
    let project_cell = match &it.goes {
        Goes::New if typed => {
            let p = tree.project_of(i);
            let name = state.pdm.project_name(p);
            let follows = i != 0 && it.project.is_none();
            let tip: String = match it.parent {
                None => words::EVERYTHING_UNDER_IT_GOES_HERE.text().into(),
                Some(u) if follows => {
                    words::as_user(state.pdm.view.text(&title_key(u)).trim()).to_string()
                }
                Some(u) => words::chosen_for_it_select_project(
                    &state.pdm.project_name(tree.project_of(u)),
                    state.pdm.view.text(&title_key(u)).trim(),
                )
                .to_string(),
            };
            let theme = t.clone();
            let mut d = dropdown_for(
                state_entity,
                t,
                format!("tree-project-{r}"),
                name,
                "tree_project",
                json!({ "item": i }),
            )
            .w(px(PROJECT_W))
            .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
            if follows {
                d = d.text_color(c(t.ui.text_muted));
            }
            d.into_any_element()
        }
        Goes::New => div()
            .w(px(PROJECT_W))
            .flex_none()
            .pl(px(9.))
            .truncate()
            .text_color(c(ink))
            .child(state.pdm.project_name(tree.project_of(i)))
            .into_any_element(),
        Goes::Kept(item) | Goes::Commit(item) => div()
            .w(px(PROJECT_W))
            .flex_none()
            .pl(px(9.))
            .truncate()
            .text_color(c(t.ui.text_muted))
            .child(
                state
                    .pdm
                    .summary(*item)
                    .map(|s| state.pdm.project_name(s.project))
                    .unwrap_or_default(),
            )
            .into_any_element(),
        Goes::Missing => div()
            .w(px(PROJECT_W))
            .flex_none()
            .pl(px(9.))
            .text_color(c(t.ui.text_faint))
            .child("—")
            .into_any_element(),
    };
    let (mut said, mut words_ink, mut ground) = goes_words(state, t, tree, i);
    let why = match &it.state {
        State::Refused(why) => Some(why.to_string()),
        State::Waits => Some(words::IT_WAITS_FOR_WHAT_IT_USES.text().to_owned()),
        _ => None,
    };
    // while it goes: a spinner beside what it is doing, a tick beside
    // what went, no ground
    let mut mark = None;
    if tree.running {
        match (state.pdm_tree_doing(i), &it.state) {
            (Some(d), _) => {
                said = doing_words(d, tree.commit).to_string();
                words_ink = t.ui.accent;
                ground = None;
                mark = Some(crate::kit::spinner_or_still(
                    gpui::SharedString::from(format!("tree-spin-{r}")),
                    13.,
                    t.ui.accent,
                    state.hold_still(),
                ));
            }
            (None, State::Added) => {
                ground = None;
                mark = Some(ic("check", 13., t.ui.success).into_any_element());
            }
            _ => {}
        }
    }
    let mut pill = div()
        .id(gpui::SharedString::from(format!("tree-goes-{r}")))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .py(px(2.))
        .text_size(px(12.))
        .text_color(c(words_ink))
        .children(mark)
        .child(said);
    // inset as a pill, but where a going row's words line up under the tick
    if ground.is_some() || !tree.running {
        pill = pill.px(px(8.)).rounded(px(10.));
    }
    if let Some(g) = ground {
        pill = pill.bg(c(g));
    }
    if let Some(why) = why {
        let theme = t.clone();
        pill = pill.tooltip(move |_, cx| Tooltip::view(why.clone(), None, &theme, cx));
    }
    // a sketch or a tool open in it, accepted as its turn comes: said
    // under its pill, which the column holds alone
    let accepted = (!tree.running && it.state == State::Pending)
        .then(|| state.pdm_tree_open_work(i))
        .flatten()
        .map(|what| {
            let said = words::what_will_be_accepted(what).to_string();
            let theme = t.clone();
            let tip = said.clone();
            div()
                .id(gpui::SharedString::from(format!("tree-accepted-{r}")))
                .min_w_0()
                .truncate()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(said)
                .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        });
    let mut goes_cell = div()
        .w(px(if tree.commit || tree.running {
            VERSION_W
        } else {
            GOES_W
        }))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(match accepted {
            Some(a) => div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(2.))
                .child(pill)
                .child(a)
                .into_any_element(),
            None => pill.into_any_element(),
        });
    if it.goes == Goes::Missing && rw.depth == 1 && !tree.running {
        goes_cell = goes_cell.child(crate::file_views::button(
            state_entity,
            t,
            format!("tree-locate-{r}"),
            words::LOCATE.text(),
            None,
            false,
            ("pdm.dialog", json!({ "what": "locate", "item": i })),
        ));
    }
    let lit = matches!(it.state, State::Refused(_)) || it.goes == Goes::Missing;
    let picked = tree.picked == Some(i);
    let mut line = div()
        .id(gpui::SharedString::from(format!("tree-row-{r}")))
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(12.))
        .py(px(4.))
        .min_h(px(34.))
        .text_size(px(13.))
        .children(
            tree.commit
                .then(|| tick_cell(state_entity, state, tree, i, r)),
        )
        .child(item_cell)
        .child(number_cell)
        // while it goes there is no project column
        .children((!tree.commit && !tree.running).then_some(project_cell))
        .child(goes_cell);
    if lit {
        line = line.bg(c(t.ui.error_bg));
    } else if picked {
        line = line
            .bg(c(t.ui.bg_selected))
            .border_l_2()
            .border_color(c(t.ui.accent));
    }
    // a Commit's row with a new version: a click picks it (again: none)
    if tree.commit && matches!(it.goes, Goes::New | Goes::Commit(_)) {
        line = line.cursor_pointer().on_click(command(
            state_entity,
            "pdm.dialog",
            json!({ "what": "pick", "item": i }),
        ));
    }
    line.into_any_element()
}

/// A Commit's box: ticked where the item goes, greyed where it must (with
/// why), none where it has nothing to go.
fn tick_cell(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tree: &Tree,
    i: usize,
    r: usize,
) -> AnyElement {
    let t = &state.theme;
    let it = &tree.items[i];
    let cell = div().w(px(BOX_W)).flex_none().flex().items_center();
    if !matches!(it.goes, Goes::New | Goes::Commit(_)) {
        return cell.into_any_element();
    }
    let fixed = tree
        .fixed(i)
        .or_else(|| (it.goes == Goes::New).then(|| words::label_is_not_in_imbrex_yet(&it.label)))
        .map(|why| why.to_string());
    let on = !it.left;
    let mut tick = crate::import_panel::checkbox(t, if on { Ticks::All } else { Ticks::None });
    if fixed.is_some() || tree.running {
        tick = tick.opacity(0.45);
    }
    let mut b = div()
        .id(gpui::SharedString::from(format!("tree-tick-{r}")))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(tick);
    match fixed {
        Some(why) => {
            let theme = t.clone();
            b = b.tooltip(move |_, cx| Tooltip::view(why.clone(), None, &theme, cx));
        }
        None if !tree.running => {
            b = b.cursor_pointer().on_click(command(
                state_entity,
                "pdm.dialog",
                json!({ "what": "tick", "item": i, "value": !on }),
            ));
        }
        None => {}
    }
    cell.child(b).into_any_element()
}

/// The mark of a changed item that follows its branch: what uses it takes
/// its latest version, so it can be left out.
fn follows_mark(state: &AppState, tree: &Tree, i: usize, r: usize) -> Option<AnyElement> {
    let it = &tree.items[i];
    if !tree.commit || !matches!(it.goes, Goes::Commit(_)) || tree.fixed(i).is_some() {
        return None;
    }
    let t = &state.theme;
    let user = it
        .parent
        .map(|p| state.pdm.view.text(&title_key(p)).trim().to_owned())
        .unwrap_or_default();
    let tip = words::user_uses_the_latest_version_of(&it.label, &user).to_string();
    let theme = t.clone();
    Some(
        div()
            .id(gpui::SharedString::from(format!("tree-follows-{r}")))
            .flex_none()
            .child(ic("follow", 12., t.ui.text_muted))
            .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
            .into_any_element(),
    )
}

/// The mark of an item with a note of its own, at the row's end.
fn note_mark(state: &AppState, i: usize, r: usize) -> Option<AnyElement> {
    if state.pdm.view.text(&note_key(i)).trim().is_empty() {
        return None;
    }
    let t = &state.theme;
    let theme = t.clone();
    Some(
        div()
            .id(gpui::SharedString::from(format!("tree-note-{r}")))
            .ml_auto()
            .flex_none()
            .child(ic("sticky-note", 14., t.ui.warning))
            .tooltip(move |_, cx| {
                Tooltip::view(words::HAS_A_NOTE_OF_ITS_OWN.text(), None, &theme, cx)
            })
            .into_any_element(),
    )
}

/// The dialog, while `Dialog::Tree` is open.
pub fn tree_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    if !matches!(
        state.pdm.view.dialog,
        Some(crate::pdm_dialogs::Dialog::Tree)
    ) {
        return None;
    }
    let tree = state.pdm.tree.as_ref()?;
    let t = &state.theme;
    let top = state.pdm.view.text(&title_key(0)).trim().to_owned();
    let commit = tree.commit;
    // what goes: the new items, and in a Commit the changed ones ticked
    let new = tree.new_count() + tree.commit_count();
    let added = (0..tree.items.len())
        .filter(|&i| tree.goes_now(i) && tree.items[i].state == State::Added)
        .count();
    let refused = tree
        .items
        .iter()
        .find(|i| matches!(i.state, State::Refused(_)));
    // the top counted among them where it is an assembly; a drawing is not
    let assemblies = tree
        .items
        .iter()
        .filter(|i| i.kind == ItemKind::Assembly)
        .count();
    let parts = tree
        .items
        .iter()
        .filter(|i| i.kind == ItemKind::Part)
        .count();
    let top_kind = tree.items[0].kind;
    let (heading, sub) = if tree.running {
        let (rate, left) = state.pdm_tree_pace();
        (
            words::syncing_to_imbrex_added_of(added, new).to_string(),
            pace_words(rate, left).to_string(),
        )
    } else if added > 0 {
        (
            words::syncing_to_imbrex_added_of(added, new).to_string(),
            String::new(),
        )
    } else if commit {
        let kind = match top_kind {
            ItemKind::Drawing => "drawing",
            _ => "assembly",
        };
        (
            words::top_and_what_changed_in_it(&top).to_string(),
            words::all_modified_parts_utilised_by(kind).to_string(),
        )
    } else {
        (
            match top_kind {
                ItemKind::Drawing => words::top_and_its_models(&top),
                _ => words::top_and_its_components(&top),
            }
            .to_string(),
            // a drawing of parts alone: no assemblies to count
            match assemblies {
                0 => words::count_parts(parts),
                _ => words::assemblies_totalling_parts(assemblies, parts),
            }
            .to_string(),
        )
    };
    let head = div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(16.))
        .py(px(12.))
        .border_b_1()
        .border_color(c(t.ui.border))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(c(t.ui.accent))
                .child(
                    if commit {
                        words::COMMIT
                    } else {
                        words::ADD_TO_IMBREX
                    }
                    .text()
                    .to_uppercase(),
                ),
        )
        .child(
            div()
                .id("pdm-tree-close")
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(4.))
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic("x", 12., t.ui.text_faint))
                .on_click(command(state_entity, "pdm.dismiss", json!({}))),
        );
    let title = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(16.))
        .pt(px(16.))
        .pb(px(8.))
        // while it goes: the heading alone
        .children((!tree.running).then(|| crate::pdm_marks::thumb(t, top_kind, 44.)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w_0()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text))
                        .child(heading),
                )
                .children((!sub.is_empty()).then(|| {
                    div()
                        .text_size(px(12.5))
                        .text_color(c(t.ui.text_muted))
                        .child(sub)
                })),
        );
    let hide = tree.hide_unchanged;
    let st = state_entity.clone();
    let hint = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .pl(px(72.))
        .pr(px(16.))
        .pb(px(12.))
        .text_size(px(12.5))
        .text_color(c(t.ui.text_muted))
        .child(div().flex_1().min_w_0().child(match top_kind {
            // a Commit's new item's project is in its group
            _ if commit => "",
            ItemKind::Drawing => words::A_NEW_ITEM_GOES_INTO_THE_DRAWING.text(),
            _ => words::A_NEW_ITEM_GOES_INTO_THE_ASSEMBLY.text(),
        }))
        .child(
            div()
                .id("tree-hide-unchanged")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .cursor_pointer()
                .child(crate::controls::switch("tree-hide-switch", t, hide, {
                    let st = st.clone();
                    move |v, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run(
                                "pdm.dialog",
                                json!({ "what": "hide_unchanged", "value": v }),
                            );
                            cx.notify();
                        })
                    }
                }))
                .child(words::HIDE_UNCHANGED.text())
                .on_click(command(
                    state_entity,
                    "pdm.dialog",
                    json!({ "what": "hide_unchanged", "value": !hide }),
                )),
        );
    let heads = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(12.))
        .py(px(8.))
        .border_b_1()
        .border_color(c(t.ui.border))
        .text_size(px(12.))
        .text_color(c(t.ui.text_muted))
        .children(commit.then(|| div().w(px(BOX_W)).flex_none()))
        .child(div().flex_1().min_w_0().child(words::ITEM.text()))
        .child(
            div()
                .w(px(NUMBER_W))
                .flex_none()
                .child(words::PART_NUMBER.text()),
        )
        .children((!commit).then(|| {
            div()
                .w(px(PROJECT_W))
                .flex_none()
                .child(words::PROJECT.text())
        }))
        .child(if commit {
            div()
                .w(px(VERSION_W))
                .flex_none()
                .child(words::VERSION.text())
        } else {
            div().w(px(GOES_W)).flex_none().child(words::GOES_AS.text())
        });
    let bad = state.pdm_tree_bad_numbers();
    let rows: Vec<AnyElement> = tree
        .shown_rows()
        .into_iter()
        .map(|r| row(state_entity, state, tree, &bad, r))
        .collect();
    let table = div()
        .mx(px(16.))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(t.ui.border))
        .bg(c(t.ui.bg_base))
        .overflow_hidden()
        // while it goes: rows alone, no headings
        .children((!tree.running).then_some(heads))
        .child(
            div()
                .id("tree-rows")
                .flex()
                .flex_col()
                .max_h(px(440.))
                .overflow_y_scroll()
                .children(rows),
        );
    // what keeps it from going, or what was refused; parts still being
    // checked are a count with a bar, not an error
    let blocked = state.pdm_tree_blocker();
    let checking = state.pdm_tree_checking();
    let configurations = state.pdm_tree_configurations_offer();
    let error = blocked
        .clone()
        .filter(|_| checking.is_none())
        .filter(|b| !b.is(crate::pdm_tree::ASKING_NUMBERS))
        .or_else(|| {
            refused.map(|it| {
                let why = match &it.state {
                    State::Refused(w) => w.clone(),
                    _ => cad_words::Text::default(),
                };
                let name = tree
                    .items
                    .iter()
                    .position(|x| std::ptr::eq(x, it))
                    .map(|i| state.pdm.view.text(&title_key(i)).trim().to_owned())
                    .unwrap_or_default();
                let went = match it.goes {
                    Goes::Commit(_) => "committed",
                    _ => "added",
                };
                words::name_was_not_went_why(&name, went, why)
            })
        })
        .or_else(|| state.pdm.view.dialog_error.clone());
    // Go to Configurations only beside what its numbers keep from going
    let configurations = configurations.filter(|_| blocked.is_some() && error == blocked);
    // the button also waits for a Commit's message, said in its tooltip
    let blocked = blocked
        .or_else(|| state.pdm_tree_unsaid())
        .map(|b| b.to_string());
    let missing = tree.items.iter().any(|i| i.goes == Goes::Missing);
    // a Commit's message is several lines: Enter is a new one
    let go_key = if commit { "⌘↵" } else { "↵" };
    let left = new - added;
    let (foot_hint, close_label, go): (String, &str, AnyElement) = if tree.running {
        // the heading's count: with several going at once, "the next
        // one" is no one item
        let at = added;
        let doing = if commit {
            words::committing_at_of_new(at, new)
        } else {
            words::adding_at_of_new(at, new)
        };
        (
            words::YOUR_WORK_IS_SAVED_CLOSING_THIS.text().into(),
            words::CLOSE.text(),
            crate::file_views::button_waiting(
                state_entity,
                t,
                "pdm-tree-go".into(),
                &doing.to_string(),
                None,
                true,
                ("pdm.dialog", json!({ "what": "go" })),
                Some(words::ADDING_WAIT_FOR_IT.text().into()),
            )
            .into_any_element(),
        )
    } else if added > 0 {
        // shown again after it was closed, nothing is refused any more
        let refused = tree
            .items
            .iter()
            .any(|i| matches!(i.state, State::Refused(_)));
        let stays = match (commit, refused) {
            (true, false) => words::WHAT_WENT_STAYS,
            (false, false) => words::WHAT_WAS_ADDED_STAYS,
            (true, true) => words::WHAT_WENT_STAYS_WHAT_USES,
            (false, true) => words::WHAT_WAS_ADDED_STAYS_WHAT,
        };
        (
            stays.text().into(),
            words::CLOSE.text(),
            crate::file_views::button_waiting(
                state_entity,
                t,
                "pdm-tree-go".into(),
                words::TRY_AGAIN.text(),
                Some(go_key),
                true,
                ("pdm.dialog", json!({ "what": "retry" })),
                blocked,
            )
            .into_any_element(),
        )
    } else {
        let label = if commit {
            match (tree.commit_count(), tree.new_count()) {
                (c, 0) => words::commit_c(c),
                (0, a) => words::add_a(a),
                (c, a) => words::commit_c_add_a(a, c),
            }
        } else {
            words::add_count_items(left)
        }
        .to_string();
        (
            if missing {
                words::NOTHING_GOES_UNTIL_ALL_OF_IT.text().into()
            } else {
                String::new()
            },
            cad_words::app::CANCEL.text(),
            crate::file_views::button_waiting(
                state_entity,
                t,
                "pdm-tree-go".into(),
                &label,
                Some(go_key),
                true,
                ("pdm.dialog", json!({ "what": "go" })),
                blocked,
            )
            .into_any_element(),
        )
    };
    let keep = commit && !tree.running && added == 0;
    let foot = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .mt(px(16.))
        .px(px(16.))
        .py(px(12.))
        .border_t_1()
        .border_color(c(t.ui.border))
        .child(if keep {
            keep_locks(state_entity, state, tree.keep_locks)
        } else {
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(c(t.ui.text_faint))
                .child(foot_hint)
                .into_any_element()
        })
        .child(crate::file_views::button(
            state_entity,
            t,
            "pdm-tree-cancel".into(),
            close_label,
            // the key's name on its cap
            Some("Esc"),
            false,
            ("pdm.dismiss", json!({})),
        ))
        .child(go);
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
                    .w(px(900.))
                    .flex()
                    .flex_col()
                    .rounded(crate::kit::radius(12.))
                    .bg(c(t.ui.bg_surface))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(crate::kit::float_shadow(t, 12., 36.))
                    .child(head)
                    .child(title)
                    .children(commit.then(|| message(state_entity, state)))
                    // while it goes: no hint, no Hide unchanged
                    .children((!tree.running).then_some(hint))
                    .children(tree.running.then(|| div().h(px(4.))))
                    .child(table)
                    .children(commit.then(|| group(state_entity, state, tree)))
                    // the files it will move out of their folders, while
                    // nothing went yet
                    .children(
                        (!tree.running)
                            .then(|| {
                                crate::pdm_doc_views::moving_note(state, &state.pdm_tree_moving())
                            })
                            .flatten()
                            .map(|n| div().px(px(16.)).pt(px(12.)).child(n)),
                    )
                    // what keeps it from going, in a space kept for it
                    // while nothing went: it came and went as part numbers
                    // were typed, the dialog jumping at every key
                    .child(
                        div()
                            .min_h(px(if tree.running { 0. } else { MESSAGE_H }))
                            .children(
                                checking
                                    .zip(state.pdm_tree_checking_words())
                                    .map(|((done, all), said)| checking_bar(t, done, all, said)),
                            )
                            .children(error.map(|e| {
                                // its configurations' numbers: where they are given,
                                // a click away
                                let go = configurations.map(|i| {
                                    crate::file_views::button(
                                        state_entity,
                                        t,
                                        "tree-go-configurations".into(),
                                        words::GO_TO_CONFIGURATIONS.text(),
                                        None,
                                        false,
                                        (
                                            "pdm.dialog",
                                            json!({ "what": "configurations", "item": i }),
                                        ),
                                    )
                                    .into_any_element()
                                });
                                div().px(px(16.)).pt(px(12.)).child(
                                    crate::pdm_doc_views::dialog_error_box_with(
                                        t,
                                        e.to_string(),
                                        go,
                                    ),
                                )
                            })),
                    )
                    .child(foot),
            )
            .into_any_element(),
    )
}

/// The height kept under the tree for what keeps it from going: one line
/// of the message box and the gap over it.
const MESSAGE_H: f32 = 12. + 38.;

/// Parts being read to check their numbers before anything goes: how many
/// of them, and a bar.
fn checking_bar(t: &Theme, done: usize, all: usize, said: cad_words::Text) -> AnyElement {
    let share = done as f32 / all.max(1) as f32;
    div()
        .px(px(16.))
        .pt(px(12.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(said.to_string()),
        )
        .child(
            div()
                .w_full()
                .h(px(4.))
                .rounded(px(2.))
                .overflow_hidden()
                .bg(c(t.ui.bg_selected))
                .child(div().h_full().w(gpui::relative(share)).bg(c(t.ui.info))),
        )
        .into_any_element()
}

/// A Commit's message, the one every version goes with but for a note.
fn message(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(16.))
        .pb(px(10.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(words::COMMIT_MESSAGE.text()),
        )
        .child(input(
            state_entity,
            state,
            MESSAGE,
            words::WHAT_CHANGED.text(),
            None,
            2,
        ))
        .into_any_element()
}

/// The picked item's group under a Commit's tree: what changed, a new
/// item's project, and its note; none picked, what a click does.
fn group(state_entity: &Entity<AppState>, state: &AppState, tree: &Tree) -> AnyElement {
    let t = &state.theme;
    let frame = div()
        .mx(px(16.))
        .mt(px(12.))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(t.ui.border))
        .bg(c(t.ui.bg_base));
    let Some(i) = tree.picked.filter(|&i| i < tree.items.len()) else {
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
    let it = &tree.items[i];
    let name = state.pdm.view.text(&title_key(i)).trim().to_owned();
    let new = it.goes == Goes::New;
    // what changed: since its version, as its history or the comparison
    // says; a new item is new
    let since = if new {
        words::NEW_TO_IMBREX.text().to_owned()
    } else {
        let v = it.link.as_ref().and_then(|l| {
            state
                .pdm
                .details
                .get(&l.item)
                .and_then(|d| d.version(l.version))
                .map(|v| v.number)
        });
        match v {
            Some(n) => words::what_changed_since_vn(n).to_string(),
            None => words::WHAT_CHANGED.text().to_owned(),
        }
    };
    let doc = it
        .doc
        .or_else(|| it.file.as_deref().and_then(|f| state.pdm_tree_doc_of(f)));
    let changes = match (new, doc) {
        (true, _) => {
            crate::pdm_doc_views::change_rows(t, &[words::ADDED_FROM_ITS_FILE.text().into()], 1)
        }
        (false, Some(d)) => crate::pdm_doc_views::commit_changes(state, d),
        (false, None) => crate::pdm_doc_views::change_rows(t, &[], 0),
    };
    let project = new.then(|| {
        let p = tree.project_of(i);
        let follows = it.project.is_none();
        let said = match it.parent {
            Some(u) if follows => {
                words::as_user(state.pdm.view.text(&title_key(u)).trim()).to_string()
            }
            _ => String::new(),
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .mt(px(6.))
            .text_size(px(12.5))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(words::PROJECT.text()),
            )
            .child(
                dropdown_for(
                    state_entity,
                    t,
                    format!("tree-group-project-{i}"),
                    state.pdm.project_name(p),
                    "tree_project",
                    json!({ "item": i }),
                )
                .w(px(PROJECT_W)),
            )
            .child(div().text_color(c(t.ui.text_faint)).child(said))
    });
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
                .child(name.clone()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .px(px(12.))
                .pt(px(10.))
                .pb(px(12.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(since),
                )
                .child(div().max_h(px(160.)).child(changes))
                .children(project)
                .child(
                    div()
                        .mt(px(6.))
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(words::COMMIT_MESSAGE_OPTIONAL.text()),
                )
                .child(input(
                    state_entity,
                    state,
                    &note_key(i),
                    &words::anything_that_applies_to_name(&name).to_string(),
                    None,
                    2,
                )),
        )
        .into_any_element()
}

/// Keep the locks, in a Commit's footer.
fn keep_locks(state_entity: &Entity<AppState>, state: &AppState, on: bool) -> AnyElement {
    let t = &state.theme;
    let st = state_entity.clone();
    div()
        .id("tree-keep-locks")
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.5))
        .text_color(c(t.ui.text))
        .cursor_pointer()
        .child(crate::controls::switch(
            "tree-keep-switch",
            t,
            on,
            move |v, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("pdm.dialog", json!({ "what": "keep_locks", "value": v }));
                    cx.notify();
                })
            },
        ))
        .child(words::KEEP_THE_LOCKS.text())
        .on_click(command(
            state_entity,
            "pdm.dialog",
            json!({ "what": "keep_locks", "value": !on }),
        ))
        .into_any_element()
}
