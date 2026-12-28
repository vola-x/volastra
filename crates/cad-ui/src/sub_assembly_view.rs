//! The panels of Make Sub-assembly and Dissolve Sub-assembly: what goes
//! in or comes back, and where each mate goes, said before OK. The tools
//! are `sub_assembly.rs`.

use crate::app_state::AppState;
use crate::feature_overlay::{card_list, card_note, keys_card, tool_card, tool_card_at};
use crate::feature_overlay::{tool_section, tool_section_of};
use crate::kit::{c, dense, ic};
use crate::part_state::PartField;
use crate::pick_box::{PickEntry, pick_box};
use crate::sub_assembly::{Plan, SubTool, Which};
use crate::targets::Named as _;
use cad_core::assembly::Assembly;
use cad_core::ids::ObjectName;
use cad_theme::Theme;
use cad_words::ui::sub_assembly as words;
use gpui::prelude::*;
use gpui::{AnyElement, Div, Entity, MouseButton, SharedString, div, px};
use serde_json::{Value, json};

/// How many names a sentence lists: more are counted.
const NAMED: usize = 4;

pub fn panel(st: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let (Some(tool), Some(a)) = (
        state.sub_tool(),
        state.active().and_then(|d| d.state.assembly.as_ref()),
    ) else {
        return vec![];
    };
    let t = &state.theme;
    let (icon, title) = match tool.which {
        Which::Make => ("make-sub-assembly", words::MAKE_SUB_ASSEMBLY),
        Which::Dissolve => ("dissolve-sub-assembly", words::DISSOLVE_SUB_ASSEMBLY),
    };
    let mut card = tool_card(st, state, icon, title.text().to_owned(), false, None);
    if let Some(why) = &tool.error {
        card = card.child(card_note(t, why.render().into_owned(), true));
    }
    let card = match tool.which {
        Which::Make => make(st, state, t, a, tool, card),
        Which::Dissolve => dissolve(st, state, t, a, tool, card),
    };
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
            "assembly.sub_accept",
            "assembly.sub_cancel",
            tool.waits().map(|w| w.render().into_owned()),
        ),
    ]
}

fn shown(a: &Assembly, n: &ObjectName) -> String {
    a.component(n)
        .map_or_else(|| n.to_string(), |c| c.display_name())
}

/// The box of what is picked, each with its × and lit in the view as it is
/// pointed at.
fn picks(
    st: &Entity<AppState>,
    t: &Theme,
    empty: &'static str,
    rows: Vec<(ObjectName, String)>,
) -> Div {
    let b = pick_box("sub-components")
        .active(true)
        .empty(empty, words::NONE_YET.text())
        .entries(rows.len(), |i| {
            let (name, label) = rows[i].clone();
            PickEntry::new("sub-component", i, label)
                .remove_cmd("assembly.sub_unpick", json!({ "component": name.as_str() }))
                .on_hover(move |on, s| match on {
                    true => s.set_hover(Some(name.clone())),
                    false => s.leave_hover(&name),
                })
        });
    div().child(b.render(st, t))
}

/// A line of a section: its mark, what it says, and what is said of it on the
/// right.
fn line(t: &Theme, icon: &'static str, text: String, right: Option<(String, bool)>) -> Div {
    div()
        .min_h(dense(24.))
        .px(dense(12.))
        .flex()
        .items_center()
        .gap(dense(8.))
        .text_size(px(12.5))
        .text_color(c(t.ui.text))
        .child(div().flex_none().child(ic(icon, 13., t.ui.text_muted)))
        .child(div().flex_1().min_w(dense(70.)).truncate().child(text))
        .children(right.map(|(said, warn)| {
            div()
                .flex_shrink(1.)
                .min_w_0()
                .max_w(dense(170.))
                .truncate()
                .text_size(px(11.5))
                .text_color(c(if warn { t.ui.warning } else { t.ui.text_muted }))
                .child(said)
        }))
}

/// A line that goes on under itself where it is long.
fn wrapped(t: &Theme, icon: &'static str, text: String) -> Div {
    div()
        .py(dense(3.))
        .px(dense(12.))
        .flex()
        .gap(dense(8.))
        .text_size(px(12.5))
        .line_height(px(17.))
        .text_color(c(t.ui.text))
        .child(
            div()
                .flex_none()
                .pt(px(2.))
                .child(ic(icon, 13., t.ui.text_muted)),
        )
        .child(div().flex_1().min_w_0().child(text))
}

/// A field of the panel: its name, and the box on the right.
fn row(t: &Theme, label: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex_none()
        .mt(dense(6.))
        .h(dense(28.))
        .px(dense(12.))
        .flex()
        .items_center()
        .gap(dense(8.))
        .child(
            div()
                .flex_none()
                .w(dense(74.))
                .text_size(px(12.5))
                .text_color(c(t.ui.text))
                .child(label),
        )
        .child(control)
}

/// A field's box that opens something: what it is now, and its mark.
fn opens(t: &Theme, id: &'static str, text: String, icon: &'static str) -> gpui::Stateful<Div> {
    let strong = t.ui.border_strong;
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h(dense(26.))
        .px(dense(8.))
        .flex()
        .items_center()
        .gap(dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
        .hover(move |s| s.border_color(c(strong)))
        .text_size(px(12.5))
        .text_color(c(t.ui.text_strong))
        .cursor_pointer()
        .child(div().flex_1().min_w_0().truncate().child(text))
        .child(div().flex_none().child(ic(icon, 12., t.ui.text_muted)))
}

fn make(
    st: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    a: &Assembly,
    tool: &SubTool,
    card: Div,
) -> Div {
    let plan = tool.make_plan();
    let rows: Vec<(ObjectName, String)> = tool
        .components
        .iter()
        .map(|n| {
            let label = shown(a, n);
            let label = match a.patterns.iter().find(|p| p.seeds.contains(n)) {
                Some(p) => words::with_its_pattern(&label, &p.label).to_string(),
                None => label,
            };
            (n.clone(), label)
        })
        .collect();
    let count = plan.map(|p| p.components.len()).filter(|n| *n > 0);
    let mut card = card.child(
        tool_section_of(
            st,
            state,
            t,
            "sub.components",
            words::COMPONENTS.text(),
            count,
            picks(st, t, words::SELECT_COMPONENTS.text(), rows),
        )
        .min_h_0(),
    );

    // the name, typed as any name is
    let typing = state
        .active()
        .and_then(|d| d.pane.typing.as_ref())
        .filter(|e| e.target == PartField::SubAssemblyName);
    let name: AnyElement = match typing {
        Some(e) => crate::properties_panel::field(st, state, t, &e.buf, false, "sub-name-typed")
            .h(dense(26.))
            .into_any_element(),
        None => {
            let st = st.clone();
            opens(t, "sub-name", tool.name.clone(), "rename")
                .cursor(gpui::CursorStyle::IBeam)
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run("assembly.sub_name", Value::Null);
                        cx.notify();
                    })
                })
                .into_any_element()
        }
    };
    card = card.child(row(t, words::NAME.text(), name).region(|| "sub-assembly/name".to_owned()));
    if let Some(fixed) = plan.and_then(|p| p.fixed.as_ref()) {
        let (menu, theme) = (st.clone(), t.clone());
        card = card.child(row(
            t,
            words::FIXED_INSIDE.text(),
            opens(t, "sub-fixed", shown(a, fixed), "chevron-down")
                .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                    menu.update(cx, |s, cx| {
                        s.commit_typing();
                        s.open_sub_fixed_menu(at);
                        cx.notify();
                    });
                })
                .tooltip(move |_, cx| {
                    crate::kit::Tooltip::view(words::FIXED_INSIDE_TIP.text(), None, &theme, cx)
                }),
        ));
    }
    let Some(plan) = plan else {
        return card.child(div().h(dense(8.)));
    };

    // where each mate goes, those that stay named
    let mut mates = div().flex().flex_col();
    let all = plan.moving.len() + plan.staying.len();
    if all == 0 {
        mates = mates.child(line(t, "mate", words::NO_MATES.text().to_owned(), None));
    }
    if !plan.moving.is_empty() {
        let said = words::move_inside(plan.moving.len()).to_string();
        mates = mates.child(line(t, "check", said, None));
    }
    if !plan.staying.is_empty() {
        let said = words::stay(plan.staying.len(), tool.name.trim()).to_string();
        mates = mates.child(wrapped(t, "link", said));
        let mut list = div().flex().flex_col().pl(dense(14.));
        for m in plan.staying.iter().filter_map(|n| a.mate(n)) {
            let side = |r: &cad_core::assembly::MateRef| {
                a.component(&r.component)
                    .map_or_else(|| a.label.clone(), |c| c.label.clone())
            };
            let right = match plan.lost.contains(&m.name) {
                true => (words::ATTACH_AGAIN.text().to_owned(), true),
                false => (
                    words::between(&side(&m.first), &side(&m.second)).to_string(),
                    false,
                ),
            };
            list = list.child(line(t, "mate", m.label.clone(), Some(right)));
        }
        mates = mates.child(card_list("sub-mates", t, list));
    }
    card = card.child(
        tool_section_of(
            st,
            state,
            t,
            "sub.mates",
            words::MATES.text(),
            Some(all).filter(|n| *n > 0),
            mates,
        )
        .min_h_0(),
    );
    if !plan.turning.is_empty() {
        let n = plan.turning.len();
        let said = if n > NAMED {
            words::many_can_move(n).to_string()
        } else {
            let names: Vec<String> = plan.turning.iter().map(|n| shown(a, n)).collect();
            words::can_move(n, cad_words::and_list_text(&names)).to_string()
        };
        card = card.child(card_note(t, said, false));
    }
    card.child(div().flex_none().h(dense(8.)))
}

fn dissolve(
    st: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    a: &Assembly,
    tool: &SubTool,
    card: Div,
) -> Div {
    let rows: Vec<(ObjectName, String)> = tool
        .components
        .iter()
        .map(|n| (n.clone(), shown(a, n)))
        .collect();
    let mut card = card.child(tool_section(
        st,
        state,
        t,
        "sub.which",
        words::SUB_ASSEMBLY.text(),
        picks(st, t, words::SELECT_A_SUB_ASSEMBLY.text(), rows),
    ));
    let Some(Plan::Dissolve(plan)) = &tool.plan else {
        return card.child(div().h(dense(8.)));
    };
    let mut list = div().flex().flex_col();
    for now in &plan.components {
        let said = match plan.renamed.iter().find(|(_, is)| is == now) {
            Some((was, is)) => words::renamed(is, was).to_string(),
            None => now.clone(),
        };
        list = list.child(line(t, "part", said, None));
    }
    for (p, circular) in &plan.patterns {
        let icon = match circular {
            true => "component-circular-pattern",
            false => "component-linear-pattern",
        };
        list = list.child(line(t, icon, p.clone(), None));
    }
    let list = div()
        .flex()
        .flex_col()
        .min_h_0()
        .child(line(
            t,
            "check",
            words::come_back(plan.count).to_string(),
            None,
        ))
        .child(card_list(
            "sub-back",
            t,
            div().flex().flex_col().pl(dense(14.)).child(list),
        ));
    card = card
        .child(tool_section(st, state, t, "sub.back", words::COMPONENTS.text(), list).min_h_0());
    let mut mates = div().flex().flex_col();
    if plan.back.is_empty() && plan.holding.is_empty() {
        mates = mates.child(line(t, "mate", words::NO_MATES.text().to_owned(), None));
    }
    if !plan.back.is_empty() {
        let said = words::come_back(plan.back.len()).to_string();
        mates = mates.child(line(t, "check", said, None));
    }
    if !plan.holding.is_empty() {
        let said = words::hold_again(plan.holding.len()).to_string();
        mates = mates.child(line(t, "link", said, None));
    }
    card = card.child(tool_section(
        st,
        state,
        t,
        "sub.mates",
        words::MATES.text(),
        mates,
    ));
    for (names, said) in [
        (
            &plan.lost,
            words::to_attach_again as fn(usize, cad_words::Text) -> cad_words::Text,
        ),
        (&plan.gone, words::go_with_it),
    ] {
        if !names.is_empty() {
            let said = said(names.len(), cad_words::and_list_text(names)).to_string();
            card = card.child(card_note(t, said, false));
        }
    }
    if let Some(file) = plan.file.as_ref().and_then(|f| f.file_name()) {
        let file = file.to_string_lossy().into_owned();
        let others = state
            .active()
            .zip(tool.components.first())
            .map(|(d, n)| state.others_using(d, n))
            .unwrap_or_default();
        let said = if others.is_empty() {
            words::file_stays(&file)
        } else {
            words::file_stays_in_use(&file, others.len(), cad_words::and_list_text(&others))
        };
        card = card.child(
            div()
                .flex_none()
                .px(dense(12.))
                .pt(dense(6.))
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(c(t.ui.text_muted))
                .child(SharedString::from(said.to_string())),
        );
    }
    card.child(div().flex_none().h(dense(8.)))
}
