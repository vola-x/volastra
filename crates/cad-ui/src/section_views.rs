//! Section views in the view and the Outliner: the pill at the top of the view while a section is on and
//! its tool closed (Sectioned, Save where it is not saved, Exit), as
//! Isolate's pill is; and the Outliner's Sections, a part's and an
//! assembly's, a row for each saved section: a double-click shows it, a
//! right-click opens its menu (Activate, Edit, Rename, Delete). The tool's
//! card is `evaluate_panels::section_tool`; the logic `app_section_views`.

use crate::app_state::AppState;
use crate::app_state::section_app::FOLDED_KEY;
use crate::drawing_panels::{TreeRow, tree_row};
use crate::kit::{c, command, ic};
use crate::part_state::PartField;
use crate::targets::Named as _;
use cad_core::ids::ObjectName;
use cad_core::section_views::SectionMode;
use cad_words::ui::section_views as words;
use gpui::{
    AnyElement, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::{Value, json};

/// The pill in the view's banners (`view_banners`) while a section is on and its tool is
/// closed: Sectioned, the saved section's name where it is one, Save where
/// it is not, and Exit.
pub fn pill(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let d = state.active()?;
    d.evaluate.section.as_ref()?;
    if d.section_tool_open() {
        return None;
    }
    let kept = d.kept_showing().and_then(|id| d.kept_sections.get(id));
    let button = |id: &'static str, label: &'static str, cmd: &'static str| {
        let el = crate::controls::small_button(id, t, label, true).on_click(command(
            state_entity,
            cmd,
            Value::Null,
        ));
        crate::kit::unless_refused(id, cmd, el, t)
    };
    let mut row = div()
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
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::SECTIONED.text()),
        );
    if let Some(k) = kept {
        row = row.child(
            div()
                .max_w(px(220.))
                .truncate()
                .text_color(c(t.ui.text_muted))
                .child(k.name.clone()),
        );
    }
    // a Precise cut, worked out by the engine
    let failed = crate::section_cut::shown(d).map_or(0, |m| m.failed.len());
    if crate::section_cut::cutting(d) {
        row = row.child(
            div()
                .text_color(c(t.ui.text_muted))
                .child(words::CUTTING.text()),
        );
    } else if let Some(why) = crate::section_cut::refused(d) {
        row = row.child(
            div()
                .max_w(px(320.))
                .truncate()
                .text_color(c(t.ui.error))
                .child(why.to_string()),
        );
    } else if failed > 0 {
        row = row.child(
            div()
                .text_color(c(t.ui.warning))
                .child(words::n_body_not_cut(failed).to_string()),
        );
    }
    if kept.is_none() {
        row = row.child(button(
            "section-save",
            words::SAVE.text(),
            "evaluate.section_save",
        ));
    }
    row = row.child(button(
        "section-exit",
        words::EXIT.text(),
        "evaluate.section_exit",
    ));
    Some(row.region(|| "section-pill".into()).into_any_element())
}

/// The Outliner's Sections: a heading that folds them, with their count,
/// then a row for each saved section. None while there are none.
pub fn outliner_rows(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return vec![];
    };
    if d.kept_sections.is_empty() {
        return vec![];
    }
    let pane_w = state.panel_w.get();
    let key = FOLDED_KEY.to_owned();
    let folded = d.expanded.contains(&ObjectName::from(FOLDED_KEY));
    let mut folder = TreeRow::new(
        "o-sections".into(),
        0,
        ic("section-view", 13., t.ui.text_muted).into_any_element(),
        words::SECTIONS.text().into(),
    );
    folder.chevron = Some((folded, "tree.toggle", json!({ "object": key })));
    folder.meta = Some(
        div()
            .child(d.kept_sections.sections.len().to_string())
            .into_any_element(),
    );
    folder.pane_w = pane_w;
    let mut out = vec![
        tree_row(state_entity, t, folder)
            .on_click(command(
                state_entity,
                "tree.toggle",
                json!({ "object": key }),
            ))
            .named(|| "sections".into())
            .into_any_element(),
    ];
    if folded {
        return out;
    }
    let showing = d.kept_showing();
    let editing = d.evaluate.section_tool.as_ref().and_then(|x| x.editing);
    for k in &d.kept_sections.sections {
        let id = k.id;
        let lost = d.kept_section_lost(k);
        let mut r = TreeRow::new(
            format!("o-section-{id}"),
            1,
            ic(
                if lost { "warn" } else { "section-view" },
                13.,
                if lost { t.ui.warning } else { t.ui.text_muted },
            )
            .into_any_element(),
            k.name.clone(),
        );
        r.selected = showing == Some(id) || editing == Some(id);
        r.pane_w = pane_w;
        r.renaming = d
            .pane
            .typing
            .as_ref()
            .filter(|e| e.target == PartField::SectionName(id))
            .map(|e| e.buf.clone());
        if r.renaming.is_some() {
            r.probe = Some(crate::part_panels::edit_probe(d));
            r.rename_buf = Some(crate::field_mouse::part_buf());
        }
        let note = if lost {
            Some(words::PLANE_MISSING.text())
        } else if k.mode == SectionMode::Precise {
            Some(words::PRECISE.text())
        } else {
            None
        };
        if let Some(note) = note {
            r.suffix = vec![
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_faint))
                    .child(note)
                    .into_any_element(),
            ];
        }
        let st = state_entity.clone();
        let menu = state_entity.clone();
        let name = format!("section/{}", k.name);
        out.push(
            tree_row(state_entity, t, r)
                // a double-click shows it
                .on_click(move |ev, _, cx| {
                    st.update(cx, |s, cx| {
                        s.commit_typing();
                        if ev.click_count() >= 2 {
                            s.run("evaluate.section_activate", json!({ "section": id }));
                        }
                        cx.notify();
                    });
                })
                .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                    menu.update(cx, |s, cx| {
                        s.open_section_menu(id, at);
                        cx.notify();
                    });
                })
                .named(|| name)
                .into_any_element(),
        );
    }
    out
}
