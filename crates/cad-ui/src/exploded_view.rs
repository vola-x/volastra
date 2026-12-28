//! What an assembly's exploded views are seen and worked with by: the
//! tool's panel, the Exploded Views panel in the docks, and the pill over
//! the view while one shows. The logic is `exploded.rs`.

use crate::app_state::AppState;
use crate::drawing_panels::{TreeRow, tree_row, typed_text};
use crate::exploded::{Box_, direction_text, step_lost, step_name};
use crate::feature_overlay::{
    card_list, keys_card, tool_card, tool_card_at, tool_section, tool_section_of,
};
use crate::kit::{Tooltip, c, command, dense, ic};
use crate::part_state::PartField;
use crate::pick_box::{PickEntry, pick_box};
use crate::targets::Named as _;
use cad_core::assembly::Assembly;
use cad_core::exploded::Step;
use cad_core::units::Quantity;
use cad_theme::Theme;
use cad_words::ui::exploded as words;
use gpui::prelude::*;
use gpui::{AnyElement, Div, Entity, FontWeight, MouseButton, SharedString, div, px};
use serde_json::{Value, json};

/// How wide the names of the panel's fields are.
const LABEL_W: f32 = 74.;

pub fn panel(st: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let (Some(tool), Some(d)) = (state.explode_tool(), state.active()) else {
        return vec![];
    };
    let Some(a) = d.state.assembly.as_ref() else {
        return vec![];
    };
    let t = &state.theme;
    let mut card = tool_card(
        st,
        state,
        "exploded-view",
        words::EXPLODED_VIEW.text().to_owned(),
        tool.editing.is_some(),
        None,
    );

    // its name, typed as any name is
    let typing = |f: PartField| d.pane.typing.as_ref().filter(|e| e.target == f);
    let name: AnyElement = match typing(PartField::ExplodeName) {
        Some(e) => crate::properties_panel::field(st, state, t, &e.buf, false, "explode-name")
            .h(dense(26.))
            .into_any_element(),
        None => rest(t, "explode-name-rest", tool.view.name.clone())
            .on_click(run(st, "assembly.explode_name", Value::Null))
            .into_any_element(),
    };
    card = card.child(row(t, words::NAME.text(), name).region(|| "explode/name".to_owned()));

    // what the step shown moves
    let step = tool.current();
    let lost = step.is_some_and(|s| step_lost(s, a));
    let parts = step.map(|s| s.components.as_slice()).unwrap_or_default();
    let components = pick_box("explode-components")
        .active(tool.active == Box_::Components)
        .tab(tool.active == Box_::Direction)
        .target(|s| {
            s.run("assembly.explode_box", json!({ "index": 0 }));
        })
        .empty(
            words::SELECT_COMPONENTS_TO_MOVE.text(),
            words::NONE_YET.text(),
        )
        .entries(parts.len(), |i| {
            let m = &parts[i];
            let (label, gone) = match a.component(&m.name) {
                Some(c) => (c.display_name(), false),
                None => (words::missing(&m.label).to_string(), true),
            };
            let name = m.name.clone();
            let e = PickEntry::new("explode-component", i, label)
                .remove_cmd(
                    "assembly.explode_unpick",
                    json!({ "component": m.name.as_str() }),
                )
                .on_hover(move |on, s| match on {
                    true => s.set_hover(Some(name.clone())),
                    false => s.leave_hover(&name),
                });
            match gone {
                true => e.state(cad_tools::Verdict::Lost {
                    reason: words::was_deleted_select_another(&m.label),
                }),
                false => e,
            }
        });
    card = card.child(tool_section_of(
        st,
        state,
        t,
        "explode.components",
        words::COMPONENTS.text(),
        Some(parts.len()).filter(|n| *n > 1),
        div().child(components.render(st, t)),
    ));

    // which way, and how far
    let way = pick_box("explode-direction")
        .active(tool.active == Box_::Direction)
        .tab(tool.active == Box_::Components && step.is_some())
        .target(|s| {
            s.run("assembly.explode_box", json!({ "index": 1 }));
        })
        .empty(words::SELECT_A_DIRECTION.text(), words::NONE_YET.text())
        .entries(usize::from(step.is_some() && !lost), |i| {
            let way = step.map(|s| direction_text(s.direction));
            let theme = t.clone();
            PickEntry::new("explode-way", i, way.unwrap_or_default()).always(
                div()
                    .id("explode-flip")
                    .flex_none()
                    .size(dense(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(crate::kit::radius(4.))
                    .hover(move |s| s.bg(c(theme.ui.bg_hover)))
                    .child(ic("handle-flip", 13., t.ui.text_muted))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(run(st, "assembly.explode_flip", Value::Null))
                    .tooltip({
                        let theme = t.clone();
                        move |_, cx| {
                            Tooltip::view(words::REVERSE_DIRECTION.text(), None, &theme, cx)
                        }
                    }),
            )
        });
    let mut direction = div().child(way.render(st, t));
    if let Some(s) = step.filter(|_| !lost) {
        let unit = d.units.suffix(Quantity::Length);
        let field: AnyElement = match typing(PartField::ExplodeDistance) {
            Some(e) => {
                let mouse = crate::field_mouse::Mouse::new(
                    st,
                    &e.buf.shown(),
                    crate::assets::MONO,
                    11.5,
                    crate::field_mouse::part_buf(),
                    |_| {},
                );
                let el = value_box(t, "explode-distance", true)
                    .child(crate::part_panels::edit_probe(d))
                    .child(mouse.wrap(typed_text(t, &e.buf)))
                    .child(div().flex_1())
                    .child(unit_of(t, unit));
                mouse.on(el).into_any_element()
            }
            None => value_box(t, "explode-distance", false)
                .child(
                    div()
                        .flex_1()
                        .child(d.units.number(s.distance, Quantity::Length).to_string()),
                )
                .child(unit_of(t, unit))
                .on_click(run(st, "assembly.explode_distance", Value::Null))
                .into_any_element(),
        };
        direction = direction
            .child(row(t, words::DISTANCE.text(), field).region(|| "explode/distance".to_owned()));
    }
    card = card.child(tool_section(
        st,
        state,
        t,
        "explode.direction",
        words::DIRECTION.text(),
        direction,
    ));

    // the steps, in the order they go
    let steps = &tool.view.steps;
    let mut list = div().flex().flex_col();
    for (i, s) in steps.iter().enumerate() {
        list = list.child(step_row(st, state, t, a, s, i, tool.step == Some(i)));
    }
    let mut body = div().flex().flex_col().min_h_0();
    if steps.is_empty() {
        body = body.child(
            div()
                .px(dense(12.))
                .py(dense(3.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(words::NO_STEPS_YET.text()),
        );
    } else {
        body = body.child(card_list("explode-steps", t, list));
    }
    body = body.child(
        div().flex_none().flex().px(dense(12.)).pt(dense(6.)).child(
            crate::controls::small_button("explode-auto", t, words::AUTO_EXPLODE.text(), true)
                .on_click(run(st, "assembly.auto_explode", Value::Null))
                .tooltip({
                    let theme = t.clone();
                    let tip = match steps.is_empty() {
                        true => words::AUTO_EXPLODE_TIP,
                        false => words::AUTO_EXPLODE_REPLACES,
                    };
                    move |_, cx| Tooltip::view(tip.text(), None, &theme, cx)
                }),
        ),
    );
    card = card.child(
        tool_section_of(
            st,
            state,
            t,
            "explode.steps",
            words::STEPS.text(),
            Some(steps.len()).filter(|n| *n > 0),
            body,
        )
        .min_h_0(),
    );
    let toggle = st.clone();
    card = card.child(
        div()
            .flex_none()
            .mt(dense(6.))
            .border_t_1()
            .border_color(c(t.ui.border))
            .pt(dense(4.))
            .px(dense(12.))
            .pb(dense(4.))
            .child(crate::controls::switch_row(
                "explode-lines",
                t,
                words::EXPLODE_LINES.text(),
                Some(words::EXPLODE_LINES_TIP.text().into()),
                tool.view.lines,
                move |_, _, cx| {
                    toggle.update(cx, |s, cx| {
                        s.run("assembly.explode_lines", Value::Null);
                        cx.notify();
                    })
                },
            )),
    );
    vec![
        tool_card_at(state, card),
        keys_card(
            st,
            t,
            &[
                (
                    cad_words::app::OK.text(),
                    Some(crate::command_bar::OK_KEYS.text().to_owned()),
                ),
                (
                    cad_words::app::CANCEL.text(),
                    state.key_label("selection.clear"),
                ),
            ],
            "assembly.explode_accept",
            "assembly.explode_cancel",
            tool.waits().map(|w| w.text().to_owned()),
        ),
    ]
}

/// A command run by a click, what was being typed kept first.
fn run(
    st: &Entity<AppState>,
    cmd: &'static str,
    args: Value,
) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    let st = st.clone();
    move |_, _, cx| {
        cx.stop_propagation();
        st.update(cx, |s, cx| {
            s.commit_typing();
            s.run(cmd, args.clone());
            cx.notify();
        })
    }
}

fn row(t: &Theme, label: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex_none()
        .mt(dense(6.))
        .h(dense(28.))
        .px(dense(12.))
        .flex()
        .items_center()
        .gap(dense(8.))
        .text_size(px(12.5))
        .child(
            div()
                .flex_none()
                .w(dense(LABEL_W))
                .text_color(c(t.ui.text))
                .child(label),
        )
        .child(control)
}

/// A field's box, as one typed in or waiting for a click.
fn value_box(t: &Theme, id: &'static str, typing: bool) -> gpui::Stateful<Div> {
    let strong = t.ui.border_strong;
    div()
        .id(id)
        .relative()
        .flex_1()
        .min_w_0()
        .h(dense(26.))
        .px(dense(8.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if typing { t.ui.accent } else { t.ui.border }))
        .when(!typing, |el| el.hover(move |s| s.border_color(c(strong))))
        .font_family(crate::assets::MONO)
        .text_size(px(11.5))
        .text_color(c(t.ui.text_strong))
        .cursor(gpui::CursorStyle::IBeam)
}

fn unit_of(t: &Theme, unit: String) -> Div {
    div()
        .flex_none()
        .pl(dense(6.))
        .text_color(c(t.ui.text_faint))
        .child(unit)
}

fn rest(t: &Theme, id: &'static str, text: String) -> gpui::Stateful<Div> {
    value_box(t, id, false)
        .font_family(crate::assets::SANS)
        .text_size(px(12.5))
        .child(div().flex_1().min_w_0().truncate().child(text))
}

/// A step: what it moves, how many more with it, which way and how far.
fn step_row(
    st: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    a: &Assembly,
    s: &Step,
    i: usize,
    on: bool,
) -> impl IntoElement {
    let lost = step_lost(s, a);
    let (first, more) = step_name(s, a);
    let name = match lost {
        true => words::missing(&first).to_string(),
        false => first,
    };
    let said = if lost {
        words::LOST.text().to_owned()
    } else if s.suppressed {
        words::SUPPRESSED.text().to_owned()
    } else {
        let units = state.units();
        format!(
            "{} {}",
            direction_text(s.direction),
            units.number(s.distance, Quantity::Length)
        )
    };
    let (menu, theme) = (st.clone(), t.clone());
    let group = SharedString::from(format!("explode-step-{i}"));
    div()
        .id(group.clone())
        .group(group.clone())
        .flex_none()
        .mx(dense(6.))
        .h(dense(26.))
        .px(dense(6.))
        .flex()
        .items_center()
        .gap(dense(7.))
        .rounded(crate::kit::radius(5.))
        .text_size(px(12.5))
        .text_color(c(t.ui.text))
        .when(s.suppressed && !lost, |el| el.opacity(0.5))
        .map(|el| match on {
            true => el.bg(c(t.ui.bg_selected)),
            false => el.hover(|x| x.bg(c(theme.ui.bg_hover))),
        })
        .child(div().flex_none().child(ic(
            if lost { "warn" } else { "part" },
            13.,
            if lost { t.ui.warning } else { t.ui.text_muted },
        )))
        .child(div().min_w_0().truncate().child(name))
        .children((more > 0).then(|| {
            div()
                .flex_none()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(format!("+{more}"))
        }))
        .child(div().flex_1())
        .child(
            div()
                .flex_none()
                .text_size(px(11.5))
                .text_color(c(if lost { t.ui.warning } else { t.ui.text_muted }))
                .child(said),
        )
        .child(
            div()
                .id(SharedString::from(format!("explode-step-x-{i}")))
                .flex_none()
                .size(dense(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(4.))
                .invisible()
                .group_hover(group, |x| x.visible())
                .hover(|x| x.bg(c(t.ui.bg_elevated)))
                .child(ic("x", 11., t.ui.text_muted))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(run(st, "assembly.explode_drop", json!({ "step": i }))),
        )
        .on_click(run(st, "assembly.explode_step", json!({ "step": i })))
        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            menu.update(cx, |s, cx| {
                s.commit_typing();
                s.open_explode_step_menu(i, at);
                cx.notify();
            });
        })
        .region(|| format!("explode/step/{i}"))
}

/// The Exploded Views panel: Assembled first, then each.
pub fn list(st: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return div().into_any_element();
    };
    let explode = d.assembly.as_ref().map(|v| &v.explode);
    let showing = explode.and_then(|x| match &x.tool {
        Some(tool) => tool.editing,
        None => x.showing,
    });
    let making = explode
        .and_then(|x| x.tool.as_ref())
        .is_some_and(|x| x.editing.is_none());
    let pane_w = state.panel_w.get();
    let mut first = TreeRow::new(
        "exploded-none".into(),
        0,
        crate::display_states_view::radio(t, showing.is_none() && !making),
        words::ASSEMBLED.text().into(),
    );
    first.pane_w = pane_w;
    let mut out = div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .pt(dense(4.))
        .child(tree_row(st, t, first).on_click(run(st, "assembly.collapse", Value::Null)));
    for v in &d.exploded.views {
        let id = v.id;
        let mut r = TreeRow::new(
            format!("exploded-{id}"),
            0,
            crate::display_states_view::radio(t, showing == Some(id)),
            v.name.clone(),
        );
        r.pane_w = pane_w;
        r.renaming = d
            .pane
            .typing
            .as_ref()
            .filter(|e| e.target == PartField::ExplodedName(id))
            .map(|e| e.buf.clone());
        if r.renaming.is_some() {
            r.probe = Some(crate::part_panels::edit_probe(d));
            r.rename_buf = Some(crate::field_mouse::part_buf());
        }
        r.suffix = vec![
            div()
                .flex_none()
                .pr(dense(4.))
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(words::n_steps(v.steps.len()).to_string())
                .into_any_element(),
        ];
        let (click, menu) = (st.clone(), st.clone());
        out = out.child(
            tree_row(st, t, r)
                .on_click(move |ev, _, cx| {
                    click.update(cx, |s, cx| {
                        s.commit_typing();
                        let cmd = match ev.click_count() >= 2 {
                            true => "assembly.exploded_rename",
                            false => "assembly.exploded_show",
                        };
                        s.run(cmd, json!({ "view": id }));
                        cx.notify();
                    })
                })
                .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                    menu.update(cx, |s, cx| {
                        s.commit_typing();
                        s.open_exploded_menu(id, at);
                        cx.notify();
                    });
                })
                .named(|| format!("exploded/{}", v.name)),
        );
    }
    let mut add = TreeRow::new(
        "exploded-new".into(),
        0,
        ic("plus", 13., t.ui.text_muted).into_any_element(),
        words::NEW_EXPLODED_VIEW.text().into(),
    );
    add.pane_w = pane_w;
    let add = tree_row(st, t, add).on_click(command(st, "assembly.exploded_view", Value::Null));
    out.child(crate::kit::unless_refused(
        "exploded-new",
        "assembly.exploded_view",
        add,
        t,
    ))
    .into_any_element()
}

/// The pill over the view while one shows and its tool is closed: its name, a
/// slider that brings the assembly together, and Collapse.
pub fn pill(st: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let d = state.active()?;
    let x = &d.assembly.as_ref()?.explode;
    if x.tool.is_some() {
        return None;
    }
    let v = d.exploded.get(x.showing?)?;
    let (slide, theme) = (st.clone(), t.clone());
    let slider = crate::controls::slider(
        "explode-out",
        t,
        x.out as f32,
        ("", ""),
        move |out, _, _, cx| {
            slide.update(cx, |s, cx| {
                s.run("assembly.exploded_out", json!({ "out": out }));
                cx.notify();
            })
        },
    );
    Some(
        div()
            .h(px(32.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.accent))
            .text_size(px(12.5))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(ic("exploded-view", 14., t.ui.text_muted))
            .child(
                div()
                    .max_w(px(260.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(words::exploded_name(&v.name).to_string()),
            )
            .child(
                div()
                    .id("explode-out-tip")
                    .w(px(160.))
                    .h(px(18.))
                    // room for the knob at either end
                    .px(px(8.))
                    .overflow_hidden()
                    .child(slider)
                    .tooltip(move |_, cx| {
                        Tooltip::view(words::SLIDER_TIP.text(), None, &theme, cx)
                    }),
            )
            .child(
                crate::controls::small_button("explode-collapse", t, words::COLLAPSE.text(), true)
                    .on_click(command(st, "assembly.collapse", Value::Null)),
            )
            .region(|| "exploded-pill".into())
            .into_any_element(),
    )
}
