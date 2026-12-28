//! The property panel island. It shows what the current mode needs: how to
//! start (blank part), the selected plane, sketch, or faces and edges of a
//! solid, the bodies whose Outliner rows are selected, the
//! plane chooser while picking, the solver while sketching. A measured
//! value (an area, a length, a centre, a mass) is copied by a click on it
//! (`kit::copy_value`).

use crate::app_state::{AppState, Mode};
use crate::assets::MONO;
use crate::kit::{c, command, ic, key_hint};
use cad_core::document::OriginPlane;
use cad_core::units::{Quantity, Units};
use cad_theme::Theme;
use cad_words::Shown;
use cad_words::ui::properties as words;
use gpui::{
    App, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use serde_json::{Value, json};

pub(crate) fn section(t: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(8.))
        .mx(crate::kit::dense(14.))
        .py(crate::kit::dense(12.))
        .border_t_1()
        .border_color(c(t.ui.border))
}

pub(crate) fn heading(t: &Theme, text: impl Into<gpui::SharedString>) -> Div {
    crate::kit::heading(t, text)
}

/// A label and its value, plain (the sketch's counts and kinds).
pub(crate) fn value_row(t: &Theme, label: &str, value: String) -> Div {
    div()
        .flex()
        .items_center()
        .text_size(px(12.))
        .child(
            div()
                .flex_1()
                .text_color(c(t.ui.text_muted))
                .child(label.to_owned()),
        )
        .child(
            div()
                .font_family(MONO)
                .text_color(c(t.ui.text_strong))
                .child(value),
        )
}

/// A label and a measured value; a click on the value copies it, which
/// then says "Copied" for a moment (`kit::copy_value`).
pub(crate) fn copy_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    label: &str,
    value: String,
) -> Div {
    let t = &state.theme;
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .text_size(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(c(t.ui.text_muted))
                .child(label.to_owned()),
        )
        .child(crate::kit::copy_value(
            state_entity,
            state,
            format!("properties:{label}:{value}"),
            value,
            12.,
        ))
}

/// A label and what it says that is no measure (a name, "Measuring…"):
/// as a value row, plain text.
fn text_row(t: &Theme, label: &str, value: String, faint: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .text_size(px(12.))
        .child(
            div()
                .flex_none()
                .text_color(c(t.ui.text_muted))
                .child(label.to_owned()),
        )
        .child(
            div().flex_1().min_w_0().flex().justify_end().child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(c(if faint {
                        t.ui.text_faint
                    } else {
                        t.ui.text_strong
                    }))
                    .child(value),
            ),
        )
}

fn primary_button(
    entity: &Entity<AppState>,
    state: &AppState,
    id: &'static str,
    label: String,
    key: Option<String>,
) -> gpui::AnyElement {
    primary_button_with(entity, state, id, "sketch", label, key)
}

/// A button running the command `id`, greyed with why where the document
/// showing cannot be changed here, as `secondary_button` is.
fn primary_button_with(
    entity: &Entity<AppState>,
    state: &AppState,
    id: &'static str,
    icon: &'static str,
    label: String,
    key: Option<String>,
) -> gpui::AnyElement {
    let t = &state.theme;
    let el = div()
        .id(id)
        .h(crate::kit::dense(32.))
        .flex()
        .items_center()
        .justify_center()
        .gap(crate::kit::dense(8.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.accent))
        .text_color(c(t.ui.accent_fg))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.opacity(0.92))
        .child(ic(icon, 16., t.ui.accent_fg))
        .child(label)
        .children(key.map(|k| div().opacity(0.7).child(key_hint(k, t.ui.accent_fg, 12.))))
        .on_click(command(entity, id, Value::Null));
    crate::kit::inert(id, el, refused(state, id).as_ref(), t)
}

fn secondary_button(
    entity: &Entity<AppState>,
    state: &AppState,
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    key: Option<String>,
) -> gpui::AnyElement {
    let t = &state.theme;
    let el = div()
        .id(id)
        .h(crate::kit::dense(30.))
        .flex()
        .items_center()
        .justify_center()
        .gap(crate::kit::dense(8.))
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(t.ui.border))
        .text_size(px(12.))
        .text_color(c(t.ui.text))
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic(icon, 15., t.ui.text))
        .child(label)
        .children(key.map(|k| key_hint(k, t.ui.text_faint, 12.)))
        .on_click(command(entity, id, Value::Null));
    crate::kit::inert(id, el, refused(state, id).as_ref(), t)
}

/// Why `command` is refused on the document showing, if it is.
fn refused(state: &AppState, command: &str) -> Option<gpui::SharedString> {
    state
        .read_only()
        .refuses(command)
        .map(|why| why.to_string().into())
}

fn plane_list(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let d = state.active();
    let mut list = div().flex().flex_col().gap(crate::kit::dense(2.));
    let planes = d.map(|d| d.all_planes().to_vec()).unwrap_or_default();
    for (i, plane) in planes.into_iter().enumerate() {
        let name = plane.name.clone();
        let hovered = d.is_some_and(|d| d.hover.as_ref() == Some(&name));
        let hover_state = state_entity.clone();
        let hover_name = name.clone();
        let mut row = div()
            .id(("plane-row", i))
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .h(crate::kit::dense(30.))
            .px(crate::kit::dense(8.))
            .rounded(crate::kit::radius(6.))
            .text_size(px(13.))
            .text_color(c(if hovered { t.ui.text_strong } else { t.ui.text }))
            .child(ic(
                "plane",
                16.,
                if hovered { t.ui.text_strong } else { t.ui.text },
            ))
            .child(div().flex_1().child(plane.shown_label().to_owned()))
            .child(
                div()
                    .font_family(MONO)
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_faint))
                    .child(plane.standard.map(OriginPlane::axes).unwrap_or_default()),
            )
            .on_hover(move |on: &bool, _: &mut Window, cx: &mut App| {
                let target = on.then(|| hover_name.clone());
                hover_state.update(cx, |s, cx| {
                    if s.set_hover(target) {
                        cx.notify();
                    }
                });
            })
            .on_click(command(
                state_entity,
                "selection.set",
                json!({ "object": name.to_string() }),
            ));
        if hovered {
            row = row.bg(c(t.ui.bg_hover));
        }
        list = list.child(row);
    }
    list
}

pub fn render(state_entity: &Entity<AppState>, state: &AppState) -> impl IntoElement {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return div()
            .w(gpui::px(state.panel_w.get()))
            .flex_none()
            .bg(c(t.ui.bg_surface))
            .rounded(crate::kit::radius(10.));
    };
    let looks = state.read_only().on();
    let mut body = div().flex().flex_col();
    let (icon, title, sub, foot): (&str, String, String, String);
    match &d.mode {
        // its file on its way from Imbrex, or being read: not a new, empty
        // part to start a sketch in
        _ if d.opening.is_some() => {
            icon = if d.state.is_assembly() {
                "start-assembly"
            } else {
                "part"
            };
            title = d.state.label.clone();
            sub = words::STILL_OPENING.text().into();
            foot = String::new();
        }
        // an assembly's own: its summary, a component, a mate; never a
        // part's words
        _ if d.state.assembly.is_some() => {
            let a = d.state.assembly.as_ref().expect("guarded by the arm");
            let mut p = crate::assembly_edit::props(
                a,
                &d.state.label,
                &d.selection.items,
                d.assembly
                    .as_ref()
                    .map(|v| v.datum_picks.as_slice())
                    .unwrap_or_default(),
                state.mate_tool(),
                d.units,
            );
            // a mate opens to look at
            if looks
                && let Some(a) = p
                    .actions
                    .iter_mut()
                    .find(|a| a.command == "assembly.edit_mate")
            {
                a.icon = "edit";
                a.label = words::VIEW_MATE.text().into();
                p.foot = words::DOUBLE_CLICK_IN_THE_TREE_SHOWS.text().into();
            }
            icon = p.icon;
            title = p.title.clone();
            sub = p.sub.clone();
            foot = match state.mate_tool() {
                // the tray's words, the keymap's keys
                Some(t) if t.viewing => state
                    .key_does("mate.cancel", words::CLOSES_IT.text())
                    .unwrap_or_default(),
                Some(_) => crate::command_bar::finish_words(state, "mate.accept", "mate.cancel"),
                None => p.foot.clone(),
            };
            for section in assembly_sections(state_entity, state, &p) {
                body = body.child(section);
            }
        }
        Mode::Picking {
            replane: Some(sketch),
            ..
        } => {
            icon = "plane";
            title = words::EDIT_SKETCH_PLANE.text().into();
            sub = words::where_sketch_goes(&d.label_of(sketch)).to_string();
            foot = state
                .key_does("selection.clear", words::CANCELS.text())
                .unwrap_or_default();
        }
        Mode::Picking { tool, .. } => {
            icon = "sketch";
            title = words::NEW_SKETCH.text().into();
            sub = match tool {
                Some(tool) => match state.commands.get(tool.command()) {
                    Some(c) => words::then_draw(c.title()).to_string(),
                    None => words::THEN_DRAW_IN_IT.text().into(),
                },
                None => words::CHOOSE_WHERE_IT_LIVES.text().into(),
            };
            foot = state
                .key_does("selection.clear", words::CANCELS.text())
                .unwrap_or_default();
            let hint = d
                .hovered_plane()
                .and_then(|p| d.plane_label(p))
                .unwrap_or(crate::app_state::SKETCH_PLANE.text())
                .to_owned();
            body = body.child(
                section(t)
                    .gap(crate::kit::dense(10.))
                    .child(heading(t, words::SKETCH_PLANE.text()))
                    .child(
                        div()
                            .min_h(crate::kit::dense(34.))
                            .flex()
                            .items_center()
                            .px(crate::kit::dense(10.))
                            .rounded(crate::kit::radius(6.))
                            .bg(c(t.ui.bg_base))
                            .border_1()
                            .border_color(c(t.ui.border_focus))
                            .shadow(vec![
                                gpui::BoxShadow::new(px(0.), px(0.), c(t.ui.accent_bg))
                                    .spread_radius(px(2.)),
                            ])
                            .text_size(px(12.))
                            .text_color(c(if d.hover.is_some() {
                                t.ui.text_strong
                            } else {
                                t.ui.text_faint
                            }))
                            .child(hint),
                    )
                    .child(plane_list(state_entity, state))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .line_height(px(16.))
                            .text_color(c(t.ui.text_muted))
                            .child(words::FLAT_FACES_OF_A_BODY_WORK.text()),
                    ),
            );
        }
        Mode::Sketch(s) => {
            icon = "sketch";
            title = s.label.clone();
            let plane = s
                .plane
                .as_ref()
                .and_then(|p| d.plane_label(p))
                .unwrap_or(words::ITS_PLANE.text());
            match (&d.editor, s.orienting) {
                (Some(e), false) => {
                    let (what, sections, last) =
                        crate::sketch_panel::sections(state_entity, state, e);
                    sub = words::on_plane_what(&plane, &what).to_string();
                    foot = last;
                    for section in sections {
                        body = body.child(section);
                    }
                }
                _ => {
                    sub = words::turning_to_face_plane(&plane).to_string();
                    // the keymap's keys
                    foot = crate::app_state::clauses([
                        state.key_does("sketch.exit", words::EXITS.text()),
                        state
                            .key_label("sketch.cancel")
                            .map(|k| words::k_in_a_tool_ends_it(&k).to_string()),
                    ]);
                }
            }
        }
        // the Curves' solver details in Freeform, as their verdict's click
        // asks: what a sketch open shows of itself
        Mode::Model if d.curves_details && d.curves_docked() && d.editor.is_some() => {
            let e = d.editor.as_ref().expect("guarded by the arm");
            icon = "sketch";
            title = words::CURVES.text().into();
            let (what, sections, _) = crate::sketch_panel::sections(state_entity, state, e);
            sub = words::freeform_what(&what).to_string();
            foot = crate::app_state::clauses([
                state.key_does("edit.undo", words::UNDOES_THE_LAST_STEP.text()),
                state.key_does("sketch.details", words::HIDES_THIS.text()),
            ]);
            for section in sections {
                body = body.child(section);
            }
        }
        Mode::Model if d.feature_tool.is_some() => {
            // The tool's own panel floats over the view; this one says what
            // is being built and leaves the options there.
            let tool = d.feature_tool.as_ref();
            // what it makes, as its panel and the tree show it
            icon = tool
                .map(crate::feature_edit::FeatureTool::icon)
                .unwrap_or("boss");
            title = tool.map(|t| t.result_name()).unwrap_or_default().into();
            sub = match tool.is_some_and(|t| t.viewing) {
                true => words::ONLY_LOOKED_AT.text().into(),
                false => words::PREVIEW.text().into(),
            };
            // the tray's words (decision 2), its keys
            // the keymap's
            foot = match looks {
                true => state
                    .key_does(crate::feature_edit::CANCEL_COMMAND, words::CLOSES_IT.text())
                    .unwrap_or_default(),
                false => crate::command_bar::finish_words(
                    state,
                    crate::feature_edit::OK_COMMAND,
                    crate::feature_edit::CANCEL_COMMAND,
                ),
            };
        }
        // a body's row in the Outliner: the body, not its faces
        Mode::Model if !d.selected_whole_bodies().is_empty() => {
            let picked = body_panel(state_entity, state, d);
            icon = picked.icon;
            title = picked.title;
            sub = picked.sub;
            foot = crate::app_state::clauses([
                Some(words::SHIFT_CLICK_ADDS.text().into()),
                state.key_does("selection.clear", words::CLEARS.text()),
            ]);
            for section in picked.sections {
                body = body.child(section);
            }
        }
        Mode::Model if d.selection.items.iter().any(|i| i.element.is_some()) => {
            let picked = element_panel(state_entity, state);
            icon = picked.icon;
            title = picked.title;
            sub = picked.sub;
            // Measure open: a click adds or takes out, Esc closes it
            // (the pane said Shift-click under it)
            foot = if d.evaluate.panel == Some(crate::evaluate::EvalPanel::Measure) {
                words::CLICK_ADDS_OR_TAKES_OUT_ESC.text().into()
            } else {
                crate::app_state::clauses([
                    Some(words::SHIFT_CLICK_ADDS.text().into()),
                    state.key_does("selection.clear", words::CLEARS.text()),
                ])
            };
            for section in picked.sections {
                body = body.child(section);
            }
        }
        Mode::Model => {
            if let Some(plane) = d.selected_plane().and_then(|p| d.plane_of(p)) {
                icon = "plane";
                title = plane.shown_label().to_owned();
                sub = match plane.standard {
                    Some(which) => words::reference_plane_axes(&which.axes()).to_string(),
                    None => words::REFERENCE_PLANE.text().into(),
                };
                foot = state
                    .key_does("selection.clear", words::CLEARS_THE_SELECTION.text())
                    .unwrap_or_default();
                // Freeform has no sketch to make on it
                let free = d.is_free();
                body = body
                    .child(
                        section(t)
                            .children((!free).then(|| {
                                primary_button(
                                    state_entity,
                                    state,
                                    "sketch.new",
                                    words::sketch_on_label(&plane.shown_label()).to_string(),
                                    state.key_label("sketch.new"),
                                )
                            }))
                            .child(
                                div()
                                    .id("normal-to")
                                    .h(crate::kit::dense(30.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(crate::kit::dense(8.))
                                    .rounded(crate::kit::radius(8.))
                                    .border_1()
                                    .border_color(c(t.ui.border))
                                    .text_size(px(12.))
                                    .text_color(c(t.ui.text))
                                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                                    .child(ic("normal", 15., t.ui.text))
                                    .child(words::NORMAL_TO.text())
                                    .children(
                                        state
                                            .key_label("view.normal_to")
                                            .map(|k| key_hint(k, t.ui.text_faint, 12.)),
                                    )
                                    .on_click(command(state_entity, "view.normal_to", Value::Null)),
                            ),
                    )
                    .child(
                        section(t)
                            .child(heading(t, words::PLANE.text()))
                            .child(copy_row(
                                state_entity,
                                state,
                                words::NORMAL.text(),
                                plane.normal_label(),
                            ))
                            .child(copy_row(
                                state_entity,
                                state,
                                words::THROUGH.text(),
                                plane.through_label(),
                            )),
                    );
            } else if let Some(feature) = selected_feature(d) {
                let kind = d
                    .state
                    .objects
                    .get(&feature)
                    .map(|o| o.kind.display_name().to_owned())
                    .unwrap_or_default();
                // the feature's own, as its row in the tree
                icon = d
                    .state
                    .objects
                    .get(&feature)
                    .map(|o| crate::feature_tree::feature_icon(&o.kind))
                    .unwrap_or("boss");
                title = d
                    .state
                    .objects
                    .get(&feature)
                    .map(|o| o.label.clone())
                    .unwrap_or_default();
                let rolled = d.rolled_back(&feature);
                sub = if rolled {
                    words::kind_rolled_back(&kind).to_string()
                } else {
                    kind
                };
                foot = match looks {
                    true => words::DOUBLE_CLICK_IN_THE_TREE_SHOWS.text().into(),
                    false => words::DOUBLE_CLICK_IN_THE_TREE_ALSO.text().into(),
                };
                let mut actions = section(t);
                let why = refused(state, "feature.rollback_to");
                if !rolled {
                    actions = actions.child(primary_button_with(
                        state_entity,
                        state,
                        "feature.edit",
                        "edit",
                        match looks {
                            true => words::VIEW_FEATURE.text().into(),
                            false => words::EDIT_FEATURE.text().into(),
                        },
                        state.key_label("feature.edit"),
                    ));
                }
                actions = actions.child(crate::kit::inert(
                    "roll-back",
                    div()
                        .id("roll-back")
                        .h(crate::kit::dense(30.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(crate::kit::dense(8.))
                        .rounded(crate::kit::radius(8.))
                        .border_1()
                        .border_color(c(t.ui.border))
                        .text_size(px(12.))
                        .text_color(c(t.ui.text))
                        .hover(|s| s.bg(c(t.ui.bg_hover)))
                        // the words and meanings of the menus'
                        .child(if rolled {
                            words::ROLL_FORWARD.text()
                        } else {
                            words::ROLL_BACK.text()
                        })
                        .on_click(command(
                            state_entity,
                            "feature.rollback_to",
                            json!({ "count": d
                            .state
                            .part
                            .as_ref()
                            .and_then(|b| b.features.iter().position(|f| f.name == feature))
                            .map(|i| if rolled { i + 1 } else { i })
                            .unwrap_or(0) }),
                        )),
                    why.as_ref(),
                    t,
                ));
                body = body.child(actions);
            } else if let Some(sketch) = d.selected_sketch() {
                icon = "sketch";
                title = d
                    .state
                    .objects
                    .get(sketch)
                    .map(|o| o.label.clone())
                    .unwrap_or_default();
                sub = match d
                    .sketch_plane(sketch)
                    .and_then(|p| d.plane_label(&p).map(str::to_owned))
                {
                    Some(p) => words::sketch_on_p(&p).to_string(),
                    None => words::SKETCH.text().into(),
                };
                // the Curves in Freeform are never opened
                if d.is_free() {
                    foot = words::THE_CURVES_HOLD_THE_PARTS_CURVES.text().into();
                } else {
                    foot = match looks {
                        true => words::DOUBLE_CLICK_IN_THE_TREE_SHOWS.text().into(),
                        false => words::DOUBLE_CLICK_IN_THE_TREE_ALSO.text().into(),
                    };
                    body = body.child(section(t).child(primary_button(
                        state_entity,
                        state,
                        "sketch.edit",
                        match looks {
                            true => words::VIEW_SKETCH.text().into(),
                            false => words::EDIT_SKETCH.text().into(),
                        },
                        state.key_label("sketch.new"),
                    )));
                }
            } else if d.is_free() {
                // Freeform: bodies and curves, no sketch to start
                icon = "part";
                title = d.state.label.clone();
                let bodies = d.state.part.as_ref().map_or(0, |p| p.bodies.len());
                sub = words::part_freeform_bodies(bodies).to_string();
                foot = words::EACH_TOOL_KEEPS_WHAT_IT_MAKES.text().into();
            } else {
                icon = "part";
                title = d.state.label.clone();
                let features: Vec<_> = d.state.part.iter().flat_map(|b| &b.features).collect();
                let sketches = features.iter().filter(|f| f.kind.is_sketch()).count();
                let solids = features.len() - sketches;
                sub = match (solids, sketches) {
                    (0, 0) => words::NEW_PART_EMPTY.text().into(),
                    (0, s) => words::part_sketches(s).to_string(),
                    (f, _) => words::part_features(f).to_string(),
                };
                foot = if looks {
                    String::new()
                } else if solids == 0 {
                    words::READY_TO_SKETCH_NO_SETUP_NEEDED.text().into()
                } else {
                    // the keymap's key
                    match state.key_label("feature.extrude") {
                        Some(k) => words::select_a_sketch_and_press_k(&k).to_string(),
                        None => words::SELECT_A_SKETCH_AND_EXTRUDE_IT.text().into(),
                    }
                };
                // where it cannot be changed here there is no sketch to start
                if !looks {
                    body = body.child(
                        section(t)
                            .gap(crate::kit::dense(10.))
                            .child(heading(
                                t,
                                if features.is_empty() {
                                    words::START_WITH_A_SKETCH.text()
                                } else {
                                    words::NEW_SKETCH_2.text()
                                },
                            ))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .line_height(px(18.))
                                    .text_color(c(t.ui.text))
                                    .child(match state.key_label("sketch.new") {
                                        Some(k) => {
                                            words::pick_a_plane_then_sketch_or(&k).to_string()
                                        }
                                        None => words::PICK_A_PLANE_THEN_SKETCH_OR_2.text().into(),
                                    }),
                            )
                            .child(plane_list(state_entity, state))
                            .child(primary_button(
                                state_entity,
                                state,
                                "sketch.new",
                                words::NEW_SKETCH.text().into(),
                                state.key_label("sketch.new"),
                            )),
                    );
                }
            }
        }
    }

    div()
        .w(gpui::px(state.panel_w.get()))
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
                .gap(crate::kit::dense(10.))
                .pt(crate::kit::dense(12.))
                .pb(crate::kit::dense(8.))
                .px(crate::kit::dense(14.))
                .child(
                    div()
                        .size(crate::kit::dense(32.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(crate::kit::radius(8.))
                        .bg(c(t.ui.bg_selected))
                        .child(ic(icon, 18., t.ui.text_strong)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(t.ui.text_muted))
                                .truncate()
                                .child(sub),
                        ),
                ),
        )
        .child({
            let (pane, scroll) = crate::controls::scroll_y("panel-body");
            crate::controls::with_thumb(pane.flex_1().min_h_0().child(body), scroll, true, t)
        })
        .child(
            div()
                .flex_none()
                .px(crate::kit::dense(14.))
                .py(crate::kit::dense(10.))
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(foot),
        )
}

/// An assembly's right pane under its header: the
/// buttons of `p` (the first primary, each with its key from the
/// keymap), then its sections of rows.
fn assembly_sections(
    state_entity: &Entity<AppState>,
    state: &AppState,
    p: &crate::assembly_edit::Props,
) -> Vec<Div> {
    let t = &state.theme;
    let mut out = Vec::new();
    if !p.actions.is_empty() {
        let mut actions = section(t);
        for (i, a) in p.actions.iter().enumerate() {
            let primary = i == 0;
            let key = state.key_label(a.command);
            let mut el = div()
                .id(("asm-action", i))
                .h(crate::kit::dense(if primary { 32. } else { 30. }))
                .flex()
                .items_center()
                .justify_center()
                .gap(crate::kit::dense(8.))
                .rounded(crate::kit::radius(8.))
                .text_size(px(if primary { 13. } else { 12. }));
            el = if primary {
                el.bg(c(t.ui.accent))
                    .text_color(c(t.ui.accent_fg))
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|s| s.opacity(0.92))
                    .child(ic(a.icon, 16., t.ui.accent_fg))
                    .child(a.label.clone())
                    .children(
                        key.map(|k| div().opacity(0.7).child(key_hint(k, t.ui.accent_fg, 12.))),
                    )
            } else {
                el.border_1()
                    .border_color(c(t.ui.border))
                    .text_color(c(t.ui.text))
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .child(ic(a.icon, 15., t.ui.text))
                    .child(a.label.clone())
                    .children(key.map(|k| key_hint(k, t.ui.text_faint, 12.)))
            };
            let el = el.on_click(command(state_entity, a.command, a.args.clone()));
            let why = refused(state, a.command);
            actions = actions.child(crate::kit::inert(
                format!("asm-action-{i}"),
                el,
                why.as_ref(),
                t,
            ));
        }
        out.push(actions);
    }
    for (n, (head, rows)) in p.sections.iter().enumerate() {
        let mut s = section(t).child(heading(t, head.clone()));
        let last = n + 1 == p.sections.len();
        for (i, (label, value)) in rows.iter().enumerate() {
            let mate = p.mates.get(i).filter(|_| last);
            s = s.child(
                div()
                    .id(("asm-row", n * 1000 + i))
                    .when_some(mate, |el, mate| {
                        el.mx(crate::kit::dense(-6.))
                            .px(crate::kit::dense(6.))
                            .rounded(crate::kit::radius(5.))
                            .hover(|s| s.bg(c(t.ui.bg_hover)))
                            .on_hover(crate::assembly_panels::hover(state_entity, mate))
                            .on_click(command(
                                state_entity,
                                "selection.set",
                                json!({ "object": mate.to_string() }),
                            ))
                    })
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(10.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .flex_none()
                            .text_color(c(t.ui.text_muted))
                            .child(label.clone()),
                    )
                    .child(
                        div().flex_1().min_w_0().flex().justify_end().child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(c(t.ui.text_strong))
                                .child(value.clone()),
                        ),
                    ),
            );
        }
        out.push(s);
    }
    out
}

/// The panel for picked faces, edges and vertices of a solid: what they are, in the UI's words and never the
/// engine's names, what made them, their size, and what to do next.
struct ElementPanel {
    icon: &'static str,
    title: String,
    sub: String,
    sections: Vec<Div>,
}

fn element_panel(state_entity: &Entity<AppState>, state: &AppState) -> ElementPanel {
    use cad_core::ids::ElementKind;
    use cad_protocol::methods::shape::Form;

    let t = &state.theme;
    let Some(d) = state.active() else {
        return ElementPanel {
            icon: "part",
            title: String::new(),
            sub: String::new(),
            sections: Vec::new(),
        };
    };
    let picked: Vec<_> = d
        .selection
        .items
        .iter()
        .filter_map(|i| Some((&i.object, i.element.as_ref()?)))
        .collect();
    let names: Vec<_> = picked.iter().map(|(_, e)| *e).collect();
    let label_of = |name: &cad_core::ids::ObjectName| {
        d.state
            .objects
            .get(name)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| name.to_string())
    };
    // Regions of a sketch: found here, not by the engine.
    let regions: Vec<usize> = names
        .iter()
        .filter_map(|e| crate::app_state::region_index(e))
        .collect();
    if !regions.is_empty() && regions.len() == names.len() {
        let sketch = picked[0].0;
        let mut sections = vec![section(t).child(primary_button_with(
            state_entity,
            state,
            "feature.extrude",
            "boss",
            words::EXTRUDE.text().into(),
            state.key_label("feature.extrude"),
        ))];
        if let Some(found) = d.regions.get(sketch) {
            let area: f64 = regions.iter().map(|&r| found.area(r)).sum();
            let holes = found.open_holes(&regions);
            let mut geo = section(t)
                .child(heading(t, words::REGION.text()))
                .child(copy_row(
                    state_entity,
                    state,
                    words::AREA.text(),
                    d.units.show(area, Quantity::Area).to_string(),
                ));
            if holes > 0 {
                geo = geo.child(copy_row(
                    state_entity,
                    state,
                    words::HOLES.text(),
                    holes.to_string(),
                ));
            }
            sections.push(geo);
        }
        return ElementPanel {
            icon: "sketch",
            title: crate::app_state::pick_noun(&names),
            sub: words::of_sketch(&label_of(sketch)).to_string(),
            sections,
        };
    }
    let kinds: Vec<ElementKind> = names
        .iter()
        .filter_map(|e| e.parse())
        .map(|(k, _)| k)
        .collect();
    let infos: Vec<_> = picked
        .iter()
        .filter_map(|(o, e)| d.element_info.get(&((*o).clone(), (*e).clone())))
        .collect();
    let label = |name: &cad_core::ids::ObjectName| {
        d.state
            .objects
            .get(name)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| name.to_string())
    };
    let form_name = |f: Form| match f {
        Form::Plane => words::PLANE.text(),
        Form::Cylinder => words::CYLINDER.text(),
        Form::Cone => words::CONE.text(),
        Form::Sphere => words::SPHERE.text(),
        Form::Torus => words::TORUS.text(),
        Form::Line => words::LINE.text(),
        Form::Arc => words::ARC.text(),
        Form::Circle => words::CIRCLE.text(),
        Form::Ellipse => words::ELLIPSE.text(),
        Form::Point => words::POINT.text(),
        Form::Freeform => words::FREEFORM.text(),
    };
    let mm = |v: f64| d.units.show(v, Quantity::Length);
    let area = |v: f64| d.units.show(v, Quantity::Area);
    let mut sections = Vec::new();

    let icon = match kinds.first() {
        _ if kinds.iter().any(|k| Some(k) != kinds.first()) => "part",
        Some(ElementKind::Face) => "plane",
        Some(ElementKind::Edge) => "line",
        Some(ElementKind::Vertex) => "point",
        None => "part",
    };
    let title = crate::app_state::pick_noun(&names);
    let complete = infos.len() == picked.len();
    let sub = match (picked.len(), infos.first()) {
        (1, Some(info)) => match &info.made_by {
            Some(by) => cad_words::app::clauses(&form_name(info.form), &label(by)).to_string(),
            None => form_name(info.form).into(),
        },
        // The part, not the engine's body inside it.
        (1, None) | (_, None) if !state.kernel_solids => {
            words::of_label(&d.state.label).to_string()
        }
        (1, None) => words::MEASURING.text().into(),
        _ => words::of_label(&d.state.label).to_string(),
    };

    // What to do with it: in Freeform no sketch to make on a face
    let free = d.is_free();
    let flat_face =
        kinds == [ElementKind::Face] && infos.first().is_none_or(|i| i.form == Form::Plane);
    if flat_face {
        sections.push(
            section(t)
                .child(primary_button_with(
                    state_entity,
                    state,
                    "feature.extrude",
                    "boss",
                    words::EXTRUDE.text().into(),
                    state.key_label("feature.extrude"),
                ))
                .children((!free).then(|| {
                    secondary_button(
                        state_entity,
                        state,
                        "sketch.new",
                        "sketch",
                        words::SKETCH_ON_FACE.text(),
                        state.key_label("sketch.new"),
                    )
                })),
        );
    } else if !kinds.is_empty() && kinds.iter().all(|k| *k == ElementKind::Edge) {
        sections.push(section(t).child(primary_button_with(
            state_entity,
            state,
            "feature.fillet",
            "fillet",
            words::fillet_count_edges(&kinds.len()).to_string(),
            state.key_label("feature.fillet"),
        )));
    }

    // What it is.
    let direction = |v: [f64; 3]| {
        let axes = [("X", 0), ("Y", 1), ("Z", 2)];
        for (name, i) in axes {
            let others = (0..3).filter(|j| *j != i).all(|j| v[j].abs() < 1e-9);
            if others && v[i].abs() > 1e-9 {
                return format!("{}{name}", if v[i] > 0.0 { "+" } else { "\u{2212}" });
            }
        }
        Shown::list([
            Units::MM.number(v[0], Quantity::Number),
            Units::MM.number(v[1], Quantity::Number),
            Units::MM.number(v[2], Quantity::Number),
        ])
        .to_string()
    };
    let point = |p: [f64; 3]| point(p, d.units);
    if let [info] = infos.as_slice() {
        let mut geo = section(t)
            .child(heading(t, words::GEOMETRY.text()))
            .child(text_row(
                t,
                words::TYPE.text(),
                form_name(info.form).into(),
                false,
            ));
        if let Some(a) = info.area {
            geo = geo.child(copy_row(
                state_entity,
                state,
                words::AREA.text(),
                area(a).to_string(),
            ));
        }
        if let Some(l) = info.length {
            geo = geo.child(copy_row(
                state_entity,
                state,
                words::LENGTH.text(),
                mm(l).to_string(),
            ));
        }
        if let Some(r) = info.radius {
            geo = geo.child(copy_row(
                state_entity,
                state,
                words::RADIUS.text(),
                mm(r).to_string(),
            ));
        }
        if let Some(v) = info.direction {
            let (what, text) = match info.form {
                Form::Plane => (words::NORMAL.text(), direction(v)),
                // Which way a line runs is the engine's choice: no sign.
                Form::Line => (
                    words::ALONG.text(),
                    direction(v)
                        .trim_start_matches(['+', '\u{2212}'])
                        .to_owned(),
                ),
                _ => (words::AXIS.text(), direction(v)),
            };
            geo = geo.child(copy_row(state_entity, state, what, text));
        }
        if let Some(p) = info.position {
            let what = match info.form {
                Form::Point => words::POSITION.text(),
                Form::Line => words::MIDPOINT.text(),
                Form::Arc | Form::Circle => words::CENTRE.text(),
                // the engine's is on its axis, off a part of one
                Form::Cylinder => words::POINT_ON_AXIS.text(),
                _ => words::CENTRE_OF_AREA.text(),
            };
            geo = geo.child(copy_row(state_entity, state, what, point(p)));
        }
        if let Some(by) = &info.made_by {
            geo = geo.child(text_row(t, words::MADE_BY.text(), label(by), false));
        }
        sections.push(geo);
        // a face of the part: its body, material and finish, and where each
        // comes from
        if let ([(object, face)], Some(part)) = (&picked[..], d.state.part.as_ref())
            && *object == &part.name
            && kinds == [ElementKind::Face]
            && let Some(b) = d.body_of_face(object, face).and_then(|b| d.body_by_name(b))
        {
            let (finish, source) = crate::app_state::face_finishes::face_finish_source(d, face);
            let with = |what: String, source: Option<&str>| match source {
                Some(s) => cad_words::app::clauses(&what, &s).to_string(),
                None => what,
            };
            // by name
            let material = b
                .material
                .as_deref()
                .map(|m| d.look_name(cad_core::materials::LookKind::Material, m))
                .unwrap_or_else(|| words::NONE.text().into());
            let material_from =
                crate::part_state::material_from_part(d, b).then_some(words::THE_PARTS.text());
            sections.push(
                section(t)
                    .child(heading(t, words::LOOKS.text()))
                    .child(text_row(t, words::BODY.text(), b.label.clone(), false))
                    .child(text_row(
                        t,
                        words::MATERIAL.text(),
                        with(material, material_from),
                        b.material.is_none(),
                    ))
                    .child(text_row(
                        t,
                        words::FINISH.text(),
                        with(
                            finish.map_or_else(
                                || words::RAW.text().to_owned(),
                                |f| d.look_name(cad_core::materials::LookKind::Finish, f),
                            ),
                            source,
                        ),
                        finish.is_none(),
                    )),
            );
        }
    } else if picked.len() > 1 && complete {
        let mut total = section(t).child(heading(t, words::SELECTION.text()));
        let lengths: Vec<f64> = infos.iter().filter_map(|i| i.length).collect();
        let areas: Vec<f64> = infos.iter().filter_map(|i| i.area).collect();
        if !lengths.is_empty() {
            total = total.child(copy_row(
                state_entity,
                state,
                words::TOTAL_LENGTH.text(),
                mm(lengths.iter().sum()).to_string(),
            ));
        }
        if !areas.is_empty() {
            total = total.child(copy_row(
                state_entity,
                state,
                words::TOTAL_AREA.text(),
                area(areas.iter().sum()).to_string(),
            ));
        }
        for info in &infos {
            let size = info
                .length
                .map(mm)
                .or(info.area.map(area))
                .unwrap_or_default();
            total = total.child(copy_row(
                state_entity,
                state,
                form_name(info.form),
                size.to_string(),
            ));
        }
        sections.push(total);
    }
    ElementPanel {
        icon,
        title,
        sub,
        sections,
    }
}

/// The bodies whose Outliner rows are selected: one
/// body's name, kind, material and finish, size and mass; several bodies' together. The size and mass are the
/// engine's mass properties (asked as the pane shows them,
/// `AppState::ask_body_mass`) weighed by each body's material, as Mass
/// Properties weighs them.
fn body_panel(
    state_entity: &Entity<AppState>,
    state: &AppState,
    d: &crate::app_state::OpenDocument,
) -> ElementPanel {
    use cad_core::document::BodyKind;
    use cad_core::materials::LookKind;
    let t = &state.theme;
    let bodies = d.selected_whole_bodies();
    let lib = d.library();
    let mass = d.evaluate.mass.as_ref().map(|r| {
        let of = cad_protocol::evaluate::MassPropertiesResult {
            bodies: r
                .bodies
                .iter()
                .filter(|m| bodies.iter().any(|b| b.name == m.body))
                .cloned()
                .collect(),
            ..Default::default()
        };
        crate::evaluate::part_mass(d, &of, &lib)
    });
    let faces: usize = bodies
        .iter()
        .map(|b| d.faces_of_body(&b.name).count())
        .sum();
    let solids = bodies.iter().filter(|b| b.kind == BodyKind::Solid).count();
    // a name the library has, or says it lacks it
    let named = |kind: LookKind, name: Option<&String>, none: &str| match name {
        Some(n) if lib.has(kind, n) => lib.name_of(kind, n).unwrap_or(n).to_owned(),
        Some(n) => words::n_not_in_the_library(&n).to_string(),
        None => none.to_owned(),
    };
    let mut sections = vec![];

    // what it is made of
    let mut made = section(t).child(heading(t, words::MATERIAL.text()));
    match bodies.as_slice() {
        [b] => {
            // where each comes from
            let from = |what: String, source: Option<&str>| match source {
                Some(s) => cad_words::app::clauses(&what, &s).to_string(),
                None => what,
            };
            let material_from =
                crate::part_state::material_from_part(d, b).then_some(words::THE_PARTS.text());
            let finish_from = crate::app_state::face_finishes::body_finish_source(d, b)
                .filter(|s| *s == cad_words::ui::app_face_finishes::THE_PARTS.text());
            made = made
                .child(text_row(
                    t,
                    words::MATERIAL.text(),
                    from(
                        named(LookKind::Material, b.material.as_ref(), words::NONE.text()),
                        material_from,
                    ),
                    b.material.is_none(),
                ))
                .child(text_row(
                    t,
                    words::FINISH.text(),
                    from(
                        named(
                            LookKind::Finish,
                            d.finish_of(b).map(str::to_owned).as_ref(),
                            words::RAW.text(),
                        ),
                        finish_from,
                    ),
                    d.finish_of(b).is_none(),
                ));
            if let Some(bulk) = b.material.as_deref().and_then(|n| lib.material(n)?.bulk()) {
                made = made.child(copy_row(
                    state_entity,
                    state,
                    words::DENSITY.text(),
                    d.units
                        .show(bulk, cad_core::units::Quantity::Density)
                        .to_string(),
                ));
            }
        }
        many => {
            let mut names: Vec<String> = vec![];
            for b in many {
                let n = named(LookKind::Material, b.material.as_ref(), words::NONE.text());
                if !names.contains(&n) {
                    names.push(n);
                }
            }
            made = made.child(text_row(
                t,
                words::MATERIALS.text(),
                names.join(cad_words::app::LIST_SEPARATOR.text()),
                false,
            ));
        }
    }
    sections.push(made);

    // how big it is and what it weighs
    let mut size = section(t).child(heading(t, words::GEOMETRY.text()));
    let mut weight = section(t).child(heading(t, words::MASS.text()));
    match &mass {
        Some(m) => {
            if solids > 0 {
                size = size.child(copy_row(
                    state_entity,
                    state,
                    words::VOLUME.text(),
                    d.units.show(m.volume, Quantity::Volume).to_string(),
                ));
            }
            size = size.child(copy_row(
                state_entity,
                state,
                words::SURFACE_AREA.text(),
                d.units.show(m.area, Quantity::Area).to_string(),
            ));
            let typed = m.bodies.iter().any(|b| b.mass_typed());
            weight = match (m.mass > 0.0, solids) {
                (true, _) => weight.child(copy_row(
                    state_entity,
                    state,
                    if typed {
                        words::MASS_TYPED.text()
                    } else {
                        words::MASS.text()
                    },
                    d.units.show(m.mass, Quantity::Mass).to_string(),
                )),
                (false, 0) => weight.child(text_row(
                    t,
                    words::MASS.text(),
                    words::NONE.text().into(),
                    true,
                )),
                (false, _) => weight.child(text_row(
                    t,
                    words::MASS.text(),
                    words::NO_MATERIAL.text().into(),
                    true,
                )),
            };
            if let Some(p) = m.centre {
                weight = weight.child(copy_row(
                    state_entity,
                    state,
                    if m.mass > 0.0 {
                        words::CENTRE_OF_MASS.text()
                    } else {
                        words::CENTRE_OF_VOLUME.text()
                    },
                    point(p, d.units),
                ));
            }
        }
        None => {
            let why = match &d.evaluate.error {
                Some(e) if d.evaluate.mass_asked => e.render().into_owned(),
                _ => words::MEASURING.text().to_owned(),
            };
            size = size.child(text_row(t, words::VOLUME.text(), why.clone(), true));
            weight = weight.child(text_row(t, words::MASS.text(), why, true));
        }
    }
    if faces > 0 {
        size = size.child(copy_row(
            state_entity,
            state,
            words::FACES.text(),
            faces.to_string(),
        ));
    }
    sections.push(size);
    sections.push(weight);
    sections.push(section(t).child(secondary_button(
        state_entity,
        state,
        "evaluate.mass_properties",
        "mass",
        words::MASS_PROPERTIES.text(),
        state.key_label("evaluate.mass_properties"),
    )));

    let (icon, title, sub) = match bodies.as_slice() {
        [b] => (
            if b.kind == BodyKind::Solid {
                "solid"
            } else {
                "surface"
            },
            b.label.clone(),
            match b.kind {
                BodyKind::Solid => words::SOLID_BODY.text().to_owned(),
                BodyKind::Surface => words::SURFACE_BODY.text().to_owned(),
            },
        ),
        many => (
            if solids > 0 { "solid" } else { "surface" },
            cad_words::app::n_bodies(many.len()).to_string(),
            match (solids, many.len() - solids) {
                (_, 0) => words::SOLID_BODIES.text().to_owned(),
                (0, _) => words::SURFACE_BODIES.text().to_owned(),
                (s, f) => words::s_solid_f_surface(&f, &s).to_string(),
            },
        ),
    };
    ElementPanel {
        icon,
        title,
        sub,
        sections,
    }
}

/// "x, y, z" in the part's units.
fn point(p: [f64; 3], units: Units) -> String {
    Shown::list([
        units.number(p[0], Quantity::Length),
        units.number(p[1], Quantity::Length),
        units.show(p[2], Quantity::Length),
    ])
    .to_string()
}

/// The one selected feature that is not a sketch or a plane.
fn selected_feature(d: &crate::app_state::OpenDocument) -> Option<cad_core::ids::ObjectName> {
    match d.selection.items.as_slice() {
        [item]
            if item.element.is_none()
                && !d.is_sketch(&item.object)
                && d.plane_of(&item.object).is_none()
                && d.state
                    .part
                    .iter()
                    .any(|b| b.features.iter().any(|f| f.name == item.object)) =>
        {
            Some(item.object.clone())
        }
        _ => None,
    }
}
