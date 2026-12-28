//! What This Part says of an item's uses: where a part is used, or an
//! assembly's components with what each follows or is pinned to, a newer
//! release offered. Views only.

use crate::app_state::AppState;
use crate::kit::{c, command, ic};
use crate::pdm_marks::{heading, kind_icon};
use crate::targets::Named as _;
use cad_core::ids::DocId;
use cad_words::ui::pdm_refs_views as words;
use gpui::{
    AnyElement, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, div, px,
};
use pdm_protocol::{Follow, ItemId};
use serde_json::json;

/// "USED IN" (a part) or "COMPONENTS" (an assembly).
pub fn uses_section(
    state_entity: &Entity<AppState>,
    state: &AppState,
    doc: DocId,
    item: ItemId,
) -> AnyElement {
    let t = &state.theme;
    let p = &state.pdm;
    let d = state.doc(doc);
    let assembly = d.is_some_and(|d| d.state.assembly.is_some());
    let mut col = div().flex().flex_col().px(px(12.)).py(px(8.)).gap(px(2.));
    if assembly {
        col = col.child(div().pb(px(4.)).child(heading(t, words::COMPONENTS.text())));
        let comps = d
            .map(|d| crate::pdm_refs::components(state, d))
            .unwrap_or_default();
        if comps.is_empty() {
            col = col.child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_faint))
                    .child(words::NO_COMPONENTS_FROM_IMBREX_YET.text()),
            );
        }
        for comp in comps {
            col = col.child(crate::pdm_refs_views::component_row(
                state_entity,
                state,
                doc,
                &comp,
            ));
        }
        return col.into_any_element();
    }
    col = col.child(div().pb(px(4.)).child(heading(t, words::USED_IN.text())));
    let uses = p
        .details
        .get(&item)
        .map(|d| d.uses.clone())
        .unwrap_or_default();
    if uses.is_empty() {
        col = col.child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(words::USED_NOWHERE_YET.text()),
        );
    }
    for u in uses {
        let (icon, words) = match u.reference.follows {
            Some(Follow::Main) => ("follow", words::FOLLOWS_MAIN.text().to_owned()),
            Some(Follow::Branch(_)) => ("follow", words::FOLLOWS_A_BRANCH.text().to_owned()),
            None => {
                let label = p
                    .details
                    .get(&item)
                    .and_then(|d| d.version(u.reference.version))
                    .map(|v| {
                        v.revisions
                            .iter()
                            .max_by_key(|r| r.at)
                            .map(|r| words::uses_label(&r.label).to_string())
                            .unwrap_or_else(|| words::uses_v_number(&v.number).to_string())
                    })
                    .unwrap_or_else(|| words::PINNED.text().into());
                ("pin", label)
            }
        };
        // which of its configurations: "80 mm ×2 · follows main"
        let words = match crate::pdm_refs::used_configurations(state, item, &u) {
            Some(which) => cad_words::app::clauses(&which, &words).to_string(),
            None => words,
        };
        let (icon, words) = match crate::pdm_interfaces::used_words(&u) {
            Some(which) => ("sketch", which),
            None => (icon, words),
        };
        let uid = u.item;
        col = col.child(
            div()
                .id(gpui::SharedString::from(format!(
                    "pdm-pane-used-{}",
                    u.branch.0
                )))
                .h(px(26.))
                .px(px(4.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(crate::kit::radius(5.))
                .cursor_pointer()
                .hover(|x| x.bg(c(t.ui.bg_hover)))
                .child(ic(kind_icon(u.kind), 12., t.ui.text_faint))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text))
                        .child(u.title.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(ic(icon, 11., t.ui.text_faint))
                        .child(words),
                )
                .on_click(command(
                    state_entity,
                    "pdm.open_item",
                    json!({ "item": uid }),
                )),
        );
    }
    col.into_any_element()
}

/// A component in This Assembly: its part, what it follows or is pinned
/// to (and a newer release, ↑); opened, what that means and a newer
/// release to use. Another version is chosen from its mark in the tree
/// alone (`component_mark`), never here (one place for it).
pub fn component_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    doc: DocId,
    comp: &crate::pdm_refs::ComponentRef,
) -> AnyElement {
    let t = &state.theme;
    let p = &state.pdm;
    let item = comp.link.item;
    let detail = p.details.get(&item);
    let v = detail.and_then(|d| d.version(comp.link.version));
    let rev = v
        .and_then(|v| v.revisions.iter().max_by_key(|r| r.at))
        .cloned();
    let (icon, words) = match comp.follows() {
        Some(_) => (
            "follow",
            v.map(|v| format!("v{}", v.number)).unwrap_or_default(),
        ),
        None => (
            "pin",
            rev.as_ref()
                .map(|r| r.label.clone())
                .or_else(|| v.map(|v| format!("v{}", v.number)))
                .unwrap_or_default(),
        ),
    };
    // a release newer than the one pinned
    let newer = match (&rev, p.summary(item).and_then(|s| s.main.clone())) {
        (Some(r), Some(m)) if comp.follows().is_none() && m.version != r.version && m.at > r.at => {
            Some(m)
        }
        _ => None,
    };
    let open = p.view.pane_reference == Some(item);
    let title = p
        .summary(item)
        .map(|s| s.title.clone())
        .unwrap_or_else(|| comp.label.clone());
    let mut row = div()
        .id(gpui::SharedString::from(format!(
            "pdm-pane-comp-{}",
            item.0
        )))
        .h(px(26.))
        .px(px(4.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(crate::kit::radius(5.))
        .cursor_pointer()
        .child(ic("part", 12., t.ui.text_faint))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(title),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(ic(icon, 11., t.ui.text_faint))
                .child(words)
                .children(newer.as_ref().map(|m| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .text_color(c(t.pdm.newer))
                        .child(ic("newer", 11., t.pdm.newer))
                        .child(m.label.clone())
                })),
        )
        .on_click(command(
            state_entity,
            "pdm.ui",
            json!({ "what": "pane_reference", "item": item }),
        ));
    row = if open {
        row.bg(c(t.ui.bg_selected))
    } else {
        row.hover(|x| x.bg(c(t.ui.bg_hover)))
    };
    let mut col = div().flex().flex_col().child(row);
    if open {
        let note = match (&newer, comp.follows()) {
            (Some(m), _) => words::label_released_now_ms_message(
                &m.label,
                &(detail
                    .and_then(|d| d.version(m.version))
                    .map(|v| format!(": \u{201c}{}\u{201d}", v.message))
                    .unwrap_or_default()),
                &(crate::pdm_time::day(m.at, crate::pdm_time::now_ms())),
            )
            .to_string(),
            (None, Some(Follow::Main)) => words::FOLLOWS_MAIN_ALWAYS_THE_LATEST_PRODUCTION
                .text()
                .into(),
            (None, Some(Follow::Branch(_))) => {
                words::FOLLOWS_ITS_BRANCHS_LATEST_COMMIT_WHILE.text().into()
            }
            (None, None) => words::PINNED_TO_THIS_VERSION.text().into(),
        };
        let names: Vec<String> = comp.names.iter().map(|n| n.to_string()).collect();
        let use_newer = newer.as_ref().map(|m| {
            div()
                .flex()
                .gap(px(6.))
                .pl(px(24.))
                .pb(px(6.))
                .child(crate::pdm_marks::btn(
                    state_entity,
                    t,
                    "pdm-ref-use-newer",
                    words::use_label(&m.label).to_string(),
                    None,
                    crate::pdm_marks::Btn::Outline,
                    "pdm.reference_move_to_release",
                    json!({ "doc": doc.0, "item": item, "components": names }),
                ))
        });
        col = col
            .child(
                div()
                    .pl(px(24.))
                    .pr(px(4.))
                    .py(px(4.))
                    .text_size(px(11.))
                    .line_height(px(15.))
                    .text_color(c(t.ui.text_muted))
                    .child(note),
            )
            .children(use_newer);
    }
    col.into_any_element()
}

/// A component's mark at the end of its tree row: ↻ and the version it
/// follows, or the pin and the release or version it is pinned to, and a
/// newer release (↑B) in its colour. A click opens its reference.
pub fn component_mark(
    state_entity: &Entity<AppState>,
    state: &AppState,
    doc: DocId,
    name: &cad_core::ids::ObjectName,
    refs: &[crate::pdm_refs::ComponentRef],
) -> Option<AnyElement> {
    let t = &state.theme;
    let r = refs.iter().find(|r| r.names.contains(name))?;
    let p = &state.pdm;
    let v = p
        .details
        .get(&r.link.item)
        .and_then(|d| d.version(r.link.version));
    let (icon, words) = match r.follows() {
        Some(_) => (
            "follow",
            v.map(|v| format!("v{}", v.number)).unwrap_or_default(),
        ),
        None => (
            "pin",
            v.and_then(|v| v.revisions.iter().max_by_key(|x| x.at))
                .map(|x| x.label.clone())
                .or_else(|| v.map(|v| format!("v{}", v.number)))
                .unwrap_or_default(),
        ),
    };
    let newer = crate::pdm_refs::newer_release(state, r);
    let open = matches!(
        &p.view.popover,
        Some(crate::pdm_dialogs::Popover::Reference { doc: d, components, .. })
            if *d == doc && components.contains(name)
    );
    let st = state_entity.clone();
    let item = r.link.item;
    let names: Vec<String> = r.names.iter().map(|n| n.to_string()).collect();
    let mut el = div()
        .id(gpui::SharedString::from(format!("pdm-ref-mark-{name}")))
        .h(px(18.))
        .px(px(4.))
        .flex()
        .items_center()
        .gap(px(3.))
        .rounded(crate::kit::radius(4.))
        .cursor_pointer()
        .text_size(px(11.))
        .text_color(c(t.ui.text_muted))
        .child(ic(icon, 10., t.ui.text_muted))
        .child(words)
        .children(newer.map(|m| {
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .pl(px(3.))
                .text_color(c(t.pdm.newer))
                .child(ic("newer", 10., t.pdm.newer))
                .child(m.label)
        }))
        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            let at = [f32::from(ev.position.x), f32::from(ev.position.y)];
            st.update(cx, |s, cx| {
                s.run(
                    "pdm.ui",
                    json!({ "what": "reference", "doc": doc.0, "item": item, "components": names, "at": at }),
                );
                cx.notify();
            });
        });
    el = if open {
        el.bg(c(t.ui.bg_selected))
    } else {
        el.hover(|x| x.bg(c(t.ui.bg_hover)))
    };
    let target = format!("ref-mark/{name}");
    Some(el.named(|| target).into_any_element())
}

/// The reference popover's card: the component, what it uses, a newer
/// release's note, and the ways it can go.
pub fn reference_card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    doc: DocId,
    item: ItemId,
    names: &[cad_core::ids::ObjectName],
) -> Option<AnyElement> {
    let t = &state.theme;
    let p = &state.pdm;
    let d = state.doc(doc)?;
    let refs = crate::pdm_refs::components(state, d);
    let r = refs
        .iter()
        .find(|r| r.link.item == item && names.iter().any(|n| r.names.contains(n)))?;
    let a = d.state.assembly.as_ref()?;
    let first = a.component(names.first()?)?;
    let label = if names.len() > 1 {
        format!("{} ×{}", first.display_name(), names.len())
    } else {
        first.display_name()
    };
    let summary = p.summary(item);
    let how = match r.follows() {
        Some(Follow::Main) => words::FOLLOWS_MAIN.text(),
        Some(Follow::Branch(_)) => words::FOLLOWS_A_BRANCH.text(),
        None => words::PINNED.text(),
    };
    let used = crate::pdm_refs::uses_words(state, r);
    let detail = p.details.get(&item);
    let newer = crate::pdm_refs::newer_release(state, r);
    let asm = d.state.label.clone();
    let mut card = div()
        .w(px(330.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(12.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 8., 24.))
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(c(t.ui.text))
        // kept from the layer behind it, which closes it
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(crate::pdm_marks::thumb(
                    t,
                    summary.map_or(pdm_protocol::ItemKind::Part, |s| s.kind),
                    30.,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(label),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .text_size(px(11.))
                                .text_color(c(t.ui.text_faint))
                                .children(summary.and_then(|s| s.number_shown()).map(|n| {
                                    let n = n.to_owned();
                                    crate::pdm_marks::mono(t, n, 10.5, t.ui.text_faint)
                                }))
                                .child(words::uses_used_how(&how, &used).to_string()),
                        ),
                ),
        );
    if let Some(m) = &newer {
        let msg = detail
            .and_then(|d| d.version(m.version))
            .map(|v| format!(": \u{201c}{}\u{201d}", v.message))
            .unwrap_or_default();
        card = card.child(
            div()
                .flex()
                .gap(px(8.))
                .p(px(8.))
                .rounded(crate::kit::radius(6.))
                .bg(c(t.pdm.newer_bg))
                .child(ic("newer", 13., t.pdm.newer))
                .child(
                    div().flex_1().min_w_0().text_size(px(11.5)).child(
                        words::label_was_released_now_ms_msg(
                            &m.label,
                            &msg,
                            &(crate::pdm_time::day(m.at, crate::pdm_time::now_ms())),
                        )
                        .to_string(),
                    ),
                ),
        );
    }
    card = card.child(heading(t, &words::asm_uses(&asm).to_string()));
    let mut list = div().flex().flex_col().gap(px(2.));
    for (i, ch) in crate::pdm_refs::choices(state, doc, r, &asm)
        .into_iter()
        .enumerate()
    {
        let st = state_entity.clone();
        let (cmd, args, more) = (ch.command, ch.args.clone(), ch.more);
        let mut row = div()
            .id(gpui::SharedString::from(format!("pdm-ref-choice-{i}")))
            .flex()
            .gap(px(9.))
            .px(px(8.))
            .py(px(7.))
            .rounded(crate::kit::radius(6.))
            .cursor_pointer()
            .child(
                div()
                    .w(px(3.))
                    .flex_none()
                    .rounded_full()
                    .bg(c(if ch.current { t.ui.accent } else { t.ui.border })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_weight(if ch.current {
                                        gpui::FontWeight::SEMIBOLD
                                    } else {
                                        gpui::FontWeight::MEDIUM
                                    })
                                    .text_color(c(t.ui.text_strong))
                                    .child(ch.label.clone()),
                            )
                            .children(ch.newer.then(|| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .text_size(px(10.5))
                                    .text_color(c(t.pdm.newer))
                                    .child(div().size(px(6.)).rounded_full().bg(c(t.pdm.newer)))
                                    .child(words::NEWER.text())
                            }))
                            .children(more.then(|| ic("chevron-right", 11., t.ui.text_faint))),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(15.))
                            .text_color(c(t.ui.text_muted))
                            .child(ch.detail.clone()),
                    ),
            )
            .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
                cx.stop_propagation();
                let mut a = args.clone();
                if more && let Some(m) = a.as_object_mut() {
                    m.insert(
                        "at".into(),
                        json!([f32::from(ev.position.x), f32::from(ev.position.y)]),
                    );
                }
                st.update(cx, |s, cx| {
                    s.run(cmd, a);
                    cx.notify();
                });
            });
        row = if ch.current {
            row.bg(c(t.ui.accent_bg))
        } else {
            row.hover(|x| x.bg(c(t.ui.bg_hover)))
        };
        list = list.child(row.named(|| format!("ref-choice/{i}")));
    }
    card = card.child(list).child(
        div()
            .text_size(px(11.))
            .line_height(px(15.))
            .text_color(c(t.ui.text_faint))
            .child(words::a_change_here_changes_asm_and(&asm).to_string()),
    );
    Some(card.into_any_element())
}

/// A drawing's model row's mark in the Models tab: what version of its
/// part it shows (↻ following, the pin, ↑ a newer release); a click opens
/// its Model Version menu.
pub fn model_mark(
    state_entity: &Entity<AppState>,
    state: &AppState,
    model: cad_drawing::model::ModelId,
) -> Option<AnyElement> {
    let t = &state.theme;
    let r = state.pdm_model_ref(model)?;
    let p = &state.pdm;
    let v = p
        .details
        .get(&r.link.item)
        .and_then(|d| d.version(r.link.version));
    let (icon, words) = match r.follows() {
        Some(_) => (
            "follow",
            v.map(|v| format!("v{}", v.number)).unwrap_or_default(),
        ),
        None => (
            "pin",
            v.and_then(|v| v.revisions.iter().max_by_key(|x| x.at))
                .map(|x| x.label.clone())
                .or_else(|| v.map(|v| format!("v{}", v.number)))
                .unwrap_or_default(),
        ),
    };
    let newer = crate::pdm_refs::newer_release(state, &r);
    let st = state_entity.clone();
    let item = r.link.item;
    Some(
        div()
            .id(gpui::SharedString::from(format!("pdm-model-mark-{}", model.0)))
            .h(px(18.))
            .px(px(4.))
            .flex()
            .items_center()
            .gap(px(3.))
            .rounded(crate::kit::radius(4.))
            .cursor_pointer()
            .hover(|x| x.bg(c(t.ui.bg_hover)))
            .text_size(px(11.))
            .text_color(c(t.ui.text_muted))
            .child(ic(icon, 10., t.ui.text_muted))
            .child(words)
            .children(newer.map(|m| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .pl(px(3.))
                    .text_color(c(t.pdm.newer))
                    .child(ic("newer", 10., t.pdm.newer))
                    .child(m.label)
            }))
            .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
                cx.stop_propagation();
                let at = [f32::from(ev.position.x), f32::from(ev.position.y)];
                st.update(cx, |s, cx| {
                    s.run(
                        "pdm.ui",
                        json!({ "what": "menu", "which": "drawing_model", "item": item, "model": model.0, "at": at }),
                    );
                    cx.notify();
                });
            })
            .into_any_element(),
    )
}
