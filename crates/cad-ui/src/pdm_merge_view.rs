//! The merge view: in place of the docks three columns, the branch merged
//! into, the merge and the other branch, a model over each and their
//! features line by line beside each other. Only a conflict asks for
//! anything: a tick on the side to keep. A bar over them, no command bar.
//! Views only: `pdm_merge` decides, `pdm_merge_rows` words the lines.

use crate::app_state::AppState;
use crate::kit::{Tooltip, c, command, ic};
use crate::pdm_marks::{Btn, btn, btn_off, mono};
use crate::pdm_merge::{Head, Merging, Which, taken};
use crate::pdm_merge_models::{Standing, ground};
use crate::pdm_merge_rows::{Listed, Setting, both_added, change_of, did, is_added, listed};
use cad_protocol::merge::{Answer, Change, Conflict, DrawnView, Row, Side, What};
use cad_theme::{Rgba, Theme};
use cad_words::ui::pdm_merge as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, div, px,
};
use pdm_protocol::{BranchId, ItemId};
use serde_json::{Value, json};

/// A feature's line; a conflict's of one setting; the head of one with
/// several, and each of those.
const LINE: f32 = 32.;
const ONE: f32 = 40.;
const HEAD: f32 = 36.;
const SETTING: f32 = 26.;
/// Under a conflict's settings, and between it and its neighbours.
const FOOT: f32 = 6.;
const ROUND: f32 = 3.;
/// The configurations' tabs, with the room under them.
const TABS: f32 = 40.;
/// The line over the list.
const OVER: f32 = 40.;
/// The room a tick takes beside the merged column.
const TICK: f32 = 17.;

/// One of the three columns.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Col {
    Side(Side),
    Merged,
}

pub(crate) const COLS: [Col; 3] = [Col::Side(Side::Ours), Col::Merged, Col::Side(Side::Theirs)];

fn lane(t: &Theme, h: &Head) -> Rgba {
    t.pdm.branches[h.lane % t.pdm.branches.len()]
}

/// The two branches' colours: their lanes', a second one where both share a
/// lane.
fn colours(t: &Theme, m: &Merging) -> [Rgba; 2] {
    let ours = lane(t, &m.ours);
    let theirs = if m.ours.lane % t.pdm.branches.len() == m.theirs.lane % t.pdm.branches.len() {
        t.pdm.branches[(m.theirs.lane + 1) % t.pdm.branches.len()]
    } else {
        lane(t, &m.theirs)
    };
    [ours, theirs]
}

pub(crate) fn at(side: Side) -> usize {
    match side {
        Side::Ours => 0,
        Side::Theirs => 1,
    }
}

pub(crate) fn word(side: Side) -> &'static str {
    match side {
        Side::Ours => "ours",
        Side::Theirs => "theirs",
    }
}

fn dot(col: Rgba, size: f32) -> Div {
    div().size(px(size)).flex_none().rounded_full().bg(c(col))
}

/// Three cells in a row, as wide as the columns they are in.
pub(crate) fn across(cells: [AnyElement; 3]) -> Div {
    let [a, b, d] = cells;
    let cell = |el: AnyElement, wide: f32| {
        div()
            .h_full()
            .min_w_0()
            .flex_basis(px(0.))
            .flex_grow(wide)
            .child(el)
    };
    div()
        .w_full()
        .flex()
        .gap(px(10.))
        .px(px(10.))
        .child(cell(a, 1.))
        .child(cell(b, 1.06))
        .child(cell(d, 1.))
}

/// The body of the window while a merge runs: the bar over the three columns,
/// `models` the branches' views and the merge's between them.
pub fn view(
    st: &Entity<AppState>,
    state: &AppState,
    models: [AnyElement; 3],
    tall: f32,
) -> Option<AnyElement> {
    let m = state.merging()?;
    let t = &state.theme;
    let cols = colours(t, m);
    // never so tall that no list is left under them
    let models_h = state.settings.merge_models.min((tall - 340.).max(120.));
    let heads = across(COLS.map(|c| head(st, state, m, c, cols)))
        .flex_none()
        .h(px(44.));
    let mut at = COLS.iter();
    let models = models.map(|model| {
        let which = match at.next() {
            Some(Col::Side(side)) => Which::Side(*side),
            _ if m.before => Which::Base,
            // the branch merged into until the two are compared
            _ if m.drawing.is_none() && !m.read() => return covered(t, model),
            _ => return model,
        };
        if let Some(said) = lacking(t, m, which) {
            return said;
        }
        match m.standing_of(which) {
            _ if m.drawing.is_some() => model,
            Standing::Here => model,
            Standing::Coming => coming(t, which),
            Standing::Failed => {
                said_in_place(t, words::THIS_MODEL_COULD_NOT_BE_SHOWN.text().to_owned())
            }
        }
    });
    let island = div()
        .relative()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_surface))
        // the merged column stands a little proud of the two beside it
        .child(
            across([
                div().into_any_element(),
                div()
                    .size_full()
                    .rounded(crate::kit::radius(12.))
                    .bg(c(ground(t, true)))
                    .into_any_element(),
                div().into_any_element(),
            ])
            .absolute()
            .top(px(8.
                + if m.configurations.is_empty() {
                    0.
                } else {
                    TABS
                }))
            .bottom(px(8.))
            .left_0(),
        )
        .child(div().h(px(8.)).flex_none())
        .children(tabs(st, t, m, cols))
        .child(heads)
        .child(across(models).flex_none().h(px(models_h)))
        .child(models_edge(st, state))
        .children(over_list(st, t, m))
        .child(list(st, state, m, cols))
        .child(div().h(px(16.)).flex_none());
    Some(
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(crate::kit::gap(6.))
            .child(bar(st, state, m))
            .child(island)
            .into_any_element(),
    )
}

/// The part's configurations, the one the columns show lit: how many conflicts
/// wait in each, a check once they are resolved, what does not build.
fn tabs(st: &Entity<AppState>, t: &Theme, m: &Merging, cols: [Rgba; 2]) -> Option<AnyElement> {
    /// Past the first tab and the last.
    const MARGIN: f32 = 14.;
    if m.configurations.is_empty() {
        return None;
    }
    let row = m.configurations.iter().map(|x| {
        let now = m.configuration().is_some_and(|c| c.id == x.id);
        let is = m.standing(x.id);
        // one a branch added is marked with it, as its features are
        let new = match (x.base, x.ours, x.theirs) {
            (None, true, None) => Some(Side::Ours),
            (None, false, Some(_)) => Some(Side::Theirs),
            _ => None,
        };
        let tip = if is.left > 0 {
            words::count_conflicts_left(&is.left).to_string()
        } else if is.fails {
            if m.assembly {
                words::A_MATE_CANNOT_BE_MET
            } else {
                words::SOMETHING_DOES_NOT_BUILD
            }
            .text()
            .to_owned()
        } else if let Some(side) = new {
            words::added_in_branch(&m.head(side).branch).to_string()
        } else if is.asked {
            words::EVERY_CONFLICT_IS_RESOLVED.text().to_owned()
        } else {
            words::THERE_ARE_NO_CONFLICTS.text().to_owned()
        };
        // what is still to answer first: an answer may mend what fails
        let mark = if is.left > 0 {
            Some(
                div()
                    .text_size(px(12.))
                    .text_color(c(t.ui.warning))
                    .child(is.left.to_string())
                    .into_any_element(),
            )
        } else if is.fails {
            Some(ic("alert", 13., t.ui.error).into_any_element())
        } else if is.asked {
            Some(ic("check", 13., t.ui.success).into_any_element())
        } else {
            None
        };
        let theme = t.clone();
        let hover = t.ui.text_strong;
        div()
            .id(gpui::SharedString::from(format!("merge-tab-{}", x.id.0)))
            .flex_none()
            .max_w(px(240.))
            .h(px(28.))
            .px(px(11.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(crate::kit::radius(8.))
            .text_size(px(13.))
            .text_color(c(if now {
                t.ui.text_strong
            } else {
                t.ui.text_muted
            }))
            .when(now, |d| {
                d.bg(c(t.ui.bg_surface.mix(t.ui.text, 0.1)))
                    .font_weight(FontWeight::MEDIUM)
            })
            .when(!now, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.text_color(c(hover)))
                    .on_click(command(
                        st,
                        "pdm.merge_configuration",
                        json!({ "id": x.id.0 }),
                    ))
            })
            .children(new.map(|side| dot(cols[at(side)], 6.)))
            .child(div().min_w_0().truncate().child(x.name.clone()))
            .children(mark)
            .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
    });
    let (pane, handle) = crate::controls::scroll_x("merge-tabs");
    // the one showing comes into view as it changes; else the row stays where
    // it was scrolled to
    let showing = m.configuration().map(|c| c.id);
    if m.tab_seen.replace(showing) != showing
        && let Some(i) = m.configurations.iter().position(|c| Some(c.id) == showing)
    {
        handle.scroll_to_item(i);
    }
    // the row fades out at an end that has more past it than its margin
    let (at_x, most) = (-f32::from(handle.offset().x), handle.max_offset());
    let past = MARGIN + 1.;
    let more = [at_x > past, at_x < f32::from(most.x) - past];
    let ground = ground(t, false);
    let fades = [Side::Ours, Side::Theirs]
        .into_iter()
        .zip(more)
        .filter(|(_, more)| *more)
        .map(move |(end, _)| {
            let left = end == Side::Ours;
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(56.))
                .map(|d| if left { d.left_0() } else { d.right_0() })
                .bg(gpui::linear_gradient(
                    if left { 90. } else { 270. },
                    gpui::linear_color_stop(c(ground), 0.),
                    gpui::linear_color_stop(c(ground.with_alpha(0.)), 1.),
                ))
        });
    Some(
        div()
            .flex_none()
            .relative()
            .child(
                pane.h(px(TABS))
                    .px(px(MARGIN))
                    .pb(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .children(row),
            )
            .children(fades)
            .into_any_element(),
    )
}

/// In place of a model: this branch has no such configuration.
fn lacking(t: &Theme, m: &Merging, which: Which) -> Option<AnyElement> {
    let configuration = m.configuration().filter(|_| m.lacks(which))?;
    let of = match which {
        Which::Side(side) => m.head(side).branch.clone(),
        Which::Base => words::v_number(&m.base.1).to_string(),
    };
    let said = words::branch_has_no_name(&of, &configuration.name);
    Some(said_in_place(t, said.to_string()))
}

/// A sentence where a model would be.
fn said_in_place(t: &Theme, said: String) -> AnyElement {
    div()
        .size_full()
        .px(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .text_center()
        .text_size(px(13.))
        .text_color(c(t.ui.text_muted))
        .child(said)
        .into_any_element()
}

/// A model on its way: a spinner where it will be, not there at once, so one
/// that comes quickly has none.
fn coming(t: &Theme, which: Which) -> AnyElement {
    waiting(
        t,
        match which {
            Which::Side(Side::Ours) => "merge-coming-ours",
            Which::Side(Side::Theirs) => "merge-coming-theirs",
            Which::Base => "merge-coming-base",
        },
        None,
    )
}

/// The merged column's while the branches are compared: the branch merged into,
/// faint, as nothing of the other is in it yet.
fn covered(t: &Theme, model: AnyElement) -> AnyElement {
    let over = waiting(
        t,
        "merge-coming-merged",
        Some(ground(t, true).with_alpha(0.7)),
    );
    div()
        .relative()
        .size_full()
        .child(model)
        .child(div().absolute().inset_0().child(over))
        .into_any_element()
}

fn waiting(t: &Theme, id: &'static str, over: Option<Rgba>) -> AnyElement {
    use gpui::{Animation, AnimationExt as _};
    let wait = Animation::new(std::time::Duration::from_millis(700));
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .when_some(over, |d, veil| d.bg(c(veil)))
        .child(crate::kit::spinner(id, 20., t.ui.text_muted))
        .with_animation(
            gpui::ElementId::Name(format!("{id}-in").into()),
            wait,
            |d, k| d.opacity(((k - 0.4) / 0.6).max(0.)),
        )
        .into_any_element()
}

/// What is merged into what, how far it is, and its two ways out.
fn bar(st: &Entity<AppState>, state: &AppState, m: &Merging) -> AnyElement {
    let t = &state.theme;
    // the two names picked out of the sentence, wherever its language has them
    let said = words::merge_from_into(&m.theirs.branch, &m.ours.branch).to_string();
    let mut names: Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> = vec![];
    let strong = gpui::HighlightStyle {
        color: Some(c(t.ui.text_strong)),
        font_weight: Some(FontWeight::MEDIUM),
        ..Default::default()
    };
    for n in [&m.theirs.branch, &m.ours.branch] {
        let free = |i: usize| {
            names
                .iter()
                .all(|(r, _)| i + n.len() <= r.start || r.end <= i)
        };
        if let Some((i, _)) = said.match_indices(n.as_str()).find(|(i, _)| free(*i)) {
            names.push((i..i + n.len(), strong));
        }
    }
    names.sort_by_key(|(r, _)| r.start);
    let title = div()
        .flex_1()
        .flex_basis(px(0.))
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(14.))
                .text_color(c(t.ui.text_muted))
                .child(gpui::StyledText::new(said).with_highlights(names)),
        )
        .child(swap(st, state, m));
    let finish = if !m.read() || m.working() {
        btn_off(
            t,
            "merge-finish",
            words::FINISH_MERGE.text(),
            None,
            words::STILL_BUILDING.text(),
        )
        .into_any_element()
    } else {
        let tip = if m.left > 0 {
            words::count_conflicts_stay_as_in(&m.left, &m.ours.branch).to_string()
        } else {
            m.of_kind(
                words::SHOWS_THE_MERGED_PART,
                words::SHOWS_THE_MERGED_ASSEMBLY,
                words::SHOWS_THE_MERGED_DRAWING,
            )
            .text()
            .to_owned()
        };
        let theme = t.clone();
        btn(
            st,
            t,
            "merge-finish",
            words::FINISH_MERGE.text(),
            None,
            if m.settled() {
                Btn::Primary
            } else {
                Btn::Outline
            },
            "pdm.merge_finish",
            json!({}),
        )
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .into_any_element()
    };
    div()
        .flex_none()
        .h(crate::kit::dense(50.))
        .pl(px(18.))
        .pr(px(12.))
        .flex()
        .items_center()
        .gap(px(16.))
        .bg(c(t.ui.bg_surface))
        .rounded(crate::kit::radius(10.))
        .child(title)
        .child(progress(st, t, m))
        .child(
            div()
                .flex_1()
                .flex_basis(px(0.))
                .flex()
                .items_center()
                .justify_end()
                .gap(px(6.))
                .child(btn(
                    st,
                    t,
                    "merge-cancel",
                    words::CANCEL.text(),
                    None,
                    Btn::Quiet,
                    "pdm.merge_cancel",
                    json!({}),
                ))
                .child(finish),
        )
        .into_any_element()
}

/// Merge the other way round.
fn swap(st: &Entity<AppState>, state: &AppState, m: &Merging) -> AnyElement {
    let t = &state.theme;
    let why = state.merge_swap_refused(m).map(|w| w.to_string());
    let tip = if m.answers.is_empty() {
        words::MERGE_THE_OTHER_WAY_ROUND
    } else {
        words::MERGE_THE_OTHER_WAY_ROUND_CLEARS
    }
    .text();
    let theme = t.clone();
    let off = why.is_some();
    let b = text_button(t, "merge-swap", off)
        .flex_none()
        .size(px(28.))
        .justify_center()
        .child(ic(
            "swap",
            14.,
            if off {
                t.ui.text_faint
            } else {
                t.ui.text_muted
            },
        ))
        .tooltip(move |_, cx| Tooltip::why(tip, None, why.clone(), &theme, cx));
    if off {
        return b.into_any_element();
    }
    b.on_click(command(st, "pdm.merge_swap", json!({})))
        .into_any_element()
}

/// A control that is only its words, or its picture, until pointed at.
fn text_button(t: &Theme, id: &'static str, off: bool) -> Stateful<Div> {
    let hover = t.ui.text_strong;
    let b = div()
        .id(id)
        .flex()
        .items_center()
        .text_color(c(t.ui.text_muted));
    if off {
        b
    } else {
        b.cursor_pointer()
            .hover(move |s| s.text_color(c(hover)))
            .active(|s| s.opacity(0.7))
    }
}

/// How many conflicts are left, with the way to the next and the one before;
/// what is wrong, or that all is settled.
fn progress(st: &Entity<AppState>, t: &Theme, m: &Merging) -> AnyElement {
    let failing = m.failing();
    let elsewhere = m.failing_elsewhere();
    let (text, col) = if let Some(why) = &m.refused {
        (why.to_string(), t.ui.error)
    } else if !m.read() {
        (String::new(), t.ui.text_muted)
    } else if m.left > 0 {
        (
            words::count_conflicts_left(&m.left).to_string(),
            t.ui.warning,
        )
    } else if let Some((line, why)) = m.script_fails() {
        (crate::pdm_merge_script::fails_said(*line, why), t.ui.error)
    } else if let [one] = failing.as_slice() {
        (
            if m.assembly {
                words::label_cannot_be_met(&one.label)
            } else {
                words::label_does_not_build(&one.label)
            }
            .to_string(),
            t.ui.error,
        )
    } else if !failing.is_empty() {
        (
            if m.assembly {
                words::count_mates_cannot_be_met(&failing.len())
            } else {
                words::count_features_do_not_build(&failing.len())
            }
            .to_string(),
            t.ui.error,
        )
    } else if let [one, ..] = elsewhere.as_slice() {
        (
            if m.assembly {
                words::a_mate_cannot_be_met_in(&one.name)
            } else {
                words::something_does_not_build_in(&one.name)
            }
            .to_string(),
            t.ui.error,
        )
    } else if m.conflicts() > 0 {
        (
            words::EVERY_CONFLICT_IS_RESOLVED.text().to_owned(),
            t.ui.text,
        )
    } else {
        (words::THERE_ARE_NO_CONFLICTS.text().to_owned(), t.ui.text)
    };
    let step = |id: &'static str, icon: &'static str, by: i32, tip: cad_words::Msg| {
        let theme = t.clone();
        text_button(t, id, false)
            .size(px(28.))
            .justify_center()
            .child(ic(icon, 14., t.ui.text_muted))
            .tooltip(move |_, cx| Tooltip::view(tip.text(), None, &theme, cx))
            .on_click(command(st, "pdm.merge_step", json!({ "by": by })))
    };
    // one left is as far down a long list as any
    let steps = m.read() && m.left > 0;
    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(4.))
        .children(steps.then(|| {
            step(
                "merge-previous",
                "chevron-left",
                -1,
                words::PREVIOUS_CONFLICT,
            )
        }))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(13.))
                .text_color(c(col))
                .child(text),
        )
        .children(steps.then(|| step("merge-next", "chevron-right", 1, words::NEXT_CONFLICT)))
        .into_any_element()
}

/// A column's name: a branch's dot, its version and whose it is; the merged
/// one's, with the version before both to look at.
fn head(
    st: &Entity<AppState>,
    state: &AppState,
    m: &Merging,
    col: Col,
    cols: [Rgba; 2],
) -> AnyElement {
    let t = &state.theme;
    let name = |s: String, weight| {
        div()
            .min_w_0()
            .truncate()
            .text_size(px(14.))
            .font_weight(weight)
            .text_color(c(t.ui.text_strong))
            .child(s)
    };
    let faint = |s: String| {
        div()
            .flex_none()
            .text_size(px(12.5))
            .text_color(c(t.ui.text_muted))
            .child(s)
    };
    let row = div()
        .size_full()
        .px(px(14.))
        .flex()
        .items_center()
        .gap(px(8.));
    match col {
        Col::Side(side) => {
            let h = m.head(side);
            row.child(dot(cols[at(side)], 7.))
                .child(name(h.branch.clone(), FontWeight::MEDIUM))
                .child(faint(words::v_number_who(&h.number, &h.who).to_string()))
                .children(
                    (side == Side::Theirs && state.merge_leaves_out(m.item, h.branch_id)).then(
                        || {
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.5))
                                .text_color(c(t.ui.warning))
                                .child(words::YOUR_UNCOMMITTED_CHANGES.text())
                        },
                    ),
                )
                .into_any_element()
        }
        Col::Merged => {
            let toggle = if m.before {
                words::SHOW_MERGED
            } else {
                words::SHOW_BEFORE
            };
            row.child(name(
                if m.before {
                    words::BEFORE_BOTH
                } else {
                    words::MERGED
                }
                .text()
                .into(),
                FontWeight::SEMIBOLD,
            ))
            .children(
                m.before
                    .then(|| faint(words::v_number(&m.base.1).to_string())),
            )
            .children((m.read() && m.working()).then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(crate::kit::spinner("merge-building", 12., t.ui.text_faint))
                    .child(faint(words::BUILDING.text().into()))
            }))
            .child(div().flex_1())
            .child(
                text_button(t, "merge-before", false)
                    .flex_none()
                    .h(px(28.))
                    .text_size(px(12.5))
                    .child(toggle.text())
                    .on_click(command(st, "pdm.merge_before", json!({}))),
            )
            .into_any_element()
        }
    }
}

/// Between the models and the lists: dragged, the models grow or shrink; a
/// double-click puts their own height back.
fn models_edge(st: &Entity<AppState>, state: &AppState) -> AnyElement {
    let on = state.merge_drag.is_some();
    let (reset, cmd) = (
        crate::settings::MERGE_MODELS.1,
        "window.merge_models_height",
    );
    let id = "merge-models-edge";
    crate::controls::height_edge(id, &state.theme, on, reset, cmd, st, |s, y| {
        s.merge_drag = Some((y, s.settings.merge_models))
    })
    .px(px(20.))
    .into_any_element()
}

/// Over the list: whether it has only what changed, how much that is, and the
/// way through it.
fn over_list(st: &Entity<AppState>, t: &Theme, m: &Merging) -> Option<AnyElement> {
    if !m.read() {
        return None;
    }
    let changes = m.changes();
    let n = changes.len();
    let at = (changes.iter()).position(|(k, _)| Some(*k) == m.change.as_deref());
    let any = m.rows.iter().any(crate::pdm_merge_rows::unchanged);
    let set = st.clone();
    let only = div()
        .size_full()
        .px(px(8.))
        .flex()
        .items_center()
        .children(any.then(|| {
            crate::controls::switch_row(
                "merge-only-changes",
                t,
                words::ONLY_SHOW_CHANGES.text(),
                None,
                m.folded,
                move |on, _, cx| {
                    set.update(cx, |s, cx| {
                        s.run("pdm.merge_fold", json!({ "on": on }));
                        cx.notify();
                    });
                },
            )
            .flex_none()
        }));
    let said = match at {
        Some(i) => words::n_of_count_changes(&n, &(i + 1)),
        None => words::count_changes(&n),
    };
    let theme = t.clone();
    let step = json!({ "by": -1, "changes": true });
    let before = text_button(t, "merge-previous-change", false)
        .flex_none()
        .size(px(28.))
        .justify_center()
        .child(ic("chevron-up", 14., t.ui.text_muted))
        .tooltip(move |_, cx| Tooltip::view(words::PREVIOUS_CHANGE.text(), None, &theme, cx))
        .on_click(command(st, "pdm.merge_step", step));
    let next = btn(
        st,
        t,
        "merge-next-change",
        words::NEXT_CHANGE.text(),
        Some("chevron-down"),
        Btn::Outline,
        "pdm.merge_step",
        json!({ "by": 1, "changes": true }),
    );
    let through = div()
        .size_full()
        .px(px(14.))
        .flex()
        .items_center()
        .gap(px(4.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .text_color(c(t.ui.text_muted))
                .child(said.to_string()),
        )
        .when(n > 0, |d| d.child(before).child(next));
    let cells = [
        only.into_any_element(),
        through.into_any_element(),
        div().into_any_element(),
    ];
    Some(across(cells).flex_none().h(px(OVER)).into_any_element())
}

/// The key a line of the list is stepped to by.
fn line_key<'a>(l: &Listed<'a>) -> Option<&'a str> {
    match l {
        Listed::Row(r) => Some(&r.key),
        Listed::NotMerged(name) => Some(name),
        _ => None,
    }
}

/// The line Next Change is at, marked at its start and, unless it is a
/// `conflict`, whose cards are lit already, washed across the three columns.
pub(crate) fn stepped_to(t: &Theme, at: bool, conflict: bool, line: Div) -> Div {
    let line = line.flex_none();
    if !at {
        return line;
    }
    let over = || div().absolute().top(px(1.)).bottom(px(1.));
    line.relative()
        .children((!conflict).then(|| {
            over()
                .left(px(10.))
                .right(px(10.))
                .rounded(crate::kit::radius(8.))
                .bg(c(t.ui.accent.with_alpha(0.08)))
        }))
        .child(
            over()
                .left(px(4.))
                .w(px(3.))
                .rounded_full()
                .bg(c(t.ui.accent)),
        )
}

/// How tall a line of the list is, the room round it with it.
fn height(l: &Listed, settings: &[Setting]) -> f32 {
    match l {
        Listed::OtherChanges | Listed::In(_) | Listed::Mates => 38.,
        Listed::NotMerged(_) => LINE,
        Listed::Row(r) if r.conflict.is_none() => LINE,
        Listed::Row(_) if settings.len() < 2 => ONE + 2. * ROUND,
        Listed::Row(_) => HEAD + SETTING * settings.len() as f32 + FOOT + 2. * ROUND,
    }
}

/// The three lists as one, so they scroll together and each feature is on one
/// line in all of them.
fn list(st: &Entity<AppState>, state: &AppState, m: &Merging, cols: [Rgba; 2]) -> AnyElement {
    let t = &state.theme;
    if !m.read() {
        return across([
            div().into_any_element(),
            div()
                .px(px(18.))
                .pt(px(14.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(13.))
                .text_color(c(t.ui.text_muted))
                .child(crate::kit::spinner("merge-reading", 13., t.ui.text_faint))
                .child(words::COMPARING_THE_BRANCHES.text())
                .into_any_element(),
            div().into_any_element(),
        ])
        .flex_1()
        .into_any_element();
    }
    if m.script {
        return crate::pdm_merge_script::list(st, state, m, cols)
            .unwrap_or_else(|| div().into_any_element());
    }
    let lines: Vec<(Listed, Vec<Setting>)> = listed(m)
        .into_iter()
        .map(|l| {
            let settings = match &l {
                Listed::Row(r) => state.merge_settings(m, r),
                _ => vec![],
            };
            (l, settings)
        })
        .collect();
    let mut tops = vec![0.];
    for (l, s) in &lines {
        tops.push(tops[tops.len() - 1] + height(l, s));
    }
    let total = tops[lines.len()];
    let (pane, handle) = crate::controls::scroll_y("merge-rows");
    if m.reveal.take()
        && let Some(i) = lines
            .iter()
            .position(|(l, _)| line_key(l).is_some_and(|k| Some(k) == m.revealed()))
    {
        crate::controls::centre(&handle, tops[i], tops[i + 1], total);
    }
    let (range, above, below) = crate::controls::rows_in_view(&handle, &tops);
    let mut rows = div()
        .flex()
        .flex_col()
        .child(div().h(px(above)).flex_none());
    for (l, settings) in &lines[range] {
        let cells = COLS.map(|col| match l {
            Listed::OtherChanges => heading(t, words::OTHER_CHANGES.text().into(), col),
            Listed::Mates => heading(t, words::MATES.text().into(), col),
            Listed::In(name) => heading(t, words::in_name(name).to_string(), col),
            Listed::NotMerged(name) => not_merged(t, m, name, col),
            Listed::Row(r) => match &r.conflict {
                Some(q) => conflict(st, state, m, r, q, settings, col, cols),
                None => plain(state, m, r, col, cols),
            },
        });
        let at = line_key(l).is_some_and(|k| Some(k) == m.change.as_deref());
        let conflict = matches!(l, Listed::Row(r) if r.conflict.is_some());
        rows = rows.child(stepped_to(t, at, conflict, across(cells)).h(px(height(l, settings))));
    }
    let pane = pane
        .size_full()
        .child(rows.child(div().h(px(below)).flex_none()));
    // a flex box: the pane is then as high as it, and scrolls, not as its rows
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(crate::controls::with_thumb(pane, handle, true, t))
        .into_any_element()
}

fn heading(t: &Theme, text: String, col: Col) -> AnyElement {
    if col != Col::Side(Side::Ours) {
        return div().into_any_element();
    }
    div()
        .size_full()
        .px(px(8.))
        .pb(px(6.))
        .flex()
        .items_end()
        .text_size(px(12.))
        .text_color(c(t.ui.text_muted))
        .child(text)
        .into_any_element()
}

/// What the merged branch changed and the merge leaves as the other has it.
fn not_merged(t: &Theme, m: &Merging, what: &str, col: Col) -> AnyElement {
    let (label, icon) = crate::pdm_merge_rows::not_merged_said(what);
    let (left, right) = sides_of(col);
    let (tone, said, said_col) = match col {
        Col::Side(Side::Ours) => (t.ui.text_muted, None, t.ui.text),
        Col::Merged => (t.ui.text_muted, Some(words::NOT_MERGED), t.ui.warning),
        Col::Side(Side::Theirs) => (t.ui.text_strong, Some(words::CHANGED), t.ui.text_muted),
    };
    let tip = if m.assembly {
        words::name_keeps_its_own_assembly(&m.ours.branch)
    } else {
        words::name_keeps_its_own(&m.ours.branch)
    }
    .to_string();
    let theme = t.clone();
    div()
        .id(gpui::SharedString::from(format!(
            "merge-{}-{what}",
            col_word(col)
        )))
        .size_full()
        .pl(px(left))
        .pr(px(right))
        .flex()
        .items_center()
        .gap(px(9.))
        .text_size(px(13.))
        .child(ic(icon, 15., t.ui.text_muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c(tone))
                .child(label.text()),
        )
        .children(said.map(|s| div().flex_none().text_color(c(said_col)).child(s.text())))
        .when(col == Col::Merged, |d| {
            d.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        })
        .into_any_element()
}

fn row_icon(r: &Row) -> &'static str {
    match &r.what {
        What::Feature { kind, .. } => crate::feature_tree::feature_icon(kind),
        What::Component { assembly: true, .. } => "start-assembly",
        What::Component {
            algorithmic: true, ..
        } => "algo-part",
        What::Component { .. } => "part",
        What::Mate { mate, .. } => crate::assembly_edit::mate_icon(*mate),
        What::ComponentPattern { circular: true, .. } => "component-circular-pattern",
        What::ComponentPattern { .. } => "component-linear-pattern",
        What::Variable => "dock-variables",
        What::Property => "label",
        What::Configuration { field, .. } => match field.as_str() {
            "value" => "dock-variables",
            "material" => "dock-materials",
            "property" => "label",
            "body" | "use" => "part",
            _ => "dock-configurations",
        },
        What::Body { .. } => "part",
        What::Lines { .. } => "pencil",
        What::Sheet { .. } => "d-sheet",
        What::View { kind, .. } => match kind {
            DrawnView::Section => "d-section",
            DrawnView::Detail => "d-detail",
            DrawnView::Flat => "flat-pattern",
            DrawnView::Model | DrawnView::Projected => "d-view",
        },
        What::DrawnModel => "part",
        What::DrawingStyle => "dock-styles",
        What::DrawingRevisions => "history",
        What::Order => "history",
        What::DrawingSettings | What::Other { .. } => "gear",
    }
}

/// How a name is written.
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    /// The same in both, or as the other branch left it.
    Faint,
    Plain,
    Strong,
    /// Deleted, or it does not build.
    Red,
}

/// A row's picture and name, and what is said of it at the end; `out`, it is
/// suppressed here.
#[allow(clippy::too_many_arguments)]
fn line(
    state: &AppState,
    r: &Row,
    called: String,
    tone: Tone,
    gone: bool,
    out: bool,
    label: &str,
    value: String,
    value_col: Rgba,
) -> [AnyElement; 2] {
    let t = &state.theme;
    let col = match tone {
        Tone::Faint => t.ui.text_muted,
        Tone::Plain => t.ui.text,
        Tone::Strong => t.ui.text_strong,
        Tone::Red => t.ui.error,
    };
    let inset = matches!(
        &r.what,
        What::Feature { under: Some(_), .. } | What::View { .. }
    );
    let name = div()
        .flex_1()
        .min_w_0()
        .pl(px(if inset { 16. } else { 0. }))
        .flex()
        .items_center()
        .gap(px(9.))
        .child(
            div()
                .flex_none()
                .when(tone == Tone::Faint, |d| d.opacity(0.75))
                .child(ic(
                    row_icon(r),
                    15.,
                    if tone == Tone::Red {
                        t.ui.error
                    } else {
                        t.ui.text_muted
                    },
                )),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(c(col))
                .when(tone == Tone::Strong, |d| d.font_weight(FontWeight::MEDIUM))
                .when(gone || out, |d| d.line_through())
                .child(called),
        )
        // what a conflict's row says is what it asks: a name struck through
        // beside a value taken is not told by it
        .children((out && !gone && r.conflict.is_some()).then(|| {
            div()
                .flex_none()
                .text_color(c(t.ui.text_muted))
                .child(words::SUPPRESSED.text())
        }));
    let said = div()
        .min_w_0()
        .max_w(gpui::relative(0.62))
        .flex()
        .gap(px(6.))
        .children((!label.is_empty()).then(|| {
            div()
                .min_w_0()
                .truncate()
                .text_color(c(t.ui.text_muted))
                .child(label.to_owned())
        }))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(c(value_col))
                .child(value),
        );
    [name.into_any_element(), said.into_any_element()]
}

/// The dots at a merged line's edges: which branch, or both, it is from.
pub(crate) fn from_dots(
    t: &Theme,
    m: &Merging,
    r: &Row,
    sides: [bool; 2],
    cols: [Rgba; 2],
    tall: f32,
) -> Vec<AnyElement> {
    [Side::Ours, Side::Theirs]
        .into_iter()
        .filter(|s| sides[at(*s)])
        .map(|side| {
            let theme = t.clone();
            let tip = words::taken_from_branch(&m.head(side).branch).to_string();
            let d = div()
                .id(gpui::SharedString::from(format!(
                    "merge-from-{}-{}",
                    word(side),
                    r.key
                )))
                .absolute()
                .top_0()
                .h(px(tall))
                .w(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .child(dot(cols[at(side)], 6.))
                .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
            match side {
                Side::Ours => d.left_0(),
                Side::Theirs => d.right_0(),
            }
            .into_any_element()
        })
        .collect()
}

/// Where a line's name starts and its end stops: clear of a tick beside the
/// merged column, so names line up whether or not they have one.
fn sides_of(col: Col) -> (f32, f32) {
    match col {
        Col::Side(Side::Ours) => (8., 34.),
        Col::Merged => (18., 18.),
        Col::Side(Side::Theirs) => (36., 10.),
    }
}

/// What a row is called in a column.
fn called_in(state: &AppState, m: &Merging, r: &Row, col: Col) -> String {
    match col {
        Col::Side(s) => state.merge_label_in(r, Which::Side(s)),
        Col::Merged if m.before => state.merge_label_in(r, Which::Base),
        Col::Merged => state.merge_label(r),
    }
}

/// A line that asks nothing: the same in both, or changed, added or deleted
/// by one branch, which the merge takes.
fn plain(state: &AppState, m: &Merging, r: &Row, col: Col, cols: [Rgba; 2]) -> AnyElement {
    let t = &state.theme;
    let before = col == Col::Merged && m.before;
    // this column has what the branch did, or the merge took from it
    let by = |s: Side| crate::pdm_merge_rows::taken_from(r, s);
    let here = match col {
        Col::Side(s) => by(s),
        Col::Merged => !m.before && (by(Side::Ours) || by(Side::Theirs)),
    };
    let out = left_out(m, r, col);
    let blank = || div().into_any_element();
    let fails = r.fails.is_some() && col == Col::Merged && !m.before;
    let change = r.change.unwrap_or(Change::Changed);
    // a feature one branch added is nowhere else
    if r.change == Some(Change::Added) && !here {
        return blank();
    }
    let mut tip: Option<String> = None;
    let mut wash: Option<(Rgba, f32)> = None;
    let (tone, gone, label, value, value_col) = if fails {
        wash = Some((t.ui.error, 0.12));
        tip = (r.fails.as_ref())
            .map(|w| w.to_string())
            .filter(|w| !w.is_empty());
        (
            Tone::Red,
            false,
            String::new(),
            if m.assembly {
                words::CANNOT_BE_MET
            } else {
                words::DOES_NOT_BUILD
            }
            .text()
            .to_owned(),
            t.ui.error,
        )
    } else if r.gone_in.is_some_and(|s| col == Col::Side(s)) {
        // gone there with the component it was on
        let said = words::DELETED.text().to_owned();
        (Tone::Faint, true, String::new(), said, t.ui.text_muted)
    } else if r.dropped && col == Col::Merged && !m.before {
        let said = words::DELETED.text().to_owned();
        (Tone::Red, true, String::new(), said, t.ui.error)
    } else if before
        && r.change == Some(Change::Changed)
        && let Some(side) = r.from
        && let [one] = state.merge_changed(m, r, side).as_slice()
    {
        // as it was, where one branch changed one thing of it
        (
            Tone::Plain,
            false,
            one.label.clone(),
            one.base.clone(),
            t.ui.text,
        )
    } else if !here {
        let tone = if before && !crate::pdm_merge_rows::unchanged(r) {
            Tone::Plain
        } else {
            Tone::Faint
        };
        (tone, false, String::new(), String::new(), t.ui.text)
    } else {
        match change {
            Change::Added => {
                wash = Some((t.ui.success, 0.12));
                // a feature's name says what is new; a value's says of what
                let new = (r.values.is_some() && r.from.is_some())
                    .then(|| state.merge_changed(m, r, r.from.unwrap_or(Side::Theirs)))
                    .and_then(|s| s.into_iter().next());
                let (label, value) = new.map_or_else(Default::default, |s| (s.label, s.ours));
                (Tone::Strong, false, label, value, t.ui.text)
            }
            Change::Deleted => (
                Tone::Red,
                true,
                String::new(),
                words::DELETED.text().to_owned(),
                t.ui.error,
            ),
            c @ (Change::Moved | Change::Used) => (
                Tone::Strong,
                false,
                String::new(),
                did(r, c).text().to_owned(),
                t.ui.text_muted,
            ),
            Change::Changed => {
                let all = match col {
                    Col::Side(s) => state.merge_changed(m, r, s),
                    Col::Merged => state.merge_changed_by_both(m, r),
                };
                let said = |s: &Setting| {
                    let side = if s.by_ours { Side::Ours } else { Side::Theirs };
                    if col == Col::Merged {
                        s.of(side).to_owned()
                    } else {
                        s.was_to_now(side)
                    }
                };
                match all.as_slice() {
                    [] => (
                        Tone::Strong,
                        false,
                        String::new(),
                        words::CHANGED.text().to_owned(),
                        t.ui.text_muted,
                    ),
                    [one] => (
                        Tone::Strong,
                        false,
                        one.label.clone(),
                        said(one),
                        t.ui.text_strong,
                    ),
                    more => {
                        tip = Some(
                            more.iter()
                                .map(|s| words::label_value(&s.label, &said(s)).to_string())
                                .collect::<Vec<_>>()
                                .join("\n"),
                        );
                        (
                            Tone::Strong,
                            false,
                            String::new(),
                            words::count_settings_changed(&more.len()).to_string(),
                            t.ui.text_muted,
                        )
                    }
                }
            }
        }
    };
    let dropped = r.dropped && col == Col::Merged && !m.before;
    let tip = tip
        .or_else(|| {
            dropped.then(|| {
                let of_drawing = words::DELETED_WITH_WHAT_IT_IS_MADE_FROM;
                let of_assembly = words::DELETED_WITH_ITS_COMPONENT;
                m.of_kind(of_assembly, of_assembly, of_drawing).to_string()
            })
        })
        .or_else(|| suppressed_tip(m, r, col));
    let (left, right) = sides_of(col);
    let base = ground(t, col == Col::Merged);
    let theme = t.clone();
    let dots = if col == Col::Merged && here && !r.dropped {
        from_dots(t, m, r, [by(Side::Ours), by(Side::Theirs)], cols, LINE - 2.)
    } else {
        vec![]
    };
    div()
        .size_full()
        .py(px(1.))
        .child(
            div()
                .id(gpui::SharedString::from(format!(
                    "merge-{}-{}",
                    col_word(col),
                    r.key
                )))
                .relative()
                .size_full()
                .pl(px(left))
                .pr(px(right))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(crate::kit::radius(8.))
                .text_size(px(13.))
                .when_some(wash, |d, (col, much)| d.bg(c(base.mix(col, much))))
                .children(line(
                    state,
                    r,
                    called_in(state, m, r, col),
                    tone,
                    gone,
                    out,
                    &label,
                    value,
                    value_col,
                ))
                .children(dots)
                .when_some(tip, |d, tip| {
                    d.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                }),
        )
        .into_any_element()
}

/// The feature is suppressed in the configuration showing, as this column has
/// it: struck through, as in the tree.
///
/// [`suppressed_tip`] says so where it is pointed at.
fn left_out(m: &Merging, r: &Row, col: Col) -> bool {
    r.suppressed.is_some_and(|s| match col {
        Col::Side(side) => s.of(side),
        Col::Merged if m.before => s.base,
        Col::Merged => s.merged,
    })
}

fn suppressed_tip(m: &Merging, r: &Row, col: Col) -> Option<String> {
    let c = m.configuration().filter(|_| left_out(m, r, col))?;
    Some(words::suppressed_in_name(&c.name).to_string())
}

pub(crate) fn col_word(col: Col) -> &'static str {
    match col {
        Col::Side(s) => word(s),
        Col::Merged => "merged",
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tick {
    Off,
    /// Some of its settings, not all.
    Part,
    On,
}

pub(crate) fn tick(t: &Theme, is: Tick, size: f32) -> Div {
    let line = match is {
        Tick::Off => t.ui.text_faint,
        _ => t.ui.accent,
    };
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .border_1()
        .border_color(c(line))
        .flex()
        .items_center()
        .justify_center()
        .when(is == Tick::On, |d| d.bg(c(t.ui.accent)))
        .children((is != Tick::Off).then(|| {
            ic(
                "check",
                size * 0.72,
                if is == Tick::On {
                    t.ui.accent_fg
                } else {
                    t.ui.accent
                },
            )
        }))
}

/// A conflict in one column: a branch's card, with the tick that takes it,
/// or what the merge has of it.
#[allow(clippy::too_many_arguments)]
fn conflict(
    st: &Entity<AppState>,
    state: &AppState,
    m: &Merging,
    r: &Row,
    q: &Conflict,
    settings: &[Setting],
    col: Col,
    cols: [Rgba; 2],
) -> AnyElement {
    let inner = match col {
        Col::Side(side) => card(st, state, m, r, q, settings, side),
        Col::Merged => merged(st, state, m, r, q, settings, cols),
    };
    div()
        .size_full()
        .py(px(ROUND))
        .child(inner)
        .into_any_element()
}

fn card(
    st: &Entity<AppState>,
    state: &AppState,
    m: &Merging,
    r: &Row,
    q: &Conflict,
    settings: &[Setting],
    side: Side,
) -> AnyElement {
    let t = &state.theme;
    let now = taken(q);
    let all = now.iter().all(|s| *s == Some(side));
    let some = now.contains(&Some(side)) || settings.iter().any(|s| both_added(q, s));
    let lost = now.iter().all(|s| s.is_some_and(|s| s != side));
    // taken setting by setting: each says its own
    let by_setting = matches!(q.answer, Some(Answer::Both(_)));
    let mixed = !all && !lost && (by_setting || now.iter().any(Option::is_some));
    let is = match (all, some) {
        (true, _) => Tick::On,
        (_, true) => Tick::Part,
        _ => Tick::Off,
    };
    let change = change_of(q, side);
    let gone = change == Change::Deleted;
    let one = settings.len() < 2;
    let (label, value, value_col) = if gone {
        (String::new(), words::DELETED.text().to_owned(), t.ui.error)
    } else if let [s] = settings {
        (s.label.clone(), s.was_to_now(side), t.ui.text_strong)
    } else if settings.is_empty() {
        // kept by this branch and deleted by the other: what it changed
        match state.merge_changed(m, r, side).as_slice() {
            [s] if change == Change::Changed => {
                (s.label.clone(), s.was_to_now(side), t.ui.text_strong)
            }
            more if change == Change::Changed && more.len() > 1 => (
                String::new(),
                words::count_settings_changed(&more.len()).to_string(),
                t.ui.text,
            ),
            _ => (String::new(), did(r, change).text().to_owned(), t.ui.text),
        }
    } else {
        (String::new(), String::new(), t.ui.text)
    };
    let said = line(
        state,
        r,
        state.merge_label_in(r, Which::Side(side)),
        if gone { Tone::Red } else { Tone::Strong },
        gone,
        left_out(m, r, Col::Side(side)),
        &label,
        value,
        value_col,
    );
    let ours = side == Side::Ours;
    let theme = t.clone();
    let (branch, called) = (&m.head(side).branch, state.merge_label(r));
    let mut tip = if gone {
        words::delete_label_as_branch_does(branch, &called).to_string()
    } else {
        words::take_label_from_branch(branch, &called).to_string()
    };
    // resolved in those too, unless it is one that was already
    if !m.with.contains_key(&r.key)
        && let also = m.asked_in(r)
        && !also.is_empty()
    {
        let names: Vec<&str> = also.iter().map(|c| c.name.as_str()).collect();
        tip = format!("{tip}\n{}", words::also_in_names(&names.join(", ")));
    }
    if let Some(out) = suppressed_tip(m, r, Col::Side(side)) {
        tip = format!("{tip}\n{out}");
    }
    let hover = t.ui.bg_hover;
    let mut head = div()
        .id(gpui::SharedString::from(format!(
            "merge-{}-{}",
            word(side),
            r.key
        )))
        .w_full()
        .h(px(if one { ONE } else { HEAD }))
        .pl(px(if ours { 8. } else { 9. }))
        .pr(px(if ours { 9. } else { 10. }))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(crate::kit::radius(9.))
        .cursor_pointer()
        .hover(move |s| s.bg(c(hover)));
    let mark = tick(t, is, TICK);
    head = if ours {
        head.children(said).child(mark)
    } else {
        head.child(mark).children(said)
    };
    let head = head
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .on_click(command(
            st,
            "pdm.merge_answer",
            json!({ "key": r.key, "answer": if all { "none" } else { word(side) } }),
        ));
    div()
        .size_full()
        .rounded(crate::kit::radius(9.))
        .bg(c(t.ui.bg_surface.mix(t.ui.text, 0.06)))
        .text_size(px(13.))
        .when(lost, |d| d.opacity(0.45))
        .child(head)
        .children((!one).then(|| {
            div().children(settings.iter().enumerate().map(|(i, s)| {
                setting(
                    st,
                    t,
                    r,
                    q,
                    s,
                    i,
                    side,
                    now.get(s.unit).copied().flatten(),
                    mixed,
                )
            }))
        }))
        .into_any_element()
}

/// One of a conflict's settings on a branch's card: pointed at it shows a
/// tick of its own, to take it alone.
#[allow(clippy::too_many_arguments)]
fn setting(
    st: &Entity<AppState>,
    t: &Theme,
    r: &Row,
    q: &Conflict,
    s: &Setting,
    i: usize,
    side: Side,
    now: Option<Side>,
    mixed: bool,
) -> AnyElement {
    let ours = side == Side::Ours;
    let both = both_added(q, s);
    let on = both || now == Some(side);
    let group = gpui::SharedString::from(format!("merge-setting-{}-{i}-{}", word(side), r.key));
    let value = if s.by(side) {
        s.was_to_now(side)
    } else {
        s.of(side).to_owned()
    };
    let mark = div()
        .flex_none()
        .w(px(TICK))
        .flex()
        .justify_center()
        .when(!mixed, |d| {
            d.invisible().group_hover(group.clone(), |s| s.visible())
        })
        .child(tick(t, if on { Tick::On } else { Tick::Off }, 14.));
    let said = [
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_color(c(t.ui.text_muted))
            .child(s.label.clone()),
        div()
            .min_w_0()
            .max_w(gpui::relative(0.6))
            .truncate()
            .text_color(c(if s.by(side) {
                t.ui.text_strong
            } else {
                t.ui.text_muted
            }))
            .child(value),
    ];
    let hover = t.ui.bg_hover;
    let mut row = div()
        .id(group.clone())
        .h(px(SETTING))
        .w_full()
        .pl(px(if ours { 33. } else { 9. }))
        .pr(px(if ours { 9. } else { 10. }))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(crate::kit::radius(8.))
        .when(mixed && now.is_some() && !on, |d| d.opacity(0.45));
    row = if ours {
        row.children(said).when(q.both, |d| d.child(mark))
    } else {
        row.when(q.both, |d| d.child(mark))
            .child(div().w(px(15.)).flex_none())
            .children(said)
    };
    let Some(unit) = q.units.get(s.unit).filter(|_| q.both) else {
        return row.into_any_element();
    };
    row.group(group)
        .cursor_pointer()
        .hover(move |s| s.bg(c(hover)))
        .on_click(command(
            st,
            "pdm.merge_answer",
            json!({
                "key": r.key,
                "unit": unit.key,
                // of two kept, the other's alone
                "side": match (both, on) {
                    (true, _) => word(side.other()),
                    (_, true) => "none",
                    _ => word(side),
                },
            }),
        ))
        .into_any_element()
}

/// What the merge has of a conflict: as the branch selected has it, or both
/// until one is.
fn merged(
    st: &Entity<AppState>,
    state: &AppState,
    m: &Merging,
    r: &Row,
    q: &Conflict,
    settings: &[Setting],
    cols: [Rgba; 2],
) -> AnyElement {
    let t = &state.theme;
    let now = taken(q);
    let open = !q.answered && !m.before;
    let current = m.current.as_ref() == Some(&r.key);
    let one = settings.len() < 2;
    let deleted = |s: Side| change_of(q, s) == Change::Deleted;
    let kept = now.first().copied().flatten();
    let gone = !m.before && q.answered && kept.is_some_and(deleted);
    let fails = r.fails.is_some() && !m.before;
    let value = |s: &Setting| {
        if m.before {
            s.base.clone()
        } else if s.ours == s.theirs && now.get(s.unit).copied().flatten().is_none() {
            // nothing to read of either ("Changed or Changed"): whose is
            let of = |side: Side| &m.head(side).branch;
            words::one_or_other(of(Side::Ours), of(Side::Theirs)).to_string()
        } else {
            AppState::merge_now(q, s)
        }
    };
    let colour = |s: &Setting| {
        let selected = now.get(s.unit).copied().flatten().is_some();
        if open && !selected && !both_added(q, s) {
            t.ui.warning
        } else {
            t.ui.text_strong
        }
    };
    let also = m.asked_in(r).len();
    let (label, said, col) = if fails {
        (
            String::new(),
            if m.assembly {
                words::CANNOT_BE_MET
            } else {
                words::DOES_NOT_BUILD
            }
            .text()
            .to_owned(),
            t.ui.error,
        )
    } else if let [s] = settings {
        (
            // the same question in others: resolved there with it
            if also > 0 && !m.before {
                words::in_count_configurations(&(also + 1)).to_string()
            } else if open {
                String::new()
            } else {
                s.label.clone()
            },
            value(s),
            colour(s),
        )
    } else if !settings.is_empty() || m.before {
        (String::new(), String::new(), t.ui.text)
    } else if gone {
        (String::new(), words::DELETED.text().to_owned(), t.ui.error)
    } else {
        // about the feature as a whole: what each did, or the one selected
        let whole = |s: Side| match state.merge_changed(m, r, s).as_slice() {
            [one] if change_of(q, s) == Change::Changed => one.of(s).to_owned(),
            _ => did(r, change_of(q, s)).text().to_owned(),
        };
        let used = |s: Side| change_of(q, s) == Change::Used;
        match kept {
            Some(s) if used(s) => (String::new(), words::KEPT.text().to_owned(), t.ui.text),
            Some(s) => {
                let label = match state.merge_changed(m, r, s).as_slice() {
                    [one] if change_of(q, s) == Change::Changed => one.label.clone(),
                    _ => String::new(),
                };
                (label, whole(s), t.ui.text_strong)
            }
            None if used(Side::Ours) || used(Side::Theirs) => (
                String::new(),
                words::KEEP_OR_DELETE.text().to_owned(),
                t.ui.warning,
            ),
            None if deleted(Side::Theirs) => (
                String::new(),
                words::one_or_deleted(&whole(Side::Ours)).to_string(),
                t.ui.warning,
            ),
            None => {
                let (one, other) = (whole(Side::Ours), whole(Side::Theirs));
                let said = if other == words::CHANGED.text() {
                    words::one_or_changed(&one)
                } else {
                    words::one_or_other(&one, &other)
                };
                (String::new(), said.to_string(), t.ui.warning)
            }
        }
    };
    // settings only one of them changed can all be kept
    let use_both = open
        && q.both
        && !matches!(q.answer, Some(Answer::Both(_)))
        && (q.units.iter()).any(|u| u.changed_by().is_some() || is_added(u));
    let tone = match (gone || fails, m.before) {
        (true, _) => Tone::Red,
        (_, true) => Tone::Plain,
        _ => Tone::Strong,
    };
    let says = !said.is_empty();
    let out = left_out(m, r, Col::Merged);
    let called = called_in(state, m, r, Col::Merged);
    let [name, end] = line(state, r, called, tone, gone, out, &label, said, col);
    let key = json!({ "key": r.key });
    let head = div()
        .w_full()
        .h(px(if one { ONE } else { HEAD }))
        .px(px(18.))
        .flex()
        .items_center()
        .gap(px(10.))
        .child(name)
        .children(use_both.then(|| {
            let theme = t.clone();
            text_button_of(t, format!("merge-both-{}", r.key))
                .flex_none()
                .h(px(24.))
                .text_size(px(12.5))
                .child(words::USE_BOTH.text())
                .tooltip(move |_, cx| {
                    Tooltip::view(
                        words::KEEPS_WHAT_EACH_BRANCH_CHANGED.text(),
                        None,
                        &theme,
                        cx,
                    )
                })
                .on_click(command(
                    st,
                    "pdm.merge_answer",
                    json!({ "key": r.key, "answer": "both" }),
                ))
        }))
        .children(says.then_some(end));
    let base = ground(t, true);
    let wash = if fails {
        Some(base.mix(t.ui.error, 0.12))
    } else {
        open.then(|| base.mix(t.ui.warning, if current { 0.14 } else { 0.07 }))
    };
    let dots = if q.answered && !m.before {
        let both = settings.iter().any(|s| both_added(q, s));
        let has = |s| both || now.contains(&Some(s));
        from_dots(
            t,
            m,
            r,
            [has(Side::Ours), has(Side::Theirs)],
            cols,
            if one { ONE } else { HEAD },
        )
    } else {
        vec![]
    };
    let why = (r.fails.as_ref())
        .filter(|_| fails)
        .map(|w| w.to_string())
        .filter(|w| !w.is_empty())
        .or_else(|| suppressed_tip(m, r, Col::Merged));
    let theme = t.clone();
    div()
        .id(gpui::SharedString::from(format!("merge-merged-{}", r.key)))
        .relative()
        .size_full()
        .rounded(crate::kit::radius(9.))
        .text_size(px(13.))
        .when_some(wash, |d, w| d.bg(c(w)))
        .when(open && !current, |d| {
            d.on_click(command(st, "pdm.merge_step", key))
        })
        .when_some(why, |d, why| {
            d.tooltip(move |_, cx| Tooltip::view(why.clone(), None, &theme, cx))
        })
        .child(head)
        .children((!one).then(|| {
            div().children(settings.iter().map(|s| {
                div()
                    .h(px(SETTING))
                    .pl(px(42.))
                    .pr(px(18.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(c(t.ui.text_muted))
                            .child(s.label.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .max_w(gpui::relative(0.6))
                            .truncate()
                            .text_color(c(if m.before { t.ui.text } else { colour(s) }))
                            .child(value(s)),
                    )
            }))
        }))
        .children(dots)
        .into_any_element()
}

pub(crate) fn text_button_of(t: &Theme, id: String) -> Stateful<Div> {
    let hover = t.ui.text_strong;
    div()
        .id(gpui::SharedString::from(id))
        .flex()
        .items_center()
        .text_color(c(t.ui.text_muted))
        .cursor_pointer()
        .hover(move |s| s.text_color(c(hover)))
}

/// Over the view once the merge is finished, until a commit has it: what was
/// merged, what is still to put right, and the way back.
pub fn strip(st: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    if state.merging().is_some() {
        return None;
    }
    let doc = state.merge_showing()?;
    let drawing = state.drawing().is_some();
    let part = state.active().filter(|_| !drawing);
    if state.pdm.docs.committing.contains(&doc) {
        return None;
    }
    let (_, branch) = state.merge_waiting(doc)?;
    let t = &state.theme;
    let assembly = part.is_some_and(|d| d.state.assembly.is_some());
    // a script that fails says so once, not its features after it too
    let script = match part.and_then(|d| d.state.algo.as_ref()).map(|a| &a.run) {
        Some(cad_core::algo::Run::Failed { line, message, .. }) => {
            Some(crate::pdm_merge_script::fails_said(*line, message))
        }
        _ => None,
    };
    let failing = match script {
        None if !drawing => state.merge_part_failing(),
        _ => 0,
    };
    let back = state.merge_can_go_back(doc);
    let finished = state.merge_kept(doc);
    let kept = finished.is_some();
    // a conflict left open is as the branch open has it, which nobody chose
    let left = finished.map_or(0, |f| f.left);
    let elsewhere = (failing == 0 && !drawing)
        .then(|| state.merge_part_fails_in())
        .flatten();
    let wrong: Vec<String> = [
        (left > 0).then(|| words::count_conflicts_not_resolved(&left).to_string()),
        script,
        (failing > 0).then(|| {
            if assembly {
                words::count_mates_cannot_be_met(&failing)
            } else {
                words::count_features_do_not_build(&failing)
            }
            .to_string()
        }),
        elsewhere.map(|name| {
            if assembly {
                words::a_mate_cannot_be_met_in(&name)
            } else {
                words::something_does_not_build_in(&name)
            }
            .to_string()
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    let next = wrong.is_empty().then(|| {
        if drawing {
            words::CHECK_THE_DRAWING_THEN_COMMIT
        } else if assembly {
            words::CHECK_THE_ASSEMBLY_THEN_COMMIT
        } else {
            words::CHECK_THE_PART_THEN_COMMIT
        }
        .text()
        .to_owned()
    });
    Some(
        div()
            .h(px(40.))
            .pl(px(14.))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(crate::kit::radius(9.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.border))
            .shadow(crate::kit::float_shadow(t, 6., 18.))
            .text_size(px(13.))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(dot(
                if wrong.is_empty() {
                    t.ui.success
                } else {
                    t.ui.warning
                },
                7.,
            ))
            .child(
                // in a narrow view what follows it gives way first
                div()
                    .flex_none()
                    .max_w(px(240.))
                    .truncate()
                    .text_color(c(t.ui.text_strong))
                    .child(words::merged_name(&branch).to_string()),
            )
            .children(wrong.into_iter().chain(next).enumerate().map(|(i, s)| {
                let (tip, theme) = (s.clone(), t.clone());
                div()
                    .id(("merge-strip", i))
                    .min_w_0()
                    .truncate()
                    .text_color(c(t.ui.text_muted))
                    .child(s)
                    .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
            }))
            .children(kept.then(|| {
                if back {
                    btn(
                        st,
                        t,
                        "merge-back",
                        words::BACK_TO_MERGE.text(),
                        None,
                        Btn::Quiet,
                        "pdm.merge_back",
                        json!({}),
                    )
                    .into_any_element()
                } else {
                    btn_off(
                        t,
                        "merge-back",
                        words::BACK_TO_MERGE.text(),
                        None,
                        words::UNDO_WHAT_YOU_CHANGED_SINCE.text(),
                    )
                    .into_any_element()
                }
            }))
            .into_any_element(),
    )
}

/// The popover's list: the branches that can be merged into `into`.
pub fn choices(
    st: &Entity<AppState>,
    state: &AppState,
    item: ItemId,
    into: BranchId,
) -> AnyElement {
    let t = &state.theme;
    let mut list = div().flex().flex_col().gap(px(2.));
    for ch in state.merge_choices(item, into) {
        let h = &ch.head;
        let off = ch.merged_in.is_some();
        let said = match ch.merged_in {
            Some(n) => words::merged_in_v_number(&n).to_string(),
            None => words::v_number_who(&h.number, &h.who).to_string(),
        };
        let mut row = div()
            .id(gpui::SharedString::from(format!(
                "merge-from-{}",
                h.branch_id.0
            )))
            .h(px(30.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(crate::kit::radius(6.))
            .child(dot(lane(t, h), 8.))
            .child(div().flex_1().min_w_0().truncate().child(mono(
                t,
                h.branch.clone(),
                12.,
                if off { t.ui.text_faint } else { t.ui.text },
            )))
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(said),
            );
        if !off {
            let args: Value = json!({ "item": item, "into": into, "from": h.version });
            row = row
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .on_click(command(st, "pdm.merge", args));
        }
        list = list.child(row);
    }
    // what a click leaves out
    for ch in state.merge_choices(item, into) {
        let h = &ch.head;
        if ch.merged_in.is_none() && state.merge_leaves_out(item, h.branch_id) {
            list = list.child(
                div()
                    .px(px(8.))
                    .pt(px(6.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.warning))
                    .child(words::name_has_uncommitted_changes(&h.branch).to_string()),
            );
        }
    }
    // what the click does besides, where it does
    let mine = state
        .merge_branch(item, into)
        .is_some_and(|b| b.lock.is_none());
    if mine {
        let name = state
            .merge_branch(item, into)
            .map_or("", |b| b.name.as_str());
        list = list.child(
            div()
                .px(px(8.))
                .pt(px(6.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(words::name_will_be_locked_to_you(&name).to_string()),
        );
    }
    list.into_any_element()
}
