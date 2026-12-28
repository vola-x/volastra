//! The rows of what can go in, one look wherever something is brought in from
//! another document (an assembly's Insert Components, a drawing's models and
//! Model View): each open part or assembly with where it stands in the PDM at
//! its right (its branch and version, so the same part open on two branches
//! reads as two things), a file to browse for, and the PDM's library. Each
//! caller says what a click runs and puts the rows where its panel has them.
//! Views only.

use crate::app_state::AppState;
use crate::kit::{c, command, ic};
use crate::targets::Named as _;
use cad_core::ids::DocId;
use cad_words::ui::insert_list as words;
use gpui::{
    AnyElement, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::Value;

/// An open part or assembly a list offers.
pub struct OpenChoice {
    pub doc: DocId,
    pub label: String,
    pub assembly: bool,
    /// Why it cannot go in yet, said at its right in place of where it stands
    /// ("save it first"); its click does nothing then.
    pub refused: Option<&'static str>,
    /// What a click runs.
    pub command: &'static str,
    pub args: Value,
    /// Its id, unique in the window, and its name for the harness.
    pub id: String,
    pub name: String,
    /// An algorithmic part's: how many arguments its script
    /// declares, said beside it under its own icon.
    pub arguments: Option<usize>,
}

fn stop(_: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut gpui::App) {
    cx.stop_propagation();
}

fn row_base(id: String) -> gpui::Stateful<gpui::Div> {
    div()
        .id(gpui::SharedString::from(id))
        .min_h(crate::kit::dense(28.))
        .py(crate::kit::dense(4.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .rounded(crate::kit::radius(6.))
        .text_size(px(12.5))
        .on_mouse_down(MouseButton::Left, stop)
}

/// An open part's or assembly's row: its icon and name, at its right its
/// version in the PDM, under its name its branch (`pdm_where`: the
/// branch on a line of its own, as a branch's name is long and the card
/// narrow), or at its right why it cannot go in.
pub fn open_row(state_entity: &Entity<AppState>, state: &AppState, ch: OpenChoice) -> AnyElement {
    let t = &state.theme;
    let place = ch
        .refused
        .is_none()
        .then(|| state.pdm_where(ch.doc))
        .flatten();
    let mut top = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c(t.ui.text))
                .child(ch.label),
        );
    if let Some(why) = ch.refused {
        top = top.child(
            div()
                .flex_none()
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(why),
        );
    } else if let Some(n) = ch.arguments {
        top = top.child(
            div()
                .flex_none()
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(words::n_arguments(&n).to_string()),
        );
    }
    if let Some(v) = place.as_ref().and_then(|p| p.version.clone()) {
        top = top.child(
            div()
                .flex_none()
                .font_family(crate::assets::MONO)
                .text_size(px(11.))
                .text_color(c(t.ui.text_muted))
                .child(v),
        );
    }
    let branch = place.as_ref().and_then(|p| p.branch.clone()).map(|b| {
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(4.))
            .child(ic("branch", 10., t.ui.text_faint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(crate::assets::MONO)
                    .text_size(px(10.5))
                    .text_color(c(t.ui.text_faint))
                    .child(b),
            )
    });
    let mut row = row_base(ch.id.clone())
        .child(ic(
            if ch.assembly {
                "start-assembly"
            } else if ch.arguments.is_some() {
                "algo-part"
            } else {
                "part"
            },
            14.,
            t.ui.text_muted,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(top)
                .children(branch),
        );
    if ch.refused.is_none() {
        row = row
            .cursor_pointer()
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .on_click(command(state_entity, ch.command, ch.args));
    }
    if let Some(tip) = place.map(|p| p.tip) {
        let theme = t.clone();
        row = row.tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx));
    }
    let name = ch.name;
    row.named(|| name).into_any_element()
}

/// A row that opens somewhere else to find one (a file, the PDM's library):
/// its icon and words, a click running `cmd`.
pub fn action_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    id: String,
    icon: &str,
    words: AnyElement,
    cmd: &'static str,
    args: Value,
    name: String,
) -> AnyElement {
    let t = &state.theme;
    row_base(id)
        .text_color(c(t.ui.text))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic(icon, 14., t.ui.text_muted))
        .child(div().flex_1().min_w_0().truncate().child(words))
        .on_click(command(state_entity, cmd, args))
        .named(|| name)
        .into_any_element()
}

/// Browse… for a file.
pub fn file_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    id: String,
    cmd: &'static str,
    args: Value,
    name: String,
) -> AnyElement {
    action_row(
        state_entity,
        state,
        id,
        "folder",
        words::BROWSE.text().into_any_element(),
        cmd,
        args,
        name,
    )
}

/// Browse the PDM… (its library's dialog), while the PDM is on.
pub fn pdm_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    id: String,
    name: String,
) -> Option<AnyElement> {
    state.pdm.on().then(|| {
        action_row(
            state_entity,
            state,
            id,
            "server",
            state
                .with_key(words::BROWSE_IMBREX.text(), "pdm.insert")
                .into_any_element(),
            "pdm.insert",
            Value::Null,
            name,
        )
    })
}

/// The words a list says when nothing is open to bring in.
pub fn nothing_open(state: &AppState, words: &'static str) -> AnyElement {
    let t = &state.theme;
    div()
        .px(crate::kit::dense(8.))
        .py(crate::kit::dense(6.))
        .text_size(px(12.))
        .text_color(c(t.ui.text_faint))
        .child(words)
        .into_any_element()
}
