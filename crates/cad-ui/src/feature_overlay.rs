//! What a feature tool draws over the view: the handle's dot with its
//! value beside it, and the floating command panel at the bottom
//! (Command Dialog). The arrow itself is a line set in the scene
//! (`viewport_scene`).

use crate::app_state::AppState;
use crate::assets::MONO;
use crate::controls::{Segment, Tone, segmented, switch_row};
use crate::feature_edit::{End, FeatureTool, ToolKind, ToolOption};
use crate::kit::{OverView as _, TextFit as _, Tooltip, c, float_shadow, ic};
use crate::settings::ToolPanel;
use crate::targets::Named as _;
use cad_core::units::{Quantity, Vars};
use cad_protocol::methods::feature::Operation;
use cad_theme::{Rgba, Theme};
use cad_words::ui::feature_overlay as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px,
};

pub(crate) fn stop(_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// One of several (`controls::segmented`), picked through the app.
pub(crate) fn choice<T: Clone + PartialEq + 'static>(
    state: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    segments: Vec<Segment<T>>,
    chosen: &T,
    act: impl Fn(T, &mut AppState) + 'static,
) -> gpui::Div {
    let st = state.clone();
    segmented(
        id,
        t,
        Tone::Accent,
        segments,
        Some(chosen),
        move |v, _, cx| {
            st.update(cx, |s, cx| {
                act(v, s);
                cx.notify();
            });
        },
    )
}

/// A tool option, as the keys set it (`feature.option`).
pub(crate) fn set_option(s: &mut AppState, args: serde_json::Value) {
    s.run("feature.option", args);
}

/// An on/off tool option (`feature.option {key: bool}`) as a switch.
pub(crate) fn option_switch(
    state: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    label: &'static str,
    tip: impl Into<gpui::SharedString>,
    on: bool,
    key: &'static str,
) -> impl IntoElement {
    let st = state.clone();
    switch_row(id, t, label, Some(tip.into()), on, move |v, _, cx| {
        st.update(cx, |s, cx| {
            set_option(s, serde_json::json!({ key: v }));
            cx.notify();
        });
    })
}

/// Merge result: on, what an Extrude or Loft
/// adds merges into the solids it touches; off, it is a new body. Shown
/// only while it adds a solid.
pub(crate) fn merge_switch(
    state: &Entity<AppState>,
    t: &Theme,
    tool: &FeatureTool,
) -> impl IntoElement {
    option_switch(
        state,
        t,
        "tool-merge",
        words::MERGE_RESULT.text(),
        words::MERGES_INTO_THE_SOLIDS_IT_TOUCHES.text(),
        tool.merge,
        "merge",
    )
}

/// A running tool's keys card, bottom right (`keys_card`): each row's
/// words and its key, a command's from the keymap where keys go now, what is no command typed (Click, Drag, Tab, 0–9).
pub(crate) type Keys = Vec<(&'static str, Option<String>)>;

/// A key that is no command, as a keys card names it: Click, Drag, Tab,
/// 0–9.
pub(crate) fn typed(key: &str) -> Option<String> {
    Some(key.to_owned())
}

/// A feature tool's OK and Cancel, the first rows of its keys card, their
/// keys the keymap's.
pub(crate) fn finish_keys(app: &AppState) -> Keys {
    vec![
        (
            cad_words::app::OK.text(),
            Some(crate::command_bar::ok_keys(
                app,
                crate::feature_edit::OK_COMMAND,
            )),
        ),
        (
            cad_words::app::CANCEL.text(),
            app.key_label(crate::feature_edit::CANCEL_COMMAND),
        ),
    ]
}

/// [`finish_keys`], then the tool's own.
pub(crate) fn finish_and(app: &AppState, rest: Keys) -> Keys {
    let mut keys = finish_keys(app);
    keys.extend(rest);
    keys
}

/// A tip naming a key the keymap has here, "Copies across too (D)";
/// the words alone where no key runs it.
pub(crate) fn tip_with_key(tip: &str, key: Option<String>) -> String {
    match key {
        Some(k) => cad_words::app::with_key(&k, &tip).to_string(),
        None => tip.to_owned(),
    }
}

/// Add or Cut (Q / W), and Merge result while it adds a solid: the Operation section of every tool that adds or cuts, each the command its key runs.
/// `auto`: what decides while neither is forced.
pub(crate) fn operation_section(
    state: &Entity<AppState>,
    app: &AppState,
    tool: &FeatureTool,
    t: &Theme,
    auto: Option<&'static str>,
) -> gpui::Div {
    let applied = tool.shown_operation();
    let forced = |op| tool.operation == op;
    let tip = |label: &str, op| {
        format!(
            "{label}{}",
            if forced(op) && auto.is_some() {
                words::AGAIN_TO_LET_IT_DECIDE.text()
            } else {
                ""
            }
        )
    };
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(6.))
        .child(choice(
            state,
            t,
            "op",
            vec![
                Segment::new(Operation::Add, words::ADD.text())
                    .keyed(app.option_key(ToolOption::Add))
                    .tip(tip(words::ADD.text(), Operation::Add)),
                Segment::new(Operation::Cut, words::CUT.text())
                    .keyed(app.option_key(ToolOption::Cut))
                    .tip(tip(words::CUT.text(), Operation::Cut)),
            ],
            &applied,
            |op, s| {
                let option = if op == Operation::Cut {
                    ToolOption::Cut
                } else {
                    ToolOption::Add
                };
                s.run(option.command(), serde_json::Value::Null);
            },
        ))
        .children(
            auto.filter(|_| tool.operation == Operation::Auto)
                .map(|note| {
                    div()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(note)
                }),
        )
        .when(tool.adds_solid(), |d| d.child(merge_switch(state, t, tool)))
}

/// A one-off action in a tool panel (Reverse): a button, not a choice;
/// `key` the keymap's for what it runs, faint after its label and in its
/// tooltip.
pub(crate) fn action_button(
    state: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    label: &'static str,
    key: Option<String>,
    tip: &'static str,
    act: impl Fn(&mut AppState) + 'static,
) -> impl IntoElement {
    let st = state.clone();
    let theme = t.clone();
    let tip_key = key.clone();
    div()
        .id(id)
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(10.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(5.))
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border))
        .text_size(px(12.))
        .text_color(c(t.ui.text))
        .grows_to_text()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(label)
        .children(key.map(|key| {
            div()
                .font_family(MONO)
                .text_size(px(10.))
                .opacity(0.7)
                .child(key)
        }))
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                act(s);
                cx.notify();
            });
        })
        .tooltip(move |_, cx| Tooltip::view(tip, tip_key.clone(), &theme, cx))
        .named(move || format!("button/{label}"))
}

/// The value as the panel and the label show it: what is typed, else the
/// expression it is bound to and what that comes to, else the value.
fn value_text(tool: &FeatureTool) -> String {
    // an extrude's end with no distance of its own says its name
    let named = crate::tool_bind::named_value(tool);
    // on its contract: in its main param's unit, signed where the tool
    // keeps its sign (a plane's offset, the other side)
    let angle = crate::tool_bind::main_is_angle(tool);
    let shown = if crate::tool_bind::signed(tool) {
        tool.value
    } else {
        tool.value.abs()
    };
    let q = if angle {
        Quantity::Angle
    } else {
        Quantity::Length
    };
    let plain = || match tool.end {
        _ if named.is_some() => named.unwrap_or_default().to_owned(),
        _ => tool.units.show(shown, q).to_string(),
    };
    match &tool.entry {
        // (an op's other fields type in their own boxes)
        Some(f) if tool.field == 0 => f.text().to_owned(),
        _ if matches!(tool.kind, ToolKind::Op(_)) => crate::feature_ops_panel::shown(tool, 0),
        _ if tool.bound().is_some() && named.is_none() => crate::value_field::bound_label(
            tool.bound().unwrap_or_default(),
            &plain(),
            tool.value_kind(),
            tool.units,
            &Vars(&tool.variables),
        ),
        _ if named.is_some() => named.unwrap_or_default().into(),
        _ => plain(),
    }
}

/// The main value's row (an extrude's Distance, or Offset): its label and
/// its field, which digits typed anywhere go into, its drag handle's; at
/// the panel's top, or in the section that lists it (an extrude's
/// Direction 1).
pub(crate) fn main_value_row(
    state: &Entity<AppState>,
    tool: &FeatureTool,
    t: &Theme,
    field_label: &'static str,
) -> gpui::Div {
    let wide_name = crate::tool_bind::named_value(tool).is_some() && tool.end != End::ThroughAll;
    crate::expression_view::row(t, field_label, {
        // bound: the expression and what it comes to
        // an end's name needs more than a number (Through All
        // keeps the box it had)
        let wide = tool.bound().is_some() || (wide_name && tool.entry.is_none());
        crate::expression_view::field(
            "tool-value",
            t,
            &tool.variables,
            tool.entry.as_ref().filter(|_| tool.field == 0),
            value_text(tool),
            tool.bound(),
            if wide { 150. } else { 96. },
            true,
            // a press types it, the caret where it lands
            Some(
                crate::field_mouse::ValueCaret::new(state, crate::field_mouse::feature_buf(0))
                    .opens(|s| {
                        s.run("feature.type_value", serde_json::Value::Null);
                    }),
            ),
        )
        // Vary by Configuration, Show Variable, Unlink
        .on_mouse_down(MouseButton::Right, {
            let st = state.clone();
            move |ev, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                st.update(cx, |s, cx| {
                    s.open_field_menu(0, at);
                    cx.notify();
                });
            }
        })
    })
}

/// The dot at the arrow's tip and the value beside it. `hot`: the cursor
/// is on the dot or dragging it.
pub fn handle(
    state: &Entity<AppState>,
    tool: &FeatureTool,
    at: (f64, f64),
    hot: bool,
    t: &Theme,
) -> Vec<AnyElement> {
    let size = if hot { 16.0 } else { 12.0 };
    let (x, y) = (at.0 as f32, at.1 as f32);
    let dot = div()
        .absolute()
        .left(px(x - size / 2.0))
        .top(px(y - size / 2.0))
        .size(px(size))
        .rounded(px(size))
        .bg(c(t.cad.manipulator))
        .border_2()
        .border_color(c(t.cad.viewport_bg_bottom));
    // A press types the value, in the panel's field too, the caret where
    // it lands in it, and a drag selects.
    let label = div()
        .id("tool-value-label")
        .cursor(gpui::CursorStyle::IBeam)
        .flex()
        .items_center()
        .px(crate::kit::dense(6.))
        .py(crate::kit::dense(1.))
        .rounded(crate::kit::radius(5.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(if tool.error.is_some() && tool.entry.is_some() {
            t.ui.error
        } else {
            t.cad.manipulator
        }))
        .font_family(MONO)
        .text_size(px(12.))
        .text_color(c(t.ui.text_strong))
        .grows_to_text();
    // as its field in the panel shows it
    let caret = crate::field_mouse::ValueCaret::new(state, crate::field_mouse::feature_buf(0))
        .in_view()
        .opens(|s| {
            s.run("feature.type_value", serde_json::Value::Null);
        });
    let label = match tool.entry.as_ref().filter(|_| tool.field == 0) {
        Some(f) => caret.on(
            label,
            &f.edit.shown(),
            crate::expression_view::value_unit(t, f, &tool.variables),
            MONO,
            12.,
        ),
        None => {
            let said = value_text(tool);
            let shown =
                crate::expression_view::rest(t, said.clone(), tool.bound(), &tool.variables);
            caret.on_closed(label, &said, shown, MONO, 12.)
        }
    };
    // placed by a box of its own: the field's box is relative, for what
    // finds where its text is
    let label = div()
        .absolute()
        .left(px(x + 14.0))
        .top(px(y - 22.0))
        .child(label);
    vec![dot.into_any_element(), label.into_any_element()]
}

/// One of the tool's other gizmos (`gizmos`): its dot and
/// its value beside it, as the main one's.
pub fn extra_handle(
    index: usize,
    label: String,
    at: (f64, f64),
    hot: bool,
    t: &Theme,
) -> Vec<AnyElement> {
    let size = if hot { 16.0 } else { 12.0 };
    let (x, y) = (at.0 as f32, at.1 as f32);
    let dot = div()
        .absolute()
        .left(px(x - size / 2.0))
        .top(px(y - size / 2.0))
        .size(px(size))
        .rounded(px(size))
        .bg(c(t.cad.manipulator))
        .border_2()
        .border_color(c(t.cad.viewport_bg_bottom));
    let chip = div()
        .id(("tool-handle-label", index))
        .absolute()
        .left(px(x + 14.0))
        .top(px(y - 22.0))
        .px(crate::kit::dense(6.))
        .py(crate::kit::dense(1.))
        .rounded(crate::kit::radius(5.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.cad.manipulator))
        .font_family(MONO)
        .text_size(px(12.))
        .text_color(c(t.ui.text_strong))
        .grows_to_text()
        .child(label);
    vec![dot.into_any_element(), chip.into_any_element()]
}

/// The ends of a limited mate's reach, each with its value, and a dot where the
/// component is, with that; at an end, the end alone, in the warning colour.
pub fn reach_marks(
    r: &crate::mate_reach::Reach,
    place: impl Fn(glam::DVec3) -> Option<(f64, f64)>,
    t: &Theme,
) -> Vec<AnyElement> {
    let chip = |at: (f64, f64), label: &str, edge: Rgba| {
        div()
            .absolute()
            .left(px(at.0 as f32 + 10.0))
            .top(px(at.1 as f32 - 22.0))
            .px(crate::kit::dense(6.))
            .py(crate::kit::dense(1.))
            .rounded(crate::kit::radius(5.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(edge))
            .font_family(MONO)
            .text_size(px(12.))
            .text_color(c(t.ui.text_strong))
            .grows_to_text()
            .child(label.to_owned())
            .into_any_element()
    };
    let mut out = vec![];
    for s in &r.stops {
        let edge = if s.reached { t.ui.warning } else { t.ui.border };
        out.extend(place(s.at).map(|at| chip(at, &s.label, edge)));
    }
    if let Some(at) = place(r.now) {
        let edge = if r.stopped() {
            t.ui.warning
        } else {
            t.ui.accent
        };
        out.push(
            div()
                .absolute()
                .left(px(at.0 as f32 - 5.0))
                .top(px(at.1 as f32 - 5.0))
                .size(px(10.0))
                .rounded(px(10.0))
                .bg(c(edge))
                .into_any_element(),
        );
        if !r.stopped() {
            out.push(chip(at, &r.now_label, edge));
        }
    }
    out
}

/// A pattern's copy, a dot on it while the Instances to Skip box is
/// picked into: filled in the accent
/// (the drag handles' colour is theirs) while it is made, a ring in the
/// error colour once left out; `hot` under the pointer, a click toggling
/// it.
pub fn instance_dot(at: (f64, f64), skipped: bool, hot: bool, t: &Theme) -> AnyElement {
    let size = if hot { 15.0 } else { 11.0 };
    let (x, y) = (at.0 as f32, at.1 as f32);
    let dot = div()
        .absolute()
        .left(px(x - size / 2.0))
        .top(px(y - size / 2.0))
        .size(px(size))
        .rounded(px(size));
    if skipped {
        dot.bg(c(t.cad.viewport_bg_bottom))
            .border_2()
            .border_color(c(t.ui.error))
            .into_any_element()
    } else {
        dot.bg(c(t.ui.accent))
            .border_2()
            .border_color(c(t.cad.viewport_bg_bottom))
            .into_any_element()
    }
}

/// A dot at an end of one of Measure's distances, in the
/// handles' colour: `size` px across, a Point to Point point's larger (and
/// larger again while pointed at or dragged), so it reads as one to drag.
pub fn measure_dot(at: (f64, f64), size: f32, t: &Theme) -> AnyElement {
    let (x, y) = (at.0 as f32, at.1 as f32);
    div()
        .absolute()
        .left(px(x - size / 2.0))
        .top(px(y - size / 2.0))
        .size(px(size))
        .rounded(px(size))
        .bg(c(t.cad.manipulator))
        .border_2()
        .border_color(c(t.cad.viewport_bg_bottom))
        .into_any_element()
}

/// A value beside the pointer while a gizmo's handle is dragged, as the feature handles' label beside their dot.
pub fn value_chip(t: &Theme, text: String, x: f64, y: f64) -> AnyElement {
    div()
        .absolute()
        .left(px(x as f32))
        .top(px(y as f32))
        .px(crate::kit::dense(6.))
        .py(crate::kit::dense(1.))
        .rounded(crate::kit::radius(5.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.cad.manipulator))
        .font_family(MONO)
        .text_size(px(12.))
        .text_color(c(t.ui.text_strong))
        .grows_to_text()
        .child(text)
        .into_any_element()
}

/// The line above the title of a pane opened from a copy: what copied the face, the last first,
/// each a link that finishes this edit as OK would and edits it, then what was copied. A line too
/// long cuts the names in the middle first.
fn copied_line(
    state: &Entity<AppState>,
    app: &AppState,
    tool: &FeatureTool,
    t: &Theme,
) -> Option<gpui::Div> {
    let copied = tool.copied.as_ref()?;
    let d = app.active()?;
    let shrinks = |share: f32| {
        let mut el = div().min_w(px(24.)).flex().items_center();
        el.style().flex_shrink = Some(share);
        el
    };
    let mut line = div()
        .flex_none()
        .h(crate::kit::dense(26.))
        .pt(crate::kit::dense(6.))
        .px(crate::kit::dense(9.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(2.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted));
    for (i, name) in copied.by.iter().enumerate() {
        let label = d.label_of(name);
        let icon = d
            .state
            .objects
            .get(name)
            .map_or("layers", |o| crate::feature_tree::feature_icon(&o.kind));
        let tip = match tool.viewing {
            true => words::closes_this_and_shows_label(&label).to_string(),
            false => words::finishes_this_edit_and_edits_label(&label).to_string(),
        };
        let (object, element) = &copied.face;
        let mut args = serde_json::json!({ "feature": name.to_string() });
        if i > 0 {
            let by: Vec<String> = copied.by[..i].iter().map(ToString::to_string).collect();
            args["copied_by"] = by.into();
            args["copy"] = serde_json::json!({
                "object": object.to_string(),
                "element": element.as_str(),
            });
        }
        let theme = t.clone();
        line = line
            .child(
                shrinks(if i == 0 { 1. } else { 1000. }).child(
                    div()
                        .id(("copied-by", i))
                        .min_w_0()
                        .h(crate::kit::dense(20.))
                        .px(crate::kit::dense(3.))
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(4.))
                        .rounded(crate::kit::radius(4.))
                        .text_color(c(t.ui.accent))
                        .cursor_pointer()
                        .hover(|s| s.bg(c(t.ui.bg_hover)))
                        .child(div().flex_none().child(ic(icon, 12., t.ui.accent)))
                        .child(div().min_w_0().truncate().child(label.clone()))
                        .on_mouse_down(MouseButton::Left, stop)
                        .on_click(crate::kit::command(state, "feature.edit_copier", args))
                        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                        .named(|| format!("copied-by/{label}")),
                ),
            )
            .child(
                div()
                    .flex_none()
                    .child(ic("chevron-right", 10., t.ui.text_muted)),
            );
    }
    let this = tool.editing.clone().unwrap_or_default();
    Some(line.child(shrinks(10.).child(div().min_w_0().truncate().child(this))))
}

/// Go to Sketch: at the view's edge, on the side the sketch is, while
/// none of a sketch whose dimensions show is in view. It stands clear of
/// the tool's panel and keys and the view's own islands.
pub fn go_to_sketch(
    state: &Entity<AppState>,
    app: &AppState,
    doc: &crate::app_state::OpenDocument,
    t: &Theme,
    w: f64,
    h: f64,
) -> Option<AnyElement> {
    let (name, (dx, dy)) = doc.pane_out_of_view(w, h)?;
    let label = words::go_to_name(&doc.label_of(name)).to_string();
    const EDGE: f64 = 14.0;
    const TALL: f64 = 28.0;
    // its ends, arrow and the text, as wide as it comes near enough
    let wide = 40.0 + 6.8 * label.chars().count() as f64;
    // where the way to the sketch leaves the view
    let reach = (w / 2.0 - EDGE - wide / 2.0, h / 2.0 - EDGE - TALL / 2.0);
    let along = |d: f64, reach: f64| match d.abs() < 1e-9 {
        true => f64::MAX,
        false => reach.max(0.0) / d.abs(),
    };
    let (sx, sy) = (along(dx, reach.0), along(dy, reach.1));
    let s = sx.min(sy).min(1e9);
    let icon = match (sx <= sy, dx < 0.0, dy < 0.0) {
        (true, true, _) => "arrow-left",
        (true, false, _) => "arrow-right",
        (false, _, true) => "chevron-up",
        (false, _, false) => "chevron-down",
    };
    let mut x = w / 2.0 + dx * s - wide / 2.0;
    let mut y = h / 2.0 + dy * s - TALL / 2.0;
    // the display's island and the navigator, top right
    if y < 60.0 {
        x = x.min(w - 420.0 - wide);
    }
    if x + wide > w - 130.0 {
        y = y.max(150.0);
    }
    // the panel, bottom left, and its keys, bottom right
    let top = h - EDGE - f64::from(app.tool_panel.get()[3]) - 8.0;
    let panel = f64::from(card_left(app)) + f64::from(f32::from(panel_width(app, ToolPanel::Part)));
    if x < panel + 8.0 && y + TALL > top {
        match icon == "arrow-left" && top - TALL > EDGE {
            true => y = top - TALL,
            false => x = panel + 8.0,
        }
    }
    let keys = h - 24.0 - 25.0 * app.tool_keys_rows.get() as f64;
    if x + wide > w - 250.0 && y + TALL > keys {
        x = w - 250.0 - wide;
    }
    Some(
        div()
            .id("go-to-sketch")
            .absolute()
            .left(px(x.max(EDGE) as f32))
            .top(px(y as f32))
            .h(px(TALL as f32))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(TALL as f32 / 2.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.accent))
            .shadow(float_shadow(t, 4., 14.))
            .text_size(px(12.))
            .text_color(c(t.ui.text_strong))
            .grows_to_text()
            .cursor_pointer()
            .hover(|s| s.bg(c(t.ui.bg_selected)))
            .child(ic(icon, 13., t.ui.accent))
            .child(label)
            .on_mouse_down(MouseButton::Left, stop)
            .on_click(crate::kit::command(
                state,
                "view.go_to_sketch",
                serde_json::json!({ "sketch": name.to_string() }),
            ))
            .named(|| "go-to-sketch".into())
            .into_any_element(),
    )
}

/// The tool's floating panel, bottom left of the view: what it builds, its main value, then
/// sections that fold away; and its keys, bottom right. Returns both.
pub fn panel(
    state: &Entity<AppState>,
    app: &AppState,
    tool: &FeatureTool,
    t: &Theme,
) -> Vec<AnyElement> {
    let import = tool.op.as_ref().and_then(crate::feature_ops::Op::import);
    let icon = tool.icon();
    let why = tool.viewing.then(|| app.locked_why()).flatten();
    let header = div()
        .h(crate::kit::dense(40.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(12.))
        .child(ic(icon, 16., t.ui.text_strong))
        .child(
            div()
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .text_size(px(13.))
                .truncate()
                .child(
                    tool.editing
                        .clone()
                        .unwrap_or_else(|| tool.result_name().into()),
                ),
        )
        // its build runs with the app free: the header
        // says so where it says "editing", the panel not growing and
        // shrinking with every build; an Import's panel says how far its
        // read is already. Nothing it waits for is building: a build still
        // out is of picks since taken away, and is being stopped
        .children(
            match tool.in_flight_or_pending() && !tool.waiting() && import.is_none() {
                true => Some(running_note(
                    state,
                    app,
                    t,
                    tool.panel_word(),
                    tool.building_since(),
                )),
                false => tool.editing.as_ref().map(|_| open_for(t, tool.viewing)),
            },
        );
    // on its contract: its main param's (an extrude's Distance, or Offset)
    let main_param = tool.contract.as_ref().and_then(|on| {
        let o = crate::tool_bind::options_of(tool);
        on.tool.params_now(&o).find(|p| p.main)
    });
    let main = main_param.map(|p| p.label.text());
    // the guide's next click
    let main_ring = main_param.and_then(|p| app.guide_ringed(&crate::show_me::Target::Param(p.id)));
    let field_label = match tool.kind {
        _ if tool.contract.is_some() => main.unwrap_or(""),
        ToolKind::Op(_) => crate::feature_ops::fields(tool)
            .first()
            .map(|f| f.label)
            .unwrap_or(""),
        _ => "",
    };
    // the main value at the top, unless the op shows it with the values it
    // goes with (a move's ΔX with ΔY and ΔZ); on its contract, while it has
    // one (a plane's only offset or at an angle)
    let has_field = tool.has_main()
        && !crate::feature_ops::main_in_sections(tool)
        && (tool.contract.is_none() || main.is_some());
    let field = main_value_row(state, tool, t, field_label).px(crate::kit::dense(12.));
    let field = div()
        .flex_none()
        .child(crate::kit::inert("main", field, why.as_ref(), t));

    // where it is, and how tall it stays while the pointer is on it
    // (`OnContract::panel_held`)
    let measured = {
        let at = app.tool_panel.clone();
        gpui::canvas(
            move |b, _, _| {
                let px = [b.origin.x, b.origin.y, b.size.width, b.size.height];
                at.set(px.map(f32::from));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    };
    let held = tool.contract.as_ref().and_then(|on| on.panel_held);
    let left = state.clone();
    let mut card = div()
        .id("tool-panel")
        .relative()
        .w(panel_width(app, ToolPanel::Part))
        .when_some(held, |d, h| d.min_h(px(h)))
        .flex()
        .flex_col()
        .pb(crate::kit::dense(6.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 20.))
        .on_mouse_down(MouseButton::Left, stop)
        .over_view()
        .on_hover(move |on, _, cx| {
            if !*on {
                left.update(cx, |s, cx| {
                    if s.tool_panel_left() {
                        cx.notify();
                    }
                });
            }
        })
        // the wheel scrolls the panel, not the view under it
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
        .child(measured)
        .children(copied_line(state, app, tool, t))
        .child(header.flex_none())
        // what it makes and does, menus under the title
        .children(crate::tool_panel::chips(state, app, tool, t).map(|d| d.flex_none()))
        .children(has_field.then(|| {
            match main_ring {
                Some(ring) => crate::show_me_view::ringed(field, app, &ring, 6., "ring-main")
                    .w_full()
                    .into_any_element(),
                None => field.into_any_element(),
            }
        }));
    // a field that follows a variable was clicked, typed at or dragged:
    // why nothing happened, and where its value is changed
    if let Some(note) = tool.refused_note().filter(|_| !tool.viewing) {
        let many = app.active().is_some_and(|d| d.many_configurations());
        let varies = tool.refused_varies();
        let mut actions = div()
            .mt(crate::kit::dense(6.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(crate::kit::dense(6.))
            .child(crate::file_views::button(
                state,
                t,
                "tool-show-variable".into(),
                words::SHOW_VARIABLE.text(),
                None,
                true,
                ("variable.show_bound", serde_json::Value::Null),
            ));
        if many && !varies {
            actions = actions.child(crate::file_views::button(
                state,
                t,
                "tool-vary".into(),
                words::VARY_BY_CONFIGURATION.text(),
                None,
                false,
                ("configuration.vary_field", serde_json::Value::Null),
            ));
        }
        actions = actions.child(crate::file_views::button(
            state,
            t,
            "tool-unlink".into(),
            words::UNLINK.text(),
            None,
            false,
            ("variable.unlink_field", serde_json::Value::Null),
        ));
        card = card.child(
            div()
                .flex_none()
                .mx(crate::kit::dense(10.))
                .mt(crate::kit::dense(4.))
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(6.))
                .rounded(crate::kit::radius(6.))
                .bg(c(t.ui.bg_elevated))
                .border_1()
                .border_color(c(t.ui.warning))
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(c(t.ui.text))
                .child(note)
                .child(actions)
                .on_mouse_down(MouseButton::Left, stop),
        );
    }
    if let Some(error) = &tool.error {
        card = card.child(
            div()
                .flex_none()
                .mx(crate::kit::dense(10.))
                .mt(crate::kit::dense(4.))
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(5.))
                .rounded(crate::kit::radius(6.))
                .bg(c(t.ui.error_bg))
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(c(t.ui.error))
                .child(error.to_string())
                // the engine's own words, on request
                .children(tool.error_detail().and_then(|detail| {
                    let open = app.active().is_some_and(|d| d.why_details);
                    crate::feature_tree::engine_details(
                        state,
                        t,
                        "tool-error-details",
                        open,
                        detail,
                    )
                    .map(|d| d.mt(crate::kit::dense(4.)))
                })),
        );
    }
    // what the sketch will make, before the engine says
    if let Some(caution) = tool.caution_now() {
        card = card.child(
            div()
                .flex_none()
                .mx(crate::kit::dense(10.))
                .mt(crate::kit::dense(4.))
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(5.))
                .rounded(crate::kit::radius(6.))
                .bg(c(t.ui.warning_bg))
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(c(t.ui.warning))
                .child(caution.text.render().into_owned()),
        );
    }

    // What follows the header, the value and the error scrolls when there is
    // more than the view's height (a Boundary of many curves): they stay put
    // above it.
    let (body, body_scroll) = crate::controls::scroll_y("feature-panel-body");
    let mut body = body.flex().flex_col().min_h_0();

    // A section: its header folds it away, remembered per tool; a pick
    // box's says what it holds by an icon too, after its title. One that starts folded is remembered opened; its
    // choice is said faint after its title while folded; one with a switch
    // in its header (Direction 2's) is folded while off, a click on its
    // header turning it on.
    let section = |h: crate::tool_panel::Head, body: gpui::Div| {
        let key = h.key;
        let off = matches!(h.switch, Some((_, false)));
        let shut = match tool.sections_open.get(key) {
            Some(open) => !open,
            None => h.folded_first != app.folded.contains(key),
        };
        let folded = !h.open && (off || shut);
        let st = state.clone();
        // turned on by a click on its header, but where it is only looked at
        let switch_on = h.switch.filter(|_| !tool.viewing);
        let mut header = div()
            .id(key)
            .h(crate::kit::dense(30.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(6.))
            .px(crate::kit::dense(10.))
            .text_size(px(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(t.ui.text_muted))
            .hover(|s| s.text_color(c(t.ui.text)))
            .child(ic(
                if folded {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                11.,
                t.ui.text_muted,
            ))
            .child(div().flex_none().child(h.title))
            .children(h.icon.map(|i| ic(i, 13., t.ui.text_muted)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(c(t.ui.text_faint))
                    .truncate()
                    .children(h.summary.filter(|_| folded)),
            )
            .on_mouse_down(MouseButton::Left, stop)
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    match switch_on {
                        Some((id, false)) => set_option(s, serde_json::json!({ id: true })),
                        _ => s.toggle_tool_section(key),
                    }
                    cx.notify();
                });
            });
        if let Some((id, on)) = h.switch {
            let st = state.clone();
            let switch =
                crate::controls::switch(format!("{key}-switch"), t, on, move |v, _, cx| {
                    // the switch alone, not the header's fold under it
                    cx.stop_propagation();
                    st.update(cx, |s, cx| {
                        set_option(s, serde_json::json!({ id: v }));
                        cx.notify();
                    });
                })
                .on_mouse_down(MouseButton::Left, stop);
            header = header.child(crate::kit::inert(id, switch, why.as_ref(), t));
        }
        let header = header.named(|| format!("tool-section/{key}"));
        let mut sec = div()
            .mt(crate::kit::dense(6.))
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(c(t.ui.border))
            .child(header);
        if !folded {
            sec = sec.child(body.px(crate::kit::dense(10.)).pb(crate::kit::dense(4.)));
        }
        sec
    };

    let mut keys: Keys;
    if tool.contract.is_some() {
        // on its contract: the one tool panel, laid out by it, none of a
        // tool's own
        let (sections, k) = crate::tool_panel::sections(state, app, tool, t, &section);
        for s in sections {
            body = body.child(s);
        }
        keys = k;
    } else {
        match tool.kind {
            // Import: its own body, below
            ToolKind::Op(_) if import.is_some() => keys = vec![],
            // every other tool is on the one panel, above
            _ => keys = finish_keys(app),
        }
    }

    // Rolled back to the feature by default; the final part on request,
    // when there is more after it. Show final result, pinned below what
    // scrolls
    let mut last_row = None;
    // (not for a tool that previews itself: nothing after it rebuilds
    // until OK)
    if app.active().is_some_and(|d| d.tool_has_downstream())
        && !crate::feature_ops::previews_itself(tool)
    {
        let st = state.clone();
        let on = tool.final_result;
        let mut row = div()
            .flex_none()
            .mt(crate::kit::dense(6.))
            .pt(crate::kit::dense(6.))
            .px(crate::kit::dense(12.))
            .border_t_1()
            .border_color(c(t.ui.border))
            .flex()
            .flex_col()
            .gap(crate::kit::dense(4.))
            // on or off: a switch, as every other
            .child(switch_row(
                "tool-final",
                t,
                words::SHOW_FINAL_RESULT.text(),
                Some(words::THE_WHOLE_PART_AS_IT_ENDS.text().into()),
                on,
                move |v, _, cx| {
                    st.update(cx, |s, cx| {
                        s.feature_set_final(v);
                        cx.notify();
                    });
                },
            ));
        if let (true, Some(ms)) = (on, tool.slow) {
            row = row.child(
                div()
                    .text_size(px(11.5))
                    .line_height(px(16.))
                    .text_color(c(t.ui.text_muted))
                    .child(words::a_rebuild_takes_ms_ms_while(&ms).to_string()),
            );
        }
        last_row = Some(row);
    }
    match import {
        // its sections stay; the well of bodies takes what is left and
        // scrolls
        Some(op) => {
            let (own, own_keys) = crate::import_panel::body(state, app, op, t);
            card = card.child(own);
            keys = own_keys;
        }
        None => card = card.child(crate::controls::with_thumb(body, body_scroll, false, t)),
    }
    if let Some(row) = last_row {
        card = card.child(row);
    }
    card = card.child(panel_edge(state, app, ToolPanel::Part));
    // as tall as the view lets it, from its foot, clear of the Curves'
    // docks in Freeform
    let panel = div()
        .absolute()
        .left(px(card_left(app)))
        .top(px(card_top(app)))
        .bottom(px(14.))
        .flex()
        .flex_col()
        .justify_end()
        .child(card.max_h_full().region(|| "tool-panel".into()))
        .into_any_element();

    // The keys, bottom right; OK and Cancel click too, OK greyed while
    // there is nothing to keep yet (an Import reading, a tool waiting for its
    // input) or its last build failed, why in
    // its tooltip
    let ok_why = tool.ok_waits().map(|w| w.to_string()).or_else(|| {
        crate::import_panel::ok_waits(tool).then(|| crate::import_panel::OK_WAITS.to_string())
    });
    if tool.viewing {
        keys = view_keys(app);
    }
    app.tool_keys_rows.set(keys.len());
    let keys = keys_card_at(
        state,
        t,
        &keys,
        crate::feature_edit::OK_COMMAND,
        crate::feature_edit::CANCEL_COMMAND,
        ok_why,
        keys_right(app),
    );
    vec![panel, keys]
}

pub(crate) use crate::pick_box::{PickEntry, names_of, pick_box, row_key, waiting_row};

// ------------------------------------------------- the shell, for others

/// A floating tool panel's width now, at the density's scale: as its right edge was dragged, kept in Settings.
pub(crate) fn panel_width(app: &AppState, panel: ToolPanel) -> gpui::Pixels {
    crate::kit::dense(app.settings.tool_panels.get(panel))
}

/// A floating tool panel's right edge: dragged it
/// resizes the panel, a double-click puts its default width back; a line
/// on hover, the accent while dragged, as a pane's edge
/// (`shell::left_pane_edge`). Its parent is the panel, positioned.
pub(crate) fn panel_edge(
    state: &Entity<AppState>,
    app: &AppState,
    panel: ToolPanel,
) -> impl IntoElement {
    let t = &app.theme;
    let on = app.panel_drag.is_some_and(|(p, _, _)| p == panel);
    let down = state.clone();
    let id = gpui::SharedString::from(format!("tool-panel-edge-{}", panel.id()));
    div()
        .id(id.clone())
        .absolute()
        .top(crate::kit::dense(10.))
        .bottom(crate::kit::dense(10.))
        .right(crate::kit::dense(-7.))
        .w(crate::kit::dense(8.))
        .flex()
        .justify_center()
        .cursor(gpui::CursorStyle::ResizeLeftRight)
        .group(id.clone())
        .child(
            div()
                .w(crate::kit::dense(2.))
                .h_full()
                .rounded_full()
                .bg(c(if on {
                    t.ui.accent
                } else {
                    cad_theme::Rgba::default()
                }))
                .group_hover(id, |s| s.bg(c(t.ui.border_strong))),
        )
        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            down.update(cx, |s, cx| {
                if ev.click_count >= 2 {
                    s.run(
                        "window.tool_panel_width",
                        serde_json::json!({
                            "panel": panel.id(),
                            "width": panel.bounds().1,
                            "done": true,
                        }),
                    );
                } else {
                    let w = s.settings.tool_panels.get(panel);
                    s.panel_drag = Some((panel, f32::from(ev.position.x), w));
                }
                cx.notify();
            })
        })
        .named(|| "tool-panel/edge".into())
}

/// What a tool's panel says at the right end of its header while its
/// build or solve is out: nothing holds the app for it, so
/// this is where it shows, "Building…" (a Velar fill's and a mate's
/// "Solving…"), its time from `busy::TIME_AFTER` as the hold's pill says it,
/// and Stop (`AppState::tool_stop_after`).
pub(crate) fn running_note(
    state: &Entity<AppState>,
    app: &AppState,
    t: &Theme,
    word: &str,
    since: Option<std::time::Instant>,
) -> gpui::Div {
    let ran = since.map(|s| s.elapsed());
    let secs = ran.and_then(|r| crate::busy::clock(r).0);
    let stop = ran.is_some_and(|r| r >= app.tool_stop_after());
    let spinner =
        crate::kit::spinner_or_still("tool-running", 12., t.ui.text_muted, app.hold_still());
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(spinner)
        .child(format!("{word}…"))
        .children(secs.map(crate::busy::seconds))
        .children(stop.then(|| {
            crate::file_views::small_button(
                state,
                t,
                "tool-running-stop",
                words::STOP.text(),
                ("task.stop", serde_json::Value::Null),
            )
        }))
}

/// What a panel's header says it was opened for, right of its name: editing
/// what is there, or only looking at it.
fn open_for(t: &Theme, viewing: bool) -> gpui::Div {
    div()
        .flex_none()
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(match viewing {
            true => words::VIEWING.text(),
            false => words::EDITING.text(),
        })
}

/// The keys of a panel only looked at: what closes it.
pub(crate) fn view_keys(app: &AppState) -> Keys {
    vec![(
        cad_words::ui::command_bar::CLOSE.text(),
        app.key_label(crate::feature_edit::CANCEL_COMMAND),
    )]
}

/// A tool panel's card (a part tool's, the Mate's): its header, the tool's
/// icon and name, and "editing" or "viewing" when it reopened something
/// (one shell for the tools of parts and assemblies),
/// or what it says while it runs (`running_note`).
pub(crate) fn tool_card(
    state: &Entity<AppState>,
    app: &AppState,
    icon: &'static str,
    title: String,
    editing: bool,
    running: Option<gpui::Div>,
) -> gpui::Div {
    let t = &app.theme;
    let header = div()
        .h(crate::kit::dense(40.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(12.))
        .child(ic(icon, 16., t.ui.text_strong))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .text_size(px(13.))
                .truncate()
                .child(title),
        )
        .children(running.or_else(|| editing.then(|| open_for(t, app.viewing()))));
    div()
        .relative()
        .w(panel_width(app, ToolPanel::Part))
        .flex()
        .flex_col()
        .pb(crate::kit::dense(6.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 20.))
        .on_mouse_down(MouseButton::Left, stop)
        .over_view()
        // the wheel scrolls the panel, not the view under it
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
        .child(header.flex_none())
        // as wide as its edge was dragged, as a part tool's
        .child(panel_edge(state, app, ToolPanel::Part))
}

/// A note in a tool's card under its header: an error, or a caution in
/// the warning colours.
pub(crate) fn card_note(t: &Theme, text: String, error: bool) -> gpui::Div {
    div()
        .flex_none()
        .mx(crate::kit::dense(10.))
        .mt(crate::kit::dense(4.))
        .px(crate::kit::dense(8.))
        .py(crate::kit::dense(5.))
        .rounded(crate::kit::radius(6.))
        .bg(c(if error {
            t.ui.error_bg
        } else {
            t.ui.warning_bg
        }))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(c(if error { t.ui.error } else { t.ui.warning }))
        .child(text)
}

/// A section of a tool's card: its heading folds it away, remembered by
/// `key`, as a part tool's sections do.
/// A tool card's list that can run to hundreds of rows (a part's bodies, a
/// component's mates): as tall as its rows until the card reaches the
/// view's height, then it shrinks and scrolls, its thumb showing. Its
/// section takes `.min_h_0()` so the card lets it shrink.
pub(crate) fn card_list(
    id: impl Into<gpui::SharedString>,
    t: &Theme,
    list: gpui::Div,
) -> gpui::Div {
    let (pane, scroll) = crate::controls::scroll_y(id);
    div()
        .min_h_0()
        .flex()
        .flex_col()
        .child(crate::controls::with_thumb(
            pane.min_h_0().child(list),
            scroll,
            false,
            t,
        ))
}

pub(crate) fn tool_section(
    state: &Entity<AppState>,
    app: &AppState,
    t: &Theme,
    key: &'static str,
    title: &'static str,
    body: gpui::Div,
) -> gpui::Div {
    tool_section_of(state, app, t, key, title, None, body)
}

/// [`tool_section`], how many its box holds at the right of its heading.
pub(crate) fn tool_section_of(
    state: &Entity<AppState>,
    app: &AppState,
    t: &Theme,
    key: &'static str,
    title: &'static str,
    count: Option<usize>,
    body: gpui::Div,
) -> gpui::Div {
    let end = count.map(|n| {
        div()
            .font_weight(FontWeight::NORMAL)
            .child(n.to_string())
            .into_any_element()
    });
    section_with(state, app, t, key, title, end, None, body)
}

/// [`tool_section`] with a switch in its heading that turns on what it holds
/// (Direction 2, as the one panel's `Section::switch`): `cmd` flips it, a
/// click on the heading too while it is off, when the section is folded.
/// `why`: only looked at, and why it cannot be changed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn tool_section_switched(
    state: &Entity<AppState>,
    app: &AppState,
    t: &Theme,
    key: &'static str,
    title: &'static str,
    (cmd, on): (&'static str, bool),
    why: Option<&gpui::SharedString>,
    body: gpui::Div,
) -> gpui::Div {
    let st = state.clone();
    let switch = crate::controls::switch(format!("{key}-switch"), t, on, move |_, _, cx| {
        // the switch alone, not the heading's fold under it
        cx.stop_propagation();
        st.update(cx, |s, cx| {
            s.run(cmd, serde_json::Value::Null);
            cx.notify();
        });
    })
    .on_mouse_down(MouseButton::Left, stop);
    let end = crate::kit::inert(cmd, switch, why, t).into_any_element();
    let off = (!on).then_some(why.is_none().then_some(cmd));
    section_with(state, app, t, key, title, Some(end), off, body)
}

/// A section: its heading with `end` at its right, folded by a click, and
/// `body`. `off`: what it holds is switched off, so it is folded, and the
/// command a click on it runs to turn it on.
#[allow(clippy::too_many_arguments)]
fn section_with(
    state: &Entity<AppState>,
    app: &AppState,
    t: &Theme,
    key: &'static str,
    title: &'static str,
    end: Option<AnyElement>,
    off: Option<Option<&'static str>>,
    body: gpui::Div,
) -> gpui::Div {
    let folded = off.is_some() || app.folded.contains(key);
    let st = state.clone();
    let mut sec = div()
        .mt(crate::kit::dense(6.))
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(c(t.ui.border))
        .child(
            div()
                // apart from the body's own: a control in it that had the
                // heading's id would never be clicked (`crates/gotchas.md`)
                .id(gpui::SharedString::from(format!("tool-section/{key}")))
                .h(crate::kit::dense(30.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .px(crate::kit::dense(10.))
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_muted))
                .hover(|s| s.text_color(c(t.ui.text)))
                .child(ic(
                    if folded {
                        "chevron-right"
                    } else {
                        "chevron-down"
                    },
                    11.,
                    t.ui.text_muted,
                ))
                .child(title)
                .children(end.map(|end| div().flex_1().flex().justify_end().child(end)))
                .on_mouse_down(MouseButton::Left, stop)
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        match off {
                            Some(None) => {}
                            Some(Some(cmd)) => s.run(cmd, serde_json::Value::Null),
                            None => s.toggle_tool_section(key),
                        }
                        cx.notify();
                    });
                })
                .named(|| format!("tool-section/{key}")),
        );
    if !folded {
        sec = sec.child(body.px(crate::kit::dense(10.)).pb(crate::kit::dense(4.)));
    }
    sec
}

/// How far from the view's left edge a tool's card starts: 14 px, or past
/// the drawing dock where the view shows the Curves' side docks (Freeform),
/// so the card never slides under it; they step aside
/// while a tool's card is up.
pub(crate) fn card_left(app: &AppState) -> f32 {
    if app.active().is_some_and(|d| d.curves_side_docks()) {
        crate::sketch_docks::side_dock_room() + 10.
    } else {
        14.
    }
}

/// How far down from the view's top a card at its left may reach: 14 px,
/// or under Freeform's selection pane where it shows, so a tall card stops
/// below it, or under the banner saying why the document
/// cannot be changed here.
pub(crate) fn card_top(app: &AppState) -> f32 {
    let top = if crate::part_panels::free_select_pane_shows(app) {
        crate::part_panels::free_select_pane_reach() + 10.
    } else {
        14.
    };
    top.max(crate::pdm_doc_views::banner_reach(app))
}

/// How far from the view's right edge a tool's keys stand: 16 px, or past
/// the relations' dock where the view shows the Curves' side docks
/// (Freeform) (`card_left`).
pub(crate) fn keys_right(app: &AppState) -> f32 {
    if app.active().is_some_and(|d| d.curves_side_docks()) {
        crate::sketch_docks::side_dock_room() + 10.
    } else {
        16.
    }
}

/// Where a tool's card goes: bottom left of the view, as tall as the view
/// lets it, from its foot ([`card_top`]).
pub(crate) fn tool_card_at(app: &AppState, card: gpui::Div) -> AnyElement {
    div()
        .absolute()
        .left(px(14.))
        .top(px(card_top(app)))
        .bottom(px(14.))
        .flex()
        .flex_col()
        .justify_end()
        .child(card.max_h_full().region(|| "tool-panel".into()))
        .into_any_element()
}

/// A running tool's keys, bottom right of the view, as a part tool's are;
/// OK and Cancel click too, running `ok` and `cancel`. Each key is the
/// keymap's where keys go now (`AppState::key_label`): a
/// row whose command has none here shows its words alone. OK is greyed
/// while there is nothing to keep, why in its tooltip (`ok_why`).
pub(crate) fn keys_card(
    state: &Entity<AppState>,
    t: &Theme,
    keys: &[(&str, Option<String>)],
    ok: &'static str,
    cancel: &'static str,
    ok_why: Option<String>,
) -> AnyElement {
    keys_card_at(state, t, keys, ok, cancel, ok_why, 16.)
}

/// [`keys_card`] standing `right` px from the view's right edge (clear of
/// a dock there).
pub(crate) fn keys_card_at(
    state: &Entity<AppState>,
    t: &Theme,
    keys: &[(&str, Option<String>)],
    ok: &'static str,
    cancel: &'static str,
    ok_why: Option<String>,
    right: f32,
) -> AnyElement {
    let mut list = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(5.))
        .px(crate::kit::dense(12.))
        .py(crate::kit::dense(10.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated.with_alpha(0.85)))
        .on_mouse_down(MouseButton::Left, stop)
        // a click here does nothing behind it, so nothing behind it lights
        .over_view()
        // the wheel over it leaves the view as it is, as over the tool's
        // card
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation());
    for (label, key) in keys {
        // OK's and Cancel's rows by the one word each is
        let (is_ok, is_cancel) = (
            *label == cad_words::app::OK.text(),
            *label == cad_words::app::CANCEL.text()
                || *label == cad_words::ui::command_bar::CLOSE.text(),
        );
        let faint = ok_why.is_some() && is_ok;
        let mut row = div()
            .id(gpui::SharedString::from(label.to_string()))
            .flex()
            .items_center()
            .justify_end()
            .gap(crate::kit::dense(10.))
            .text_size(px(12.))
            .text_color(c(if faint {
                t.ui.text_faint
            } else {
                t.ui.text_muted
            }))
            .child(label.to_string())
            .children(key.clone().map(|key| {
                div()
                    .min_w(crate::kit::dense(18.))
                    .px(crate::kit::dense(6.))
                    .py(crate::kit::dense(1.))
                    .flex()
                    .justify_center()
                    .rounded(crate::kit::radius(5.))
                    .bg(c(t.ui.bg_selected))
                    .font_family(MONO)
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_strong))
                    .child(key)
            }));
        let cmd = if is_ok {
            Some(ok)
        } else if is_cancel {
            Some(cancel)
        } else {
            None
        };
        if faint {
            // greyed: says why it waits, and does nothing
            let (theme, why, keys) = (t.clone(), ok_why.clone(), key.clone());
            row = row.tooltip(move |_, cx| {
                Tooltip::why(
                    cad_words::app::OK.text(),
                    keys.clone(),
                    why.clone(),
                    &theme,
                    cx,
                )
            });
        } else if let Some(cmd) = cmd {
            let st = state.clone();
            row = row
                .hover(|s| s.text_color(c(t.ui.text)))
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run(cmd, serde_json::Value::Null);
                        cx.notify();
                    });
                });
        }
        let name = format!("keys/{label}");
        list = list.child(row.named(|| name));
    }
    div()
        .absolute()
        .right(px(right))
        .bottom(px(16.))
        .child(list)
        .into_any_element()
}
