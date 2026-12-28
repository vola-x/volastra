//! The banner over a part edited in the context of an assembly
//! (`app_in_context.rs`): which part, in which assembly,
//! the switch that draws the assembly around it, and the way back. The view
//! is ringed in the accent colour while it lasts, so Part mode reached from
//! an assembly never looks like the assembly.

use crate::app_state::AppState;
use crate::kit::{Tooltip, c, ic};
use crate::pdm_marks::{Btn, btn};
use cad_words::ui::in_context_view as words;
use gpui::{
    AnyElement, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::json;

/// The ring round the view while the part showing is edited in an assembly.
pub fn ring(state: &AppState) -> Option<AnyElement> {
    crate::app_state::in_context::banner(state.active()?, state)?;
    Some(
        div()
            .absolute()
            .inset_0()
            .border_2()
            .border_color(c(state.theme.ui.accent))
            .rounded(crate::kit::radius(8.))
            .into_any_element(),
    )
}

/// The banner, one of the view's (`view_banners`), or nothing when the part
/// showing is not edited in an assembly.
pub fn banner(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let d = state.active()?;
    let (part, assembly, shown) = crate::app_state::in_context::banner(d, state)?;
    // the part's name lit in it, wherever the language has it
    let said = words::editing_part_in_assembly(&assembly, &part).to_string();
    let lit = said.find(part.as_str()).map(|at| at..at + part.len());
    let interfaces = d.context.as_ref().is_some_and(|c| c.interfaces);
    let any = !crate::app_state::interface::offered(d).is_empty();
    let switch = switch(
        state_entity,
        t,
        ["in-context-show", "in-context-show-switch"],
        "part.show_context",
        shown,
        words::SHOW_ASSEMBLY,
        words::DRAW_THE_OTHER_COMPONENTS_AROUND_THE,
    );
    // only where another part offers something
    let interfaces = any.then(|| {
        self::switch(
            state_entity,
            t,
            ["in-context-interfaces", "in-context-interfaces-switch"],
            "part.show_interfaces",
            interfaces,
            words::SHOW_INTERFACES,
            words::DRAW_THE_SKETCHES_AND_PLANES_OTHER,
        )
    });
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(14.))
            .pr(px(8.))
            .py(px(6.))
            .max_w(px(920.))
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.accent))
            .shadow(crate::kit::float_shadow(t, 6., 18.))
            .child(ic("start-assembly", 14., t.ui.accent))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.5))
                    .text_color(c(t.ui.text))
                    .child(gpui::StyledText::new(said).with_highlights(lit.map(|lit| {
                        let strong = gpui::HighlightStyle {
                            font_weight: Some(FontWeight::SEMIBOLD),
                            color: Some(c(t.ui.text_strong).into()),
                            ..Default::default()
                        };
                        (lit, strong)
                    }))),
            )
            .child(div().w(px(4.)))
            .child(switch)
            .children(interfaces)
            .child(btn(
                state_entity,
                t,
                "in-context-return",
                words::RETURN_TO_ASSEMBLY.text(),
                None,
                Btn::Primary,
                "part.return_to_assembly",
                json!({}),
            ))
            .into_any_element(),
    )
}

/// The banner over a branch edited in an assembly that uses another version
/// of it: which version, and the button that points the
/// assembly at the branch. Inside a sub-assembly there is no button: its own
/// tab changes what it uses.
pub fn still_uses(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let u = state.context_still_uses(state.active()?)?;
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .pl(px(14.))
            .pr(px(8.))
            .py(px(6.))
            .min_h(crate::kit::dense(38.))
            .max_w(px(920.))
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.border))
            .shadow(crate::kit::float_shadow(t, 6., 18.))
            .child(ic("branch", 14., t.ui.warning))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.5))
                    .text_color(c(t.ui.text))
                    .child(
                        words::within_still_uses_version(u.version.clone(), &u.within).to_string(),
                    ),
            )
            .children(u.follow.map(|args| {
                let theme = t.clone();
                btn(
                    state_entity,
                    t,
                    "in-context-use-branch",
                    words::USE_THIS_BRANCH.text(),
                    Some("branch"),
                    Btn::Outline,
                    "pdm.reference_follow",
                    args,
                )
                .tooltip(move |_, cx| {
                    Tooltip::view(words::CHANGE_THE_ASSEMBLY_TO_USE.text(), None, &theme, cx)
                })
            }))
            .into_any_element(),
    )
}

/// One of the banner's switches: `command` with whether it is on.
fn switch(
    state_entity: &Entity<AppState>,
    t: &cad_theme::Theme,
    ids: [&'static str; 2],
    command: &'static str,
    on: bool,
    label: cad_words::Msg,
    tip: cad_words::Msg,
) -> AnyElement {
    let st = state_entity.clone();
    let theme = t.clone();
    div()
        .id(ids[0])
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .px(px(6.))
        .h(crate::kit::dense(26.))
        .rounded(crate::kit::radius(6.))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .text_size(px(12.))
        .text_color(c(t.ui.text))
        .child(crate::controls::switch(ids[1], t, on, move |on, _, cx| {
            st.update(cx, |s, cx| {
                s.run(command, json!({ "on": on }));
                cx.notify();
            });
        }))
        .child(label.text())
        .tooltip(move |_, cx| Tooltip::view(tip.text(), None, &theme, cx))
        .into_any_element()
}
