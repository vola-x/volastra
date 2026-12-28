//! The Outliner's Interface (draft; `app_interface.rs`): the
//! part's sketches, planes, axes and points offered to other parts, its copies of theirs,
//! each saying where it stands, and, while it is edited in an assembly, what
//! the other parts there offer, a + on each to use it.

use crate::app_state::AppState;
use crate::app_state::interface::{self as logic, CopyState, FOLDED_KEY};
use crate::drawing_panels::{TreeRow, tree_row};
use crate::kit::{Tooltip, c, command, ic};
use crate::targets::Named as _;
use cad_core::ids::ObjectName;
use cad_core::interface::InterfaceKind;
use cad_theme::Theme;
use cad_words::ui::interface_view as words;
use gpui::{
    AnyElement, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::json;

/// The section's rows; none in a part with no interface and nothing offered
/// round it.
pub fn outliner_rows(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return vec![];
    };
    let (offers, uses) = (logic::offers(d), logic::uses(d));
    let free: Vec<_> = logic::offered(d)
        .iter()
        .filter(|o| o.used.is_none())
        .collect();
    let count = offers.len() + uses.len() + free.len();
    if count == 0 {
        return vec![];
    }
    let pane_w = state.panel_w.get();
    let key = FOLDED_KEY.to_owned();
    let folded = d.expanded.contains(&ObjectName::from(FOLDED_KEY));
    let mut folder = TreeRow::new(
        "o-interface".into(),
        0,
        ic("link", 13., t.ui.text_muted).into_any_element(),
        words::INTERFACE.text().into(),
    );
    folder.chevron = Some((folded, "tree.toggle", json!({ "object": key })));
    folder.meta = Some(div().child(count.to_string()).into_any_element());
    folder.pane_w = pane_w;
    let mut out = vec![
        tree_row(state_entity, t, folder)
            .on_click(command(
                state_entity,
                "tree.toggle",
                json!({ "object": key }),
            ))
            .named(|| "interface".into())
            .into_any_element(),
    ];
    if folded {
        return out;
    }
    let kind = |name: &ObjectName| logic::kind_of(d, name).unwrap_or_default();
    let picked = |name: &ObjectName| {
        d.selection
            .items
            .iter()
            .any(|i| i.element.is_none() && &i.object == name)
    };
    if !offers.is_empty() {
        out.push(caption(t, words::OFFERED_TO_OTHER_PARTS));
    }
    for name in offers {
        let label = logic::label_of(d, name);
        let mut r = TreeRow::new(
            format!("o-offers-{name}"),
            1,
            ic(logic::icon(kind(name)), 13., t.ui.text_muted).into_any_element(),
            label.clone(),
        );
        r.selected = picked(name);
        r.pane_w = pane_w;
        out.push(own_row(state_entity, t, r, name, format!("offers/{label}")));
    }
    if !uses.is_empty() {
        out.push(caption(t, words::USED_FROM_OTHER_PARTS));
    }
    for u in uses {
        let name = &u.object;
        let label = d.label_of(name);
        let part = &u.from.source.label;
        let copy = logic::state_of(d, u);
        let warn = matches!(copy, Some(CopyState::Changed));
        let mut r = TreeRow::new(
            format!("o-uses-{name}"),
            1,
            ic(logic::icon(u.from.item.kind), 13., t.cad.interface).into_any_element(),
            label.clone(),
        );
        r.selected = picked(name);
        r.pane_w = pane_w;
        let (note, tip) = match copy {
            Some(CopyState::Changed) => (
                Some(words::CHANGED),
                words::changed_in_part(part).to_string(),
            ),
            Some(CopyState::Moved) => (
                Some(words::MOVED),
                words::moved_in_assembly(part).to_string(),
            ),
            Some(CopyState::Gone) => (
                Some(words::NOT_OFFERED),
                words::part_no_longer_offers_it(part).to_string(),
            ),
            _ => (
                None,
                match state.pdm_copy_version(d.id, u) {
                    Some(n) => words::from_part_version(n, part).to_string(),
                    None => words::from_part(part).to_string(),
                },
            ),
        };
        let refused = logic::update_refusal(d, u).map(|why| why.to_string());
        // a menu opened from the row is not covered by the row's tooltip
        r.tip = state.menu.is_none().then_some(tip);
        if let Some(note) = note {
            r.suffix = vec![suffix(t, note.text().to_owned(), warn)];
        }
        if warn {
            let button = crate::controls::small_button(
                format!("interface-update-{name}"),
                t,
                words::UPDATE.text(),
                refused.is_none(),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            r.pinned = vec![match refused {
                Some(why) => why_not(button, why, t),
                None => button
                    .on_click(command(
                        state_entity,
                        "interface.update",
                        json!({ "object": name.to_string() }),
                    ))
                    .into_any_element(),
            }];
        }
        out.push(own_row(state_entity, t, r, name, format!("uses/{label}")));
    }
    if !free.is_empty() {
        out.push(caption(t, words::AVAILABLE));
    }
    let lit = d.context.as_ref().and_then(|x| x.lit.as_ref());
    for o in free {
        let mut r = TreeRow::new(
            format!("o-available-{}", o.key),
            1,
            ic(logic::icon(o.row.kind), 13., t.cad.interface).into_any_element(),
            o.row.label.clone(),
        );
        r.hovered = lit == Some(&o.key);
        r.selected = picked(&o.name());
        r.pane_w = pane_w;
        let refused = o.refused().map(|why| why.to_string());
        r.dimmed = refused.is_some();
        // over the component's name too, why it is greyed
        let tip = refused.clone().unwrap_or_else(|| o.component.clone());
        r.detail = Some((o.component.clone(), tip));
        if state.menu.is_none() {
            r.tip = refused.clone();
        }
        let theme = t.clone();
        let plus = |color| {
            div()
                .id(format!("interface-use-{}", o.key))
                .size(px(20.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(4.))
                .child(ic("plus", 13., color))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        r.pinned = vec![match refused {
            Some(why) => why_not(plus(t.ui.text_faint), why, t),
            None => plus(t.ui.text_muted)
                .hover(|s| s.bg(c(t.ui.bg_elevated)))
                .on_click(command(
                    state_entity,
                    "interface.use",
                    json!({ "item": o.key }),
                ))
                .tooltip(move |_, cx| {
                    Tooltip::view(words::USE_IN_THIS_PART.text(), None, &theme, cx)
                })
                .into_any_element(),
        }];
        let (hover, menu, use_it) = (
            state_entity.clone(),
            state_entity.clone(),
            state_entity.clone(),
        );
        let (hover_key, menu_key, use_key) = (o.key.clone(), o.key.clone(), o.key.clone());
        let name = format!("available/{}/{}", o.component, o.row.label);
        out.push(
            tree_row(state_entity, t, r)
                .on_hover(move |on, _, cx| {
                    let to = on.then(|| hover_key.clone());
                    hover.update(cx, |s, cx| {
                        if s.light_offered(to) {
                            cx.notify();
                        }
                    });
                })
                .on_click(move |ev, _, cx| {
                    // a sketch open, or a tool waiting, takes it by its row, as
                    // it does the part's own; it comes in once something uses it
                    let extend = extends(ev);
                    let took = use_it.update(cx, |s, cx| {
                        let took = s.pick_offered_row(&use_key, extend);
                        if took {
                            cx.notify();
                        }
                        took
                    });
                    if !took && ev.click_count() >= 2 {
                        use_it.update(cx, |s, cx| {
                            s.run("interface.use", json!({ "item": use_key }));
                            cx.notify();
                        });
                    }
                })
                .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                    menu.update(cx, |s, cx| {
                        s.open_offered_menu(&menu_key, at);
                        cx.notify();
                    });
                })
                .named(|| name)
                .into_any_element(),
        );
    }
    out
}

/// A greyed button with why it waits in its tooltip.
fn why_not(button: gpui::Stateful<gpui::Div>, why: String, t: &Theme) -> AnyElement {
    let theme = t.clone();
    button
        .tooltip(move |_, cx| Tooltip::view(why.clone(), None, &theme, cx))
        .into_any_element()
}

/// "Update all items with references to this part?", after something moved in
/// an assembly: each part with copies out of place, the items and how far
/// each is from where it was (`app_interface_moved.rs`).
pub fn moved_question(state: &Entity<AppState>, s: &AppState) -> Option<impl IntoElement + use<>> {
    use cad_core::units::Quantity;
    let q = s.moved_question()?;
    let units = s.doc(q.assembly)?.units;
    let t = &s.theme;
    let mut moved: Vec<String> = vec![];
    for i in q.parts.iter().flat_map(|p| &p.items) {
        if !moved.contains(&i.source.label) {
            moved.push(i.source.label.clone());
        }
    }
    let mut list = div()
        .id("moved-parts")
        .flex()
        .flex_col()
        .gap(crate::kit::dense(8.))
        .p(crate::kit::dense(10.))
        .max_h(px(360.))
        .overflow_y_scroll()
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border));
    let line = || div().flex().items_center().gap(crate::kit::dense(6.));
    for p in &q.parts {
        let opens = p.refused.is_none() && !p.open;
        let small = |color| div().text_size(px(11.)).text_color(c(color));
        let mut part = div()
            .flex()
            .flex_col()
            .gap(crate::kit::dense(3.))
            .child(
                line()
                    .child(ic("part", 13., t.ui.text_muted))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_color(c(t.ui.text_strong))
                            .child(p.part.label.clone()),
                    )
                    .children(opens.then(|| {
                        small(t.ui.text_faint)
                            .flex_none()
                            .child(words::OPENS_IN_A_TAB.text())
                    })),
            )
            // a sentence, so it wraps under the name
            .children(p.refused.as_ref().map(|why| {
                small(t.ui.warning)
                    .pl(crate::kit::dense(19.))
                    .child(why.to_string())
            }));
        for i in &p.items {
            let far = i.from.translation().distance(i.to.translation());
            let turn = i
                .from
                .rotation()
                .angle_between(i.to.rotation())
                .to_degrees();
            let far = units.show(far, Quantity::Length);
            let by = match (&i.row, turn > 1e-3) {
                (None, _) => words::ITEM_NOT_OFFERED.text().to_owned(),
                (_, true) => {
                    words::turned_angle(units.show(turn, Quantity::Angle), far).to_string()
                }
                (_, false) => far.to_string(),
            };
            let kind = i.row.as_ref().map_or(InterfaceKind::Sketch, |r| r.kind);
            part = part.child(
                line()
                    .pl(crate::kit::dense(19.))
                    .child(ic(logic::icon(kind), 12., t.cad.interface))
                    .child(div().min_w_0().truncate().child(i.label.clone()))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_color(c(t.ui.text_faint))
                            .child(words::item_from_part(&i.source.label).to_string()),
                    )
                    .child(div().flex_none().text_color(c(t.ui.text_muted)).child(by)),
            );
        }
        list = list.child(part);
    }
    let any = q.parts.iter().any(|p| p.refused.is_none());
    let card = div()
        .id("moved-question")
        .w(crate::kit::dense(440.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(12.))
        .p(crate::kit::dense(18.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 10., 32.))
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(c(t.ui.text))
        .child(
            div()
                .min_w_0()
                .text_size(px(14.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::update_all_items(&moved.len()).to_string()),
        )
        .child(
            div()
                .min_w_0()
                .text_color(c(t.ui.text_muted))
                .child(words::parts_moved(&cad_words::and_list(&moved)).to_string()),
        )
        .child(list)
        .children(any.then(|| {
            div()
                .min_w_0()
                .text_color(c(t.ui.text_faint))
                .child(words::PARTS_ARE_NOT_SAVED.text())
        }))
        .child(
            line()
                .child(div().flex_1())
                .child(crate::file_views::button(
                    state,
                    t,
                    "moved-not-now".into(),
                    words::NOT_NOW.text(),
                    Some(words::ESC.text()),
                    false,
                    ("interface.update_moved", json!({ "update": false })),
                ))
                .children(any.then(|| {
                    crate::file_views::button(
                        state,
                        t,
                        "moved-update".into(),
                        words::UPDATE_ALL.text(),
                        Some("↵"),
                        true,
                        ("interface.update_moved", json!({ "update": true })),
                    )
                })),
        );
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
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card),
    )
}

/// What the rows under it are.
fn caption(t: &Theme, text: cad_words::Msg) -> AnyElement {
    div()
        .flex_none()
        .pl(px(26.))
        .pr(px(8.))
        .pt(px(4.))
        .truncate()
        .text_size(px(11.))
        .text_color(c(t.ui.text_faint))
        .child(text.text())
        .into_any_element()
}

fn suffix(t: &Theme, text: String, warn: bool) -> AnyElement {
    div()
        .flex_none()
        .text_size(px(11.))
        .text_color(c(if warn { t.ui.warning } else { t.ui.text_faint }))
        .child(text)
        .into_any_element()
}

/// Whether a click on a row adds it to what is selected: Shift or ⌘ held.
fn extends(ev: &gpui::ClickEvent) -> bool {
    ev.modifiers().shift || crate::shell::primary(ev.modifiers())
}

/// A row of the part's own sketch or plane: a click selects it, a right-click
/// opens what its interface offers of it, and pointed at it lights in the view.
fn own_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    r: TreeRow,
    name: &ObjectName,
    target: String,
) -> AnyElement {
    let (hover, menu, click) = (
        state_entity.clone(),
        state_entity.clone(),
        state_entity.clone(),
    );
    let (hover_name, menu_name) = (name.clone(), name.clone());
    let click_name = name.to_string();
    tree_row(state_entity, t, r)
        .on_hover(move |on, _, cx| {
            hover.update(cx, |s, cx| {
                let changed = match on {
                    true => s.set_hover(Some(hover_name.clone())),
                    false => s.leave_hover(&hover_name),
                };
                if changed {
                    cx.notify();
                }
            });
        })
        .on_click(move |ev, window, cx| {
            command(
                &click,
                "selection.set",
                json!({ "object": click_name, "extend": extends(ev) }),
            )(ev, window, cx);
        })
        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            menu.update(cx, |s, cx| {
                s.open_interface_menu(&menu_name, at);
                cx.notify();
            });
        })
        .named(|| target)
        .into_any_element()
}
