//! The Configurations panel and the Configuration table.
//!
//! The panel is the part's list: a radio lit on the configuration showing,
//! ★ on the default (☆ on a hovered row makes it the default), + for a new
//! one, which is a row with an empty name box (Enter with a name makes it,
//! a copy of the one showing; Esc or no name drops it). A click shows a
//! configuration, a double-click renames it, a right-click offers its menu.
//!
//! The table is the one place a value per configuration is changed: down
//! (a row per configuration, the default, for families) or across (a
//! column each). Only what varies is in it: the variables that vary, each
//! cell an ordinary value field taking an expression, and the features
//! some configuration leaves out, each cell a tick. Its other side,
//! Properties, has a column per property, each cell what it comes to in
//! that configuration, faint where it is the model's. State and commands:
//! `app_configurations.rs`.

use crate::app_state::configurations::TableSide;
use crate::app_state::{AppState, OpenDocument};
use crate::controls::{Segment, Tone};
use crate::display_states_view::radio;
use crate::drawing_panels::{TreeRow, tree_row};
use crate::kit::{Tooltip, c, command, dense, ic};
use crate::part_state::PartField;
use crate::targets::Named as _;
use crate::variables_panel::{error_line, field, heading, icon_or_wait};
use cad_core::document::Configuration;
use cad_core::expr;
use cad_core::ids::ConfigurationId;
use cad_core::properties::{Group, Kind, PropertyState};
use cad_protocol::methods::configuration as pc;
use cad_theme::Theme;
use cad_words::ui::configurations_view as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::json;
use std::collections::BTreeMap;

const DEFAULT_TIP: cad_words::Msg = words::THE_DEFAULT_THUMBNAILS_AND_WHAT_A;

/// A line of faint text under the list: what the panel is for, or what a
/// new row waits for.
fn hint(t: &Theme, text: impl Into<gpui::SharedString>) -> Div {
    div()
        .px(dense(10.))
        .py(dense(6.))
        .text_size(px(11.5))
        .line_height(px(16.))
        .text_color(c(t.ui.text_faint))
        .child(text.into())
}

/// How a configuration stands, after its name: nothing while it is built
/// as the part now is, a clock for one out of date (built when shown or
/// used), the error's mark for one whose features fail there.
/// A configuration made to show something, not a product: its row's mark, what it means in its tooltip.
fn display_mark(t: &Theme, key: &str, cfg: &Configuration) -> Option<AnyElement> {
    if !cfg.display_only {
        return None;
    }
    let theme = t.clone();
    let tip = words::DISPLAY_ONLY_NO_PART_NUMBER.text().to_owned();
    Some(
        div()
            .id(gpui::SharedString::from(format!("{key}-display")))
            .flex_none()
            .size(dense(18.))
            .flex()
            .items_center()
            .justify_center()
            .child(ic("image", 12., t.ui.text_muted))
            .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
            .into_any_element(),
    )
}

fn status_mark(t: &Theme, key: &str, cfg: &Configuration, assembly: bool) -> Option<AnyElement> {
    use cad_core::document::ConfigurationStatus as S;
    let (icon, colour, tip) = match cfg.status? {
        S::Built => return None,
        // an assembly builds nothing: it stands as the parts it uses do
        S::OutOfDate if assembly => (
            "clock",
            t.ui.text_faint,
            words::name_uses_a_configuration_of_a(&cfg.name).to_string(),
        ),
        S::OutOfDate => (
            "clock",
            t.ui.text_faint,
            words::name_is_out_of_date_built(&cfg.name).to_string(),
        ),
        S::Fails if assembly => (
            "error-circle",
            t.ui.error,
            words::name_uses_a_configuration_of_a_2(&cfg.name).to_string(),
        ),
        S::Fails => (
            "error-circle",
            t.ui.error,
            words::features_fail_in_name_show_it(&cfg.name).to_string(),
        ),
    };
    let theme = t.clone();
    Some(
        div()
            .id(gpui::SharedString::from(format!("{key}-status")))
            .flex_none()
            .size(dense(18.))
            .flex()
            .items_center()
            .justify_center()
            .child(ic(icon, 12., colour))
            .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
            .into_any_element(),
    )
}

fn star(
    t: &Theme,
    key: &str,
    default: bool,
    id: ConfigurationId,
    st: &Entity<AppState>,
) -> AnyElement {
    let theme = t.clone();
    let cell = div()
        .id(gpui::SharedString::from(format!("{key}-default")))
        .flex_none()
        .size(dense(20.))
        .flex()
        .items_center()
        .justify_center();
    if default {
        return cell
            .child(ic("star-fill", 13., t.ui.text_muted))
            .tooltip(move |_, cx| Tooltip::view(DEFAULT_TIP.text(), None, &theme, cx))
            .into_any_element();
    }
    let hover = t.ui.bg_elevated;
    let el = cell
        .rounded(crate::kit::radius(4.))
        .hover(move |s| s.bg(c(hover)))
        .child(ic("star", 13., t.ui.text_muted))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(command(
            st,
            "configuration.make_default",
            json!({ "id": id.0 }),
        ))
        .tooltip(move |_, cx| Tooltip::view(words::MAKE_THE_DEFAULT.text(), None, &theme, cx));
    crate::kit::unless_refused(
        format!("{key}-default"),
        "configuration.make_default",
        el,
        t,
    )
    .into_any_element()
}

/// The Configurations panel.
pub fn panel(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return div().into_any_element();
    };
    let typing = d.pane.typing.as_ref();
    let pane_w = state.panel_w.get();
    let mut list = div().flex().flex_col().pb(dense(8.)).child(
        div()
            .flex()
            .items_center()
            .h(dense(28.))
            .pl(dense(8.))
            .pr(dense(2.))
            .child(heading(t, words::CONFIGURATIONS.text()))
            .child(icon_or_wait(
                state_entity,
                state,
                "cfg-new".into(),
                "plus",
                15.,
                words::NEW_CONFIGURATION_A_COPY_OF_THE.text().into(),
                "configuration.new",
                json!(null),
                false,
            )),
    );
    let all = d.configurations();
    if all.is_empty() {
        // one, and nothing said of it: it is named once there is a second
        let mut r = TreeRow::new(
            "cfg-only".into(),
            0,
            radio(t, true),
            crate::app_state::configurations::ONLY_NAME.into(),
        );
        r.pane_w = pane_w;
        r.suffix.push(
            div()
                .flex_none()
                .size(dense(20.))
                .flex()
                .items_center()
                .justify_center()
                .child(ic("star-fill", 13., t.ui.text_muted))
                .into_any_element(),
        );
        list = list.child(tree_row(state_entity, t, r));
    }
    for cfg in all {
        let id = cfg.id;
        let key = format!("cfg-{}", id.0);
        let mut r = TreeRow::new(key.clone(), 0, radio(t, cfg.showing), cfg.name.clone());
        r.pane_w = pane_w;
        r.renaming = typing
            .filter(|e| e.target == PartField::ConfigurationName(id))
            .map(|e| e.buf.clone());
        if r.renaming.is_some() {
            r.probe = Some(crate::part_panels::edit_probe(d));
            r.rename_buf = Some(crate::field_mouse::part_buf());
        }
        r.suffix.extend(display_mark(t, &key, cfg));
        r.suffix
            .extend(status_mark(t, &key, cfg, d.state.assembly.is_some()));
        if cfg.default {
            r.suffix.push(star(t, &key, true, id, state_entity));
        } else {
            r.actions = vec![star(t, &key, false, id, state_entity)];
            r.actions_w = 22.0;
        }
        let st = state_entity.clone();
        let menu = state_entity.clone();
        list = list.child(
            tree_row(state_entity, t, r)
                .on_click(move |ev, _, cx| {
                    st.update(cx, |s, cx| {
                        s.commit_typing();
                        if ev.click_count() >= 2 {
                            s.run("configuration.rename", json!({ "id": id.0 }));
                        } else {
                            s.run("configuration.show", json!({ "id": id.0 }));
                        }
                        cx.notify();
                    })
                })
                .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                    cx.stop_propagation();
                    let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                    menu.update(cx, |s, cx| {
                        s.open_configuration_menu(id, at);
                        cx.notify();
                    });
                }),
        );
    }
    if let Some(e) = typing.filter(|e| e.target == PartField::NewConfiguration) {
        let mut r = TreeRow::new("cfg-new-row".into(), 0, radio(t, false), String::new());
        r.pane_w = pane_w;
        r.renaming = Some(e.buf.clone());
        r.probe = Some(crate::part_panels::edit_probe(d));
        r.rename_buf = Some(crate::field_mouse::part_buf());
        let of = d
            .configuration_showing()
            .map(|c| c.name.as_str())
            .unwrap_or(crate::app_state::configurations::ONLY_NAME);
        list = list.child(tree_row(state_entity, t, r));
        list = match d.pane.name_error.clone() {
            Some(why) => list.child(error_line(t, crate::kit::Said::said(&why))),
            None => list.child(hint(
                t,
                words::name_the_new_configuration_a_copy(&of).to_string(),
            )),
        };
    } else if !d.many_configurations() {
        list = list
            .child(hint(
                t,
                if d.state.assembly.is_some() {
                    words::WITH_A_SECOND_CONFIGURATION_A_COMPONENT.text()
                } else {
                    words::WITH_A_SECOND_CONFIGURATION_A_VARIABLE.text()
                },
            ))
            .child(crate::variables_panel::empty_button(
                state_entity,
                state,
                "cfg-new-empty",
                words::NEW_CONFIGURATION.text(),
                "configuration.new",
                json!(null),
            ));
    } else {
        let theme = t.clone();
        let shown = state.panel_showing(crate::docks::PanelId::ConfigurationTable);
        let label = match shown {
            true => words::HIDE_CONFIGURATION_TABLE.text(),
            false => words::SHOW_CONFIGURATION_TABLE.text(),
        };
        list = list.child(
            div().flex().px(dense(10.)).pt(dense(10.)).child(
                crate::controls::small_button("cfg-open-table", t, label, true)
                    .flex_1()
                    .h(dense(28.))
                    .justify_center()
                    .bg(c(t.ui.bg_elevated))
                    .on_click(command(
                        state_entity,
                        "configuration.table",
                        json!({ "hide": shown }),
                    ))
                    .tooltip(move |_, cx| {
                        Tooltip::view(
                            words::WHAT_VARIES_IN_EACH_CONFIGURATION_AND.text(),
                            None,
                            &theme,
                            cx,
                        )
                    }),
            ),
        );
    }
    let (pane, scroll) = crate::controls::scroll_y("part-configurations-scroll");
    crate::controls::with_thumb(pane.flex_1().min_h_0().child(list), scroll, true, t)
        .into_any_element()
}

/// The status bar's word for the configuration showing (named there and
/// nowhere in the view); a click opens the list to show another, and the
/// table. Nothing for a part with one.
pub fn status_item(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let d = state.active().filter(|d| d.many_configurations())?;
    // a merge has tabs for them
    if state.merging().is_some() {
        return None;
    }
    let showing = d.configuration_showing()?;
    let st = state_entity.clone();
    let theme = t.clone();
    let hover = t.ui.text;
    Some(
        div()
            .id("status-configuration")
            .flex_none()
            .flex()
            .items_center()
            .gap(dense(5.))
            .cursor_pointer()
            .hover(move |s| s.text_color(c(hover)))
            .child(ic("dock-configurations", 13., t.ui.text_muted))
            .child(showing.name.clone())
            .child(ic("chevron-up", 10., t.ui.text_faint))
            .on_click(move |ev, _, cx| {
                let at = (f32::from(ev.position().x), f32::from(ev.position().y));
                st.update(cx, |s, cx| {
                    s.open_configurations_menu(at);
                    cx.notify();
                })
            })
            // not over the list it opens
            .when(state.menu.is_none(), |el| {
                el.tooltip(move |_, cx| {
                    Tooltip::view(
                        words::THE_CONFIGURATION_SHOWING_A_CLICK_SHOWS.text(),
                        None,
                        &theme,
                        cx,
                    )
                })
            })
            .named(|| "status/configuration".into())
            .into_any_element(),
    )
}

// ------------------------------------------------------------- the table

const FIRST_W: f32 = 170.;
const CELL_W: f32 = 124.;
const ROW_H: f32 = 28.;

/// A cell's box: its width, the grid's lines.
fn cell(t: &Theme, w: f32) -> Div {
    div()
        .flex_none()
        .w(dense(w))
        .h(dense(ROW_H))
        .px(dense(8.))
        .flex()
        .items_center()
        .gap(dense(6.))
        .overflow_hidden()
        .border_r_1()
        .border_b_1()
        .border_color(c(t.ui.border))
}

fn head_text(t: &Theme, text: String, mono: bool) -> Div {
    let d = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(px(12.))
        .text_color(c(t.ui.text_muted))
        .child(text);
    if mono {
        d.font_family(crate::assets::MONO)
    } else {
        d
    }
}

/// A configuration's heading: its radio and name, ★ on the default; a
/// click shows it, a right-click offers its menu.
fn config_head(
    st: &Entity<AppState>,
    t: &Theme,
    cfg: &Configuration,
    w: f32,
    assembly: bool,
    marks: bool,
) -> AnyElement {
    let id = cfg.id;
    let show = st.clone();
    let menu = st.clone();
    let hover = t.ui.bg_hover;
    let mut head = cell(t, w)
        .id(gpui::SharedString::from(format!("cfgt-head-{}", id.0)))
        .hover(move |s| s.bg(c(hover)))
        .child(radio(t, cfg.showing))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .text_color(c(if cfg.showing {
                    t.ui.text_strong
                } else {
                    t.ui.text
                }))
                .child(cfg.name.clone()),
        );
    // the Properties side has no status: a property builds nothing
    if marks {
        head = head.children(status_mark(
            t,
            &format!("cfgt-head-{}", id.0),
            cfg,
            assembly,
        ));
    }
    if cfg.default {
        head = head.child(ic("star-fill", 11., t.ui.text_faint));
    }
    let theme = t.clone();
    let name = cfg.name.clone();
    let showing = cfg.showing;
    head.on_click(move |_, _, cx| {
        show.update(cx, |s, cx| {
            s.commit_typing();
            s.run("configuration.show", json!({ "id": id.0 }));
            cx.notify();
        })
    })
    .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
        cx.stop_propagation();
        let at = (f32::from(ev.position.x), f32::from(ev.position.y));
        menu.update(cx, |s, cx| {
            s.open_configuration_head_menu(id, at);
            cx.notify();
        });
    })
    .tooltip(move |_, cx| {
        let tip = if showing {
            words::name_is_showing(&name).to_string()
        } else {
            words::show_name(&name).to_string()
        };
        Tooltip::view(tip, None, &theme, cx)
    })
    .into_any_element()
}

/// The Configuration table's cells, for Tab (`tab_order`).
const TABLE_FORM: &str = "configurations";

/// What a variable is in one configuration: its value (an expression of
/// others before it, their names coloured), or the field while typed in.
fn value_cell(
    st: &Entity<AppState>,
    state: &AppState,
    d: &OpenDocument,
    id: ConfigurationId,
    name: &str,
    v: &pc::Cell,
    kind: expr::Kind,
) -> AnyElement {
    let t = &state.theme;
    let target = PartField::ConfigurationValue {
        id,
        variable: name.to_owned(),
    };
    d.pane.tab_order.add(
        TABLE_FORM,
        target.clone(),
        "configuration.edit_value",
        json!({ "id": id.0, "variable": name }),
    );
    if let Some(e) = d.pane.typing.as_ref().filter(|e| e.target == target) {
        return cell(t, CELL_W)
            .px(dense(3.))
            .child(field(st, state, t, &e.buf, true))
            .into_any_element();
    }
    let bound = expr::parse(&v.expression).is_ok_and(|e| e.is_bound());
    let hover = t.ui.bg_hover;
    let mut out = cell(t, CELL_W)
        .id(gpui::SharedString::from(format!("cfgt-{}-{name}", id.0)))
        .cursor(gpui::CursorStyle::IBeam)
        .hover(move |s| s.bg(c(hover)))
        .font_family(crate::assets::MONO)
        .text_size(px(12.));
    if bound {
        out = out.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c(t.ui.text))
                .child(crate::expression_view::shown(
                    t,
                    &d.units
                        .typed_variable(&v.expression, &cad_core::units::Vars(state.variables())),
                    state.variables(),
                )),
        );
    }
    let shown = match &v.error {
        Some(_) => "—".to_owned(),
        None => d.units.show(v.value, kind.into()).to_string(),
    };
    out = out.child(
        div()
            .flex_none()
            .text_color(c(if v.error.is_some() {
                t.ui.error
            } else if bound {
                t.ui.text_muted
            } else {
                t.ui.text
            }))
            .child(shown),
    );
    let run = st.clone();
    let variable = name.to_owned();
    let key = format!("cfgt-{}-{name}", id.0);
    let out = out.on_click(move |_, _, cx| {
        run.update(cx, |s, cx| {
            s.run(
                "configuration.edit_value",
                json!({ "id": id.0, "variable": variable }),
            );
            cx.notify();
        })
    });
    let out = crate::kit::unless_refused(key, "configuration.edit_value", out, t);
    match v.error.clone() {
        Some(why) => {
            let theme = t.clone();
            out.tooltip(move |_, cx| Tooltip::view(why.to_string(), None, &theme, cx))
                .into_any_element()
        }
        None => out.into_any_element(),
    }
}

/// Whether a feature is in one configuration: a tick, a click changing it.
fn tick_cell(
    st: &Entity<AppState>,
    t: &Theme,
    id: ConfigurationId,
    feature: &cad_core::ids::ObjectName,
    label: &str,
    left_out: bool,
) -> AnyElement {
    let hover = t.ui.bg_hover;
    let mut b = div()
        .flex_none()
        .size(dense(15.))
        .rounded(crate::kit::radius(4.))
        .border_1()
        .flex()
        .items_center()
        .justify_center();
    b = if left_out {
        b.border_color(c(t.ui.text_faint))
    } else {
        b.border_color(c(t.ui.accent))
            .bg(c(t.ui.accent))
            .child(ic("check", 11., t.ui.accent_fg))
    };
    let theme = t.clone();
    let tip = if left_out {
        words::label_is_suppressed_in_this_configuration(&label).to_string()
    } else {
        words::label_is_in_this_configuration_click(&label).to_string()
    };
    let el = cell(t, CELL_W)
        .id(gpui::SharedString::from(format!(
            "cfgt-{}-f-{feature}",
            id.0
        )))
        .hover(move |s| s.bg(c(hover)))
        .child(b)
        .child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(if left_out {
                    words::SUPPRESSED.text()
                } else {
                    ""
                }),
        )
        .on_click(command(
            st,
            "configuration.leave_out",
            json!({ "id": id.0, "features": [feature.as_str()], "left_out": !left_out }),
        ))
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
    crate::kit::unless_refused(
        format!("cfgt-{}-f-{feature}", id.0),
        "configuration.leave_out",
        el,
        t,
    )
    .into_any_element()
}

/// A body's material in one configuration: its name, or "No material"; a
/// click lists the materials to give it there.
fn material_cell(
    st: &Entity<AppState>,
    t: &Theme,
    id: ConfigurationId,
    body: &cad_core::ids::ObjectName,
    material: Option<&str>,
) -> AnyElement {
    let hover = t.ui.bg_hover;
    let open = st.clone();
    let body_id = body.clone();
    let el = cell(t, CELL_W)
        .id(gpui::SharedString::from(format!("cfgt-{}-m-{body}", id.0)))
        .cursor_pointer()
        .hover(move |s| s.bg(c(hover)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(c(if material.is_some() {
                    t.ui.text
                } else {
                    t.ui.text_faint
                }))
                .child(material.unwrap_or(words::NO_MATERIAL.text()).to_owned()),
        )
        .child(ic("chevron-down", 9., t.ui.text_faint))
        .on_click(move |ev, _, cx| {
            let at = (f32::from(ev.position().x), f32::from(ev.position().y));
            let body = body_id.clone();
            open.update(cx, |s, cx| {
                s.open_material_menu(id, body, at);
                cx.notify();
            })
        });
    crate::kit::unless_refused(
        format!("cfgt-{}-m-{body}", id.0),
        "configuration.set_material",
        el,
        t,
    )
    .into_any_element()
}

/// A body's heading where its material varies: the materials' mark and
/// the body's name.
fn material_head(t: &Theme, label: &str, w: f32) -> AnyElement {
    let theme = t.clone();
    let tip = words::label_s_material_in_each_configuration(&label).to_string();
    cell(t, w)
        .id(gpui::SharedString::from(format!("cfgt-mh-{label}")))
        .child(ic("dock-materials", 12., t.ui.text_faint))
        .child(head_text(t, label.to_owned(), false))
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .into_any_element()
}

/// A variable's heading: its name; lit while it is the row asked for.
fn var_head(t: &Theme, d: &OpenDocument, name: &str, w: f32) -> AnyElement {
    let on = d.pane.configuration_row.as_deref() == Some(name);
    let mut h = cell(t, w).child(head_text(t, name.to_owned(), true));
    if on {
        h = h.bg(c(t.ui.bg_selected));
    }
    h.into_any_element()
}

/// A feature's heading; in an assembly a component's or a mate's.
fn feature_head(
    t: &Theme,
    d: &OpenDocument,
    name: &cad_core::ids::ObjectName,
    label: &str,
    w: f32,
) -> AnyElement {
    let icon = match &d.state.assembly {
        Some(a) if a.mate(name).is_some() => "mate",
        Some(a) => match a.component(name) {
            Some(c) if c.sub.is_some() => "start-assembly",
            _ => "part",
        },
        None => "dock-features",
    };
    cell(t, w)
        .child(ic(icon, 12., t.ui.text_faint))
        .child(head_text(t, label.to_owned(), false))
        .into_any_element()
}

/// A component's heading where the configuration of its part it uses
/// varies.
fn use_head(t: &Theme, label: &str, w: f32) -> AnyElement {
    let theme = t.clone();
    let tip = words::which_configuration_of_its_part_label(&label).to_string();
    cell(t, w)
        .id(gpui::SharedString::from(format!("cfgt-uh-{label}")))
        .child(ic("dock-configurations", 12., t.ui.text_faint))
        .child(head_text(t, label.to_owned(), false))
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .into_any_element()
}

/// Which configuration of its part a component uses in one of the
/// assembly's: its name ("Default · 60 mm" for the part's default); a
/// click lists the part's to pick from.
fn use_cell(
    st: &Entity<AppState>,
    t: &Theme,
    id: ConfigurationId,
    row: &pc::UseRow,
    uses: Option<ConfigurationId>,
) -> AnyElement {
    let named = uses.and_then(|u| row.choices.iter().find(|c| c.id == u));
    // names one its part no longer has: the part's default stands in
    let lost = uses.is_some() && named.is_none();
    let text = match named {
        Some(c) => c.name.clone(),
        None if lost => words::MISSING_CONFIGURATION.text().to_owned(),
        None => match row.choices.iter().find(|c| c.default) {
            Some(c) => words::default_name(&c.name).to_string(),
            None => words::DEFAULT.text().to_owned(),
        },
    };
    let hover = t.ui.bg_hover;
    let open = st.clone();
    let component = row.component.clone();
    cell(t, CELL_W)
        .id(gpui::SharedString::from(format!(
            "cfgt-{}-u-{}",
            id.0, row.component
        )))
        .cursor_pointer()
        .hover(move |s| s.bg(c(hover)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(c(if lost {
                    t.ui.warning
                } else if named.is_some() {
                    t.ui.text
                } else {
                    t.ui.text_muted
                }))
                .child(text),
        )
        .child(ic("chevron-down", 9., t.ui.text_faint))
        .on_click(move |ev, _, cx| {
            let at = (f32::from(ev.position().x), f32::from(ev.position().y));
            let component = component.clone();
            open.update(cx, |s, cx| {
                s.open_use_cell_menu(id, component, at);
                cx.notify();
            })
        })
        .into_any_element()
}

/// A property's column: a text's wider, for what it
/// comes to.
fn property_w(p: &PropertyState) -> f32 {
    match p.property.kind {
        Kind::Text => 190.,
        _ => CELL_W,
    }
}

/// A property's heading: its name, a `*` after a required one, lit while
/// a cell of it has no value; lit while it is the column asked for.
fn property_head(
    t: &Theme,
    d: &OpenDocument,
    p: &PropertyState,
    missing: bool,
    w: f32,
) -> AnyElement {
    let q = &p.property;
    let mut h = cell(t, w)
        .id(gpui::SharedString::from(format!("cfgt-ph-{}", q.key)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .child(head_text(t, q.shown_name().to_owned(), false).flex_initial())
                .children(q.required.then(|| {
                    div()
                        .flex_none()
                        .ml(px(2.))
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(c(if missing {
                            t.ui.warning
                        } else {
                            t.ui.text_muted
                        }))
                        .child("*")
                })),
        );
    if d.pane.configuration_column.as_deref() == Some(q.key.as_str()) {
        h = h.bg(c(t.ui.bg_selected));
    }
    let theme = t.clone();
    let tip = match (q.required, missing) {
        (true, true) => words::name_required_and_not_set_in(&q.shown_name()).to_string(),
        (true, false) => words::name_required(&q.shown_name()).to_string(),
        _ => cad_words::app::clauses(&q.shown_name(), &q.kind.label()).to_string(),
    };
    h.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .into_any_element()
}

/// The groups' headings over the columns going down (Core properties,
/// Template properties, Model properties), each over its columns.
fn group_heads(t: &Theme, props: &[&PropertyState]) -> AnyElement {
    let mut row = div().flex_none().flex().child(
        div()
            .flex_none()
            .w(dense(FIRST_W))
            .h(dense(24.))
            .border_r_1()
            .border_color(c(t.ui.border)),
    );
    let mut k = 0;
    while k < props.len() {
        let g = props[k].property.group;
        let n = props[k..]
            .iter()
            .take_while(|p| p.property.group == g)
            .count();
        let w: f32 = props[k..k + n].iter().map(|p| property_w(p)).sum();
        row = row.child(
            div()
                .flex_none()
                .w(dense(w))
                .h(dense(24.))
                .px(dense(8.))
                .flex()
                .items_end()
                .pb(dense(3.))
                .border_r_1()
                .border_color(c(t.ui.border))
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_faint))
                .child(group_name(g)),
        );
        k += n;
    }
    row.into_any_element()
}

fn group_name(g: Group) -> &'static str {
    match g {
        Group::Core => words::CORE_PROPERTIES.text(),
        Group::Template => words::TEMPLATE_PROPERTIES.text(),
        Group::Model => words::MODEL_PROPERTIES.text(),
    }
}

/// A property in one configuration: what it comes to there, faint where it
/// is the model's (the same in every configuration), as typed where it is
/// the configuration's own; ringed while a required one has none. A text
/// or a number is typed in (typing gives the configuration its own, an
/// empty one is the model's again), a Choice's menu picks, a Yes or No's
/// tick turns; a right-click offers the model's value again.
#[allow(clippy::too_many_arguments)]
fn property_cell(
    st: &Entity<AppState>,
    state: &AppState,
    d: &OpenDocument,
    id: ConfigurationId,
    p: &PropertyState,
    own: &str,
    shown: &str,
    w: f32,
) -> AnyElement {
    let t = &state.theme;
    let key = p.property.key.clone();
    let target = PartField::ConfigurationProperty {
        id,
        property: key.clone(),
    };
    // a Choice is picked and a Yes or No ticked, never typed
    if matches!(p.property.kind, Kind::Text | Kind::Number { .. }) {
        d.pane.tab_order.add(
            TABLE_FORM,
            target.clone(),
            "configuration.edit_property",
            json!({ "id": id.0, "property": key }),
        );
    }
    if let Some(e) = d.pane.typing.as_ref().filter(|e| e.target == target) {
        let text = p.property.kind == Kind::Text;
        return cell(t, w)
            .px(dense(3.))
            .child(crate::properties_panel::field(
                st,
                state,
                t,
                &e.buf,
                text,
                "cfgt-prop-field",
            ))
            .into_any_element();
    }
    let mine = !own.is_empty();
    let missing = p.property.required && shown.trim().is_empty();
    let hover = t.ui.bg_hover;
    let tone = if mine { t.ui.text } else { t.ui.text_faint };
    let mut out = cell(t, w)
        .id(gpui::SharedString::from(format!("cfgt-{}-p-{key}", id.0)))
        .hover(move |s| s.bg(c(hover)));
    if missing {
        out = out.child(
            div()
                .flex_1()
                .min_w_0()
                .h(dense(20.))
                .px(dense(6.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(5.))
                .border_1()
                .border_color(c(t.ui.warning))
                .text_size(px(11.5))
                .text_color(c(t.ui.warning))
                .child(words::REQUIRED.text()),
        );
    }
    let menu = st.clone();
    let menu_key = key.clone();
    let out = match p.property.kind {
        Kind::YesNo => {
            let on = shown == cad_core::properties::YES_SHOWN;
            let mut b = div()
                .flex_none()
                .size(dense(15.))
                .rounded(crate::kit::radius(4.))
                .border_1()
                .flex()
                .items_center()
                .justify_center();
            b = if on {
                b.border_color(c(t.ui.accent)).bg(c(t.ui.accent)).child(ic(
                    "check",
                    11.,
                    t.ui.accent_fg,
                ))
            } else {
                b.border_color(c(t.ui.border_strong))
            };
            // the model's: faint, as its text is
            if !mine {
                b = b.opacity(0.45);
            }
            let to = if on { "no" } else { "yes" };
            let out = if missing { out } else { out.child(b) };
            out.cursor_pointer()
                .children(
                    (!missing && shown == cad_core::properties::NO_SHOWN).then(|| {
                        div()
                            .text_size(px(11.5))
                            .text_color(c(tone))
                            .child(words::NO.text())
                    }),
                )
                .on_click(command(
                    st,
                    "configuration.set_property",
                    json!({ "id": id.0, "property": key, "value": to }),
                ))
        }
        Kind::Choice { .. } => {
            let open = st.clone();
            let choice_key = key.clone();
            let out = if missing {
                out
            } else {
                out.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(c(tone))
                        .child(shown.to_owned()),
                )
            };
            out.cursor_pointer()
                .child(ic("chevron-down", 9., t.ui.text_faint))
                .on_click(move |ev, _, cx| {
                    let at = (f32::from(ev.position().x), f32::from(ev.position().y));
                    open.update(cx, |s, cx| {
                        s.open_configuration_choices(id, &choice_key, at);
                        cx.notify();
                    })
                })
        }
        Kind::Text | Kind::Number { .. } => {
            let out = if missing {
                out
            } else {
                out.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(c(tone))
                        .child(shown.to_owned()),
                )
            };
            out.cursor(gpui::CursorStyle::IBeam).on_click(command(
                st,
                "configuration.edit_property",
                json!({ "id": id.0, "property": key }),
            ))
        }
    };
    let theme = t.clone();
    let tip = if mine {
        words::set_for_this_configuration_own(&own).to_string()
    } else {
        words::THE_MODELS_VALUE_THE_SAME_IN.text().to_owned()
    };
    let id_key = format!("cfgt-{}-p-{menu_key}", id.0);
    let out = crate::kit::unless_refused(id_key, "configuration.set_property", out, t);
    out.on_mouse_down(MouseButton::Right, move |ev, _, cx| {
        cx.stop_propagation();
        let at = (f32::from(ev.position.x), f32::from(ev.position.y));
        menu.update(cx, |s, cx| {
            s.open_configuration_property_menu(id, &menu_key, at);
            cx.notify();
        });
    })
    .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
    .into_any_element()
}

/// The table's search: the configurations whose name or part number has
/// what is typed are the ones listed; Esc empties it.
fn search_box(st: &Entity<AppState>, state: &AppState, d: &OpenDocument) -> AnyElement {
    let t = &state.theme;
    let typing = d
        .pane
        .typing
        .as_ref()
        .filter(|e| e.target == PartField::ConfigurationSearch);
    let query = d.pane.configuration_search.clone();
    let mut b = div()
        .id("cfgt-search")
        .flex_none()
        .w(dense(190.))
        .h(dense(24.))
        .px(dense(6.))
        .flex()
        .items_center()
        .gap(dense(5.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if typing.is_some() {
            t.ui.border_focus
        } else {
            t.ui.border
        }))
        .text_size(px(12.))
        .cursor(gpui::CursorStyle::IBeam)
        .child(ic("search", 12., t.ui.text_faint));
    b = match typing {
        Some(e) => b.child(
            field(st, state, t, &e.buf, false)
                .border_0()
                .bg(c(t.ui.bg_base)),
        ),
        None => b
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(c(if query.is_empty() {
                        t.ui.text_faint
                    } else {
                        t.ui.text
                    }))
                    .child(if query.is_empty() {
                        words::SEARCH_CONFIGURATIONS.text().to_owned()
                    } else {
                        query.clone()
                    }),
            )
            .on_click(command(st, "configuration.search", json!(null))),
    };
    if typing.is_none() && !query.is_empty() {
        b = b.child(
            div()
                .id("cfgt-search-clear")
                .flex_none()
                .cursor_pointer()
                .child(ic("x", 10., t.ui.text_faint))
                .on_click(command(st, "configuration.search", json!({ "text": "" }))),
        );
    }
    b.region(|| "configuration/search".to_owned())
        .into_any_element()
}

/// The Configuration table's panel.
pub fn table(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let Some(d) = state.active() else {
        return div().into_any_element();
    };
    let across = state.configuration_table_across;
    let st = state_entity.clone();
    let layout = crate::controls::segmented(
        "cfgt-layout",
        t,
        Tone::Subtle,
        vec![
            Segment::new(false, words::DOWN.text()).tip(words::A_ROW_FOR_EACH_CONFIGURATION.text()),
            Segment::new(true, words::ACROSS.text())
                .tip(words::A_COLUMN_FOR_EACH_CONFIGURATION.text()),
        ],
        Some(&across),
        move |v, _, cx| {
            st.update(cx, |s, cx| {
                s.run("configuration.table_layout", json!({ "across": v }));
                cx.notify();
            })
        },
    );
    // Variables | Properties: what shows, not a change
    let side = d.pane.configuration_side;
    let props_side = side == TableSide::Properties;
    let st = state_entity.clone();
    let sides = crate::controls::segmented(
        "cfgt-side",
        t,
        Tone::Subtle,
        vec![
            Segment::new(TableSide::Variables, words::VARIABLES.text())
                .tip(words::WHAT_VARIES_VARIABLES_FEATURES_MATERIALS.text()),
            Segment::new(TableSide::Properties, words::PROPERTIES.text())
                .tip(words::EACH_CONFIGURATIONS_PROPERTIES.text()),
        ],
        Some(&side),
        move |v, _, cx| {
            st.update(cx, |s, cx| {
                let side = match v {
                    TableSide::Variables => "variables",
                    TableSide::Properties => "properties",
                };
                s.run("configuration.table_side", json!({ "side": side }));
                cx.notify();
            })
        },
    );
    let all = d.configurations();
    let table = d.pane.configuration_table.as_ref();
    let varies = table.map_or(0, |x| {
        x.variables.len() + x.features.len() + x.materials.len() + x.uses.len()
    });
    let assembly = d.state.assembly.is_some();
    let mut said = match (all.len(), varies) {
        (0 | 1, _) => String::new(),
        _ if props_side => {
            let n = d.properties().len();
            words::count_configurations_n_properties(&all.len(), &n).to_string()
        }
        (n, 0) => words::n_configurations_nothing_varies_yet(&n).to_string(),
        (n, m) => words::n_configurations_m_rows_vary(&m, &n).to_string(),
    };
    use cad_core::document::ConfigurationStatus as S;
    let count = |s: S| all.iter().filter(|c| c.status == Some(s)).count();
    // the statuses are the Variables side's: a property builds nothing
    let (stale, fails) = if props_side {
        (0, 0)
    } else {
        (count(S::OutOfDate), count(S::Fails))
    };
    if stale > 0 {
        said.push_str(&words::stale_out_of_date(&stale).to_string());
    }
    if fails > 0 {
        said.push_str(&words::fails(&fails).to_string());
    }
    let run = state
        .configuration_builds
        .as_ref()
        .filter(|r| r.doc == d.id && !props_side);
    let rebuild: Option<AnyElement> = match run {
        Some(r) => Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(dense(8.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(format!("{}…", r.said())),
                )
                .child(crate::file_views::button(
                    state_entity,
                    t,
                    "cfgt-stop".into(),
                    words::STOP.text(),
                    None,
                    false,
                    ("configuration.stop_builds", serde_json::Value::Null),
                ))
                .into_any_element(),
        ),
        None if stale > 0 => Some(
            crate::file_views::button(
                state_entity,
                t,
                "cfgt-rebuild".into(),
                words::REBUILD_ALL.text(),
                None,
                false,
                ("configuration.rebuild_all", serde_json::Value::Null),
            )
            .into_any_element(),
        ),
        None => None,
    };
    let bar = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(dense(10.))
        .h(dense(34.))
        .px(dense(8.))
        .border_b_1()
        .border_color(c(t.ui.border))
        .child(div().flex_none().w(dense(190.)).child(sides))
        .child(div().flex_none().w(dense(150.)).child(layout))
        .children(
            d.many_configurations()
                .then(|| search_box(state_entity, state, d)),
        )
        .children(props_side.then(|| show_filter(state_entity, state, d)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(said),
        )
        // how many required values are not set, where the
        // Variables side says how its configurations stand
        .children(props_side.then(|| missing_said(t, d)).flatten())
        // no + here: a configuration is made,
        // renamed and deleted in the Configurations panel alone
        .children(rebuild);
    d.pane.tab_order.begin(TABLE_FORM);
    let body: AnyElement = match table {
        // one configuration, bodies to number: their All
        // configurations column is where a body's own is typed
        Some(x) if !d.many_configurations() && props_side && !x.bodies.is_empty() => {
            crate::controls::scroll_both("cfgt-bodies-scroll")
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(bodies_grid(state_entity, state, d, x))
                .into_any_element()
        }
        _ if !d.many_configurations() && props_side => hint(
            t,
            if assembly {
                words::THE_ASSEMBLY_HAS_ONE_CONFIGURATION_ITS.text()
            } else {
                words::THE_PART_HAS_ONE_CONFIGURATION_ITS.text()
            },
        )
        .into_any_element(),
        _ if !d.many_configurations() && assembly => {
            hint(t, words::THE_ASSEMBLY_HAS_ONE_CONFIGURATION_WITH.text()).into_any_element()
        }
        _ if !d.many_configurations() => {
            hint(t, words::THE_PART_HAS_ONE_CONFIGURATION_WITH.text()).into_any_element()
        }
        None => hint(t, words::READING.text()).into_any_element(),
        // read, and nothing varies yet: how to make something vary; the bar says that nothing does
        Some(_) if !props_side && varies == 0 && assembly => {
            hint(t, words::TO_VARY_A_VALUE_CLICK_VARY.text()).into_any_element()
        }
        Some(_) if !props_side && varies == 0 => {
            hint(t, words::TO_VARY_A_VALUE_RIGHT_CLICK.text()).into_any_element()
        }
        // every configuration's properties are always there
        Some(x) if props_side => properties_grid(state_entity, state, d, x, across),
        Some(x) => grid(state_entity, state, d, x, across),
    };
    let mut out = div()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .flex()
        .flex_col()
        .child(bar)
        .child(body);
    if let Some(why) = d.pane.configuration_error.clone() {
        out = out.child(error_line(t, crate::kit::Said::said(&why)).mt(dense(4.)));
    }
    out.into_any_element()
}

fn grid(
    st: &Entity<AppState>,
    state: &AppState,
    d: &OpenDocument,
    x: &pc::Table,
    across: bool,
) -> AnyElement {
    let t = &state.theme;
    let kinds: BTreeMap<String, expr::Kind> = crate::part_variables::rows(d)
        .into_iter()
        .map(|r| (r.name, r.kind))
        .collect();
    let kind = |n: &str| kinds.get(n).copied().unwrap_or(expr::Kind::Number);
    // the table's configurations as the part lists them
    let configs: Vec<(usize, &Configuration)> = x
        .configurations
        .iter()
        .enumerate()
        .filter_map(|(k, id)| {
            d.configurations()
                .iter()
                .find(|c| c.id == *id)
                .map(|c| (k, c))
        })
        // those the search lists
        .filter(|(_, c)| d.configuration_listed(c))
        .collect();
    if configs.is_empty() {
        return hint(
            t,
            words::no_configurations_name_or_part_number(&d.configuration_query().trim())
                .to_string(),
        )
        .into_any_element();
    }
    let line = || div().flex_none().flex();
    let corner = |text: &'static str| {
        cell(t, FIRST_W)
            .bg(c(t.ui.bg_elevated))
            .child(head_text(t, text.into(), false))
    };
    let mut rows = div().flex_none().flex().flex_col();
    if across {
        let mut head = line().child(corner(words::VARIES.text()));
        for (_, cfg) in &configs {
            head = head.child(config_head(
                st,
                t,
                cfg,
                CELL_W,
                d.state.assembly.is_some(),
                true,
            ));
        }
        rows = rows.child(head.bg(c(t.ui.bg_elevated)));
        for v in &x.variables {
            let mut r = line().child(var_head(t, d, &v.name, FIRST_W));
            for (k, cfg) in &configs {
                if let Some(cellv) = v.cells.get(*k) {
                    r = r.child(value_cell(
                        st,
                        state,
                        d,
                        cfg.id,
                        &v.name,
                        cellv,
                        kind(&v.name),
                    ));
                }
            }
            rows = rows.child(r);
        }
        for f in &x.features {
            let mut r = line().child(feature_head(t, d, &f.name, &f.label, FIRST_W));
            for (k, cfg) in &configs {
                let out = f.left_out.get(*k).copied().unwrap_or(false);
                r = r.child(tick_cell(st, t, cfg.id, &f.name, &f.label, out));
            }
            rows = rows.child(r);
        }
        for m in &x.materials {
            let mut r = line().child(material_head(t, &m.label, FIRST_W));
            for (k, cfg) in &configs {
                // by name
                let now = m
                    .cells
                    .get(*k)
                    .cloned()
                    .flatten()
                    .map(|n| d.look_name(cad_core::materials::LookKind::Material, &n));
                r = r.child(material_cell(st, t, cfg.id, &m.body, now.as_deref()));
            }
            rows = rows.child(r);
        }
        for u in &x.uses {
            let mut r = line().child(use_head(t, &u.label, FIRST_W));
            for (k, cfg) in &configs {
                r = r.child(use_cell(
                    st,
                    t,
                    cfg.id,
                    u,
                    u.cells.get(*k).copied().flatten(),
                ));
            }
            rows = rows.child(r);
        }
    } else {
        let mut head = line().child(corner(words::CONFIGURATION.text()));
        for v in &x.variables {
            head = head.child(var_head(t, d, &v.name, CELL_W));
        }
        for f in &x.features {
            head = head.child(feature_head(t, d, &f.name, &f.label, CELL_W));
        }
        for m in &x.materials {
            head = head.child(material_head(t, &m.label, CELL_W));
        }
        for u in &x.uses {
            head = head.child(use_head(t, &u.label, CELL_W));
        }
        rows = rows.child(head.bg(c(t.ui.bg_elevated)));
        for (k, cfg) in &configs {
            let mut r = line().child(config_head(
                st,
                t,
                cfg,
                FIRST_W,
                d.state.assembly.is_some(),
                true,
            ));
            for v in &x.variables {
                if let Some(cellv) = v.cells.get(*k) {
                    r = r.child(value_cell(
                        st,
                        state,
                        d,
                        cfg.id,
                        &v.name,
                        cellv,
                        kind(&v.name),
                    ));
                }
            }
            for f in &x.features {
                let out = f.left_out.get(*k).copied().unwrap_or(false);
                r = r.child(tick_cell(st, t, cfg.id, &f.name, &f.label, out));
            }
            for m in &x.materials {
                // by name
                let now = m
                    .cells
                    .get(*k)
                    .cloned()
                    .flatten()
                    .map(|n| d.look_name(cad_core::materials::LookKind::Material, &n));
                r = r.child(material_cell(st, t, cfg.id, &m.body, now.as_deref()));
            }
            for u in &x.uses {
                r = r.child(use_cell(
                    st,
                    t,
                    cfg.id,
                    u,
                    u.cells.get(*k).copied().flatten(),
                ));
            }
            if cfg.showing {
                r = r.bg(c(t.ui.bg_selected));
            }
            rows = rows.child(r);
        }
    }
    crate::controls::scroll_both("cfgt-scroll")
        .flex_1()
        .min_h_0()
        .min_w_0()
        .child(rows)
        .into_any_element()
}

/// The Properties side's Show: All, or Missing, the configurations with a
/// required value not set alone.
fn show_filter(st: &Entity<AppState>, state: &AppState, d: &OpenDocument) -> AnyElement {
    let t = &state.theme;
    let st = st.clone();
    let only = d.pane.configuration_missing_only;
    div()
        .flex_none()
        .w(dense(150.))
        .child(crate::controls::segmented(
            "cfgt-show",
            t,
            Tone::Subtle,
            vec![
                Segment::new(false, words::ALL.text()).tip(words::EVERY_CONFIGURATION.text()),
                Segment::new(true, words::MISSING.text())
                    .tip(words::THOSE_WITH_A_REQUIRED_VALUE_NOT.text()),
            ],
            Some(&only),
            move |v, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("configuration.table_show", json!({ "missing": v }));
                    cx.notify();
                })
            },
        ))
        .into_any_element()
}

/// "3 required values not set", in the warning's colour; none when every
/// one is set.
fn missing_said(t: &Theme, d: &OpenDocument) -> Option<AnyElement> {
    let n = crate::app_state::model_properties::missing_count(d);
    (n > 0).then(|| {
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(dense(6.))
            .text_size(px(12.))
            .text_color(c(t.ui.warning))
            .child(ic("warn", 12., t.ui.warning))
            .child(words::n_required_values_not_set(&n).to_string())
            .into_any_element()
    })
}

/// The table's Properties side: a column per typed property (a row each
/// going across) in its group, each cell what the property comes to in
/// that configuration.
fn properties_grid(
    st: &Entity<AppState>,
    state: &AppState,
    d: &OpenDocument,
    x: &pc::Table,
    across: bool,
) -> AnyElement {
    // each solid body's part number and description,
    // under the properties
    let bodies = (!x.bodies.is_empty()).then(|| bodies_grid(st, state, d, x));
    let t = &state.theme;
    let configs: Vec<(usize, &Configuration)> = x
        .configurations
        .iter()
        .enumerate()
        .filter_map(|(k, id)| {
            d.configurations()
                .iter()
                .find(|c| c.id == *id)
                .map(|c| (k, c))
        })
        .filter(|(_, c)| d.configuration_listed(c))
        // Show: Missing: those a required value is missing in
        .filter(|(_, c)| {
            !d.pane.configuration_missing_only
                || d.missing().iter().any(|m| m.configurations.contains(&c.id))
        })
        .collect();
    if configs.is_empty() {
        return hint(
            t,
            if d.pane.configuration_missing_only && d.configuration_query().trim().is_empty() {
                words::EVERY_REQUIRED_VALUE_IS_SET_IN.text().to_owned()
            } else {
                words::no_configurations_name_or_part_number(&d.configuration_query().trim())
                    .to_string()
            },
        )
        .into_any_element();
    }
    // the listing's order: Core, Template, Model; each with its row of the
    // table (what each configuration has of its own, what it comes to);
    // going across with Show: Missing, those missing somewhere alone
    let props: Vec<(&PropertyState, Option<&pc::PropertyRow>)> = d
        .properties()
        .iter()
        .filter(|p| {
            !(across && d.pane.configuration_missing_only)
                || d.missing().iter().any(|m| m.key == p.property.key)
        })
        .map(|p| {
            (
                p,
                x.properties.iter().find(|r| r.property == p.property.key),
            )
        })
        .collect();
    let at = |row: Option<&pc::PropertyRow>, k: usize| -> (String, String) {
        let own = row
            .and_then(|r| r.cells.get(k))
            .cloned()
            .unwrap_or_default();
        let shown = row
            .and_then(|r| r.shown.get(k))
            .cloned()
            .unwrap_or_default();
        (own, shown)
    };
    // a required column is lit while a cell of it has no value
    let missing = |p: &PropertyState, row: Option<&pc::PropertyRow>| {
        p.property.required && configs.iter().any(|(k, _)| at(row, *k).1.trim().is_empty())
    };
    let line = || div().flex_none().flex();
    let mut rows = div().flex_none().flex().flex_col();
    let assembly = d.state.assembly.is_some();
    if across {
        let mut head = line().child(cell(t, FIRST_W).bg(c(t.ui.bg_elevated)).child(head_text(
            t,
            words::PROPERTY.text().into(),
            false,
        )));
        for (_, cfg) in &configs {
            head = head.child(config_head(st, t, cfg, CELL_W + 40., assembly, false));
        }
        rows = rows.child(head.bg(c(t.ui.bg_elevated)));
        let mut group: Option<Group> = None;
        for (p, row) in &props {
            if group != Some(p.property.group) {
                group = Some(p.property.group);
                rows = rows.child(
                    line()
                        .h(dense(26.))
                        .px(dense(8.))
                        .items_end()
                        .pb(dense(3.))
                        .text_size(px(11.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_faint))
                        .child(group_name(p.property.group)),
                );
            }
            let mut r = line().child(property_head(t, d, p, missing(p, *row), FIRST_W));
            for (k, cfg) in &configs {
                let (own, shown) = at(*row, *k);
                r = r.child(property_cell(
                    st,
                    state,
                    d,
                    cfg.id,
                    p,
                    &own,
                    &shown,
                    CELL_W + 40.,
                ));
            }
            rows = rows.child(r);
        }
    } else {
        let listed: Vec<&PropertyState> = props.iter().map(|(p, _)| *p).collect();
        rows = rows.child(group_heads(t, &listed));
        let mut head = line().child(cell(t, FIRST_W).bg(c(t.ui.bg_elevated)).child(head_text(
            t,
            words::CONFIGURATION.text().into(),
            false,
        )));
        for (p, row) in &props {
            head = head.child(property_head(t, d, p, missing(p, *row), property_w(p)));
        }
        rows = rows.child(head.bg(c(t.ui.bg_elevated)));
        for (k, cfg) in &configs {
            let mut r = line().child(config_head(st, t, cfg, FIRST_W, assembly, false));
            for (p, row) in &props {
                let (own, shown) = at(*row, *k);
                r = r.child(property_cell(
                    st,
                    state,
                    d,
                    cfg.id,
                    p,
                    &own,
                    &shown,
                    property_w(p),
                ));
            }
            if cfg.showing {
                r = r.bg(c(t.ui.bg_selected));
            }
            rows = rows.child(r);
        }
    }
    crate::controls::scroll_both("cfgt-props-scroll")
        .flex_1()
        .min_h_0()
        .min_w_0()
        .child(rows)
        .children(bodies)
        .into_any_element()
}

/// The All configurations column's width.
const ALL_W: f32 = 270.;

/// The Bodies groups: a row per solid body for its part number, then for
/// its description; the All configurations column (its own rule, faint
/// where the part's stands) and a cell per configuration (what it comes to
/// there, ringed where typed for it alone, "not in" where a built
/// configuration lacks the body). A click types a cell; emptied, the rule
/// says it again.
fn bodies_grid(
    st: &Entity<AppState>,
    state: &AppState,
    d: &OpenDocument,
    x: &pc::Table,
) -> AnyElement {
    use cad_core::properties::{BodyField, BodySource};
    let t = &state.theme;
    let configs: Vec<(usize, &Configuration)> = x
        .configurations
        .iter()
        .enumerate()
        .filter_map(|(k, id)| {
            d.configurations()
                .iter()
                .find(|c| c.id == *id)
                .map(|c| (k, c))
        })
        .filter(|(_, c)| d.configuration_listed(c))
        .collect();
    let names = crate::app_state::body_numbers::rule_names(state.variables());
    let line = || div().flex_none().flex();
    let assembly = d.state.assembly.is_some();
    let mut rows = div().flex_none().flex().flex_col().mt(dense(10.));
    let mut head = line()
        .child(cell(t, FIRST_W).child(head_text(t, words::BODY.text().into(), false)))
        .child(cell(t, ALL_W).child(head_text(t, words::ALL_CONFIGURATIONS.text().into(), false)));
    for (_, cfg) in &configs {
        head = head.child(config_head(st, t, cfg, CELL_W + 40., assembly, false));
    }
    rows = rows.child(head.bg(c(t.ui.bg_elevated)));
    for field in BodyField::ALL {
        let key = match field {
            BodyField::PartNumber => "part_number",
            BodyField::Description => "description",
        };
        rows = rows.child(
            line()
                .h(dense(26.))
                .px(dense(8.))
                .items_end()
                .pb(dense(3.))
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_faint))
                .child(match field {
                    BodyField::PartNumber => words::BODIES_PART_NUMBER.text(),
                    BodyField::Description => words::BODIES_DESCRIPTION.text(),
                }),
        );
        for row in x.bodies.iter().filter(|r| r.field == field) {
            let mut r = line().child(
                cell(t, FIRST_W).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.5))
                        .text_color(c(t.ui.text))
                        .child(row.label.clone()),
                ),
            );
            // All configurations: its own rule, else the part's, faint
            let target = PartField::ConfigurationBody {
                id: None,
                body: row.body.clone(),
                field,
            };
            let all_args = json!({ "body": row.body.as_str(), "field": key });
            d.pane.tab_order.add(
                TABLE_FORM,
                target.clone(),
                "configuration.edit_body",
                all_args.clone(),
            );
            let all = match d.pane.typing.as_ref().filter(|e| e.target == target) {
                Some(e) => cell(t, ALL_W)
                    .px(dense(3.))
                    .child(field_in(st, state, t, &e.buf))
                    .into_any_element(),
                None => {
                    let own = row.all.is_some();
                    let text = row.all.clone().unwrap_or_else(|| row.rule.clone());
                    let tip = if own {
                        words::ITS_OWN_RULE_FOR_EVERY_CONFIGURATION.text()
                    } else {
                        words::THE_PARTS_RULE_TYPE_TO_GIVE.text()
                    };
                    body_cell(
                        st,
                        t,
                        format!("cfgt-body-all-{}-{key}", row.body),
                        ALL_W,
                        own,
                        BodyMark::None,
                        div()
                            .min_w_0()
                            .truncate()
                            .child(crate::expression_view::braced_shown(t, &text, &names))
                            .into_any_element(),
                        tip.into(),
                        all_args,
                    )
                }
            };
            r = r.child(all);
            for (k, cfg) in &configs {
                let target = PartField::ConfigurationBody {
                    id: Some(cfg.id),
                    body: row.body.clone(),
                    field,
                };
                let w = CELL_W + 40.;
                if let Some(e) = d.pane.typing.as_ref().filter(|e| e.target == target) {
                    d.pane.tab_order.add(
                        TABLE_FORM,
                        target,
                        "configuration.edit_body",
                        json!({ "body": row.body.as_str(), "field": key, "id": cfg.id.0 }),
                    );
                    r = r.child(
                        cell(t, w)
                            .px(dense(3.))
                            .child(field_in(st, state, t, &e.buf)),
                    );
                    continue;
                }
                if row.absent.get(*k).copied().unwrap_or(false) {
                    r = r.child(
                        cell(t, w).child(
                            div()
                                .min_w_0()
                                .truncate()
                                .italic()
                                .text_size(px(11.5))
                                .text_color(c(t.ui.text_faint))
                                .child(words::not_in_name(&cfg.name).to_string()),
                        ),
                    );
                    continue;
                }
                let Some(here) = row.cells.get(*k) else {
                    r = r.child(cell(t, w));
                    continue;
                };
                let args = json!({ "body": row.body.as_str(), "field": key, "id": cfg.id.0 });
                d.pane
                    .tab_order
                    .add(TABLE_FORM, target, "configuration.edit_body", args.clone());
                let own = here.source == BodySource::Configuration;
                let text = if here.problems.is_empty() {
                    here.shown.clone()
                } else {
                    here.problems
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(cad_words::app::REASON_SEPARATOR.text())
                };
                let tip = if own {
                    words::typed_for_name_alone_emptied_the(&cfg.name).to_string()
                } else {
                    words::from_the_part_rule_type_to(
                        &cfg.name,
                        &(if here.source == BodySource::Body {
                            "body"
                        } else {
                            "part"
                        }),
                    )
                    .to_string()
                };
                let shown = div().min_w_0().truncate().child(text).into_any_element();
                let mark = match field {
                    BodyField::PartNumber
                        if crate::app_state::body_numbers::clashes(d, &row.body, Some(cfg.id)) =>
                    {
                        BodyMark::Clash
                    }
                    BodyField::PartNumber
                        if crate::app_state::body_numbers::alike(d, &row.body) =>
                    {
                        BodyMark::Alike
                    }
                    _ => BodyMark::None,
                };
                let tip = match mark {
                    BodyMark::Clash => words::tip_bodies_of_different_shapes_are(&tip).to_string(),
                    BodyMark::Alike => words::tip_the_same_shape_in_every(&tip).to_string(),
                    BodyMark::None => tip,
                };
                r = r.child(body_cell(
                    st,
                    t,
                    format!("cfgt-body-{}-{}-{key}", cfg.id.0, row.body),
                    w,
                    own,
                    mark,
                    shown,
                    tip,
                    args,
                ));
            }
            rows = rows.child(r);
        }
    }
    rows.into_any_element()
}

/// What the checks say of a body's cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BodyMark {
    None,
    /// Its number is given to bodies of different shapes.
    Clash,
    /// The body is one shape under several numbers.
    Alike,
}

/// A body's cell at rest: faint where a rule gives it, ringed where typed
/// there; a click types it.
#[allow(clippy::too_many_arguments)]
fn body_cell(
    st: &Entity<AppState>,
    t: &Theme,
    id: String,
    w: f32,
    own: bool,
    mark: BodyMark,
    text: AnyElement,
    tip: String,
    args: serde_json::Value,
) -> AnyElement {
    let hover = t.ui.bg_hover;
    let theme = t.clone();
    let inner = div()
        .flex_1()
        .min_w_0()
        .h(dense(20.))
        .px(dense(6.))
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(crate::kit::radius(5.))
        .font_family(crate::assets::MONO)
        .text_size(px(11.))
        .gap(dense(4.))
        .text_color(c(match mark {
            BodyMark::Clash => t.ui.warning,
            _ if own => t.ui.text_strong,
            _ => t.ui.text_faint,
        }))
        .child(text);
    // the checks: a clash ringed in the warning's
    // colour, one shape under several numbers marked
    let inner = match mark {
        BodyMark::Clash => inner.border_1().border_color(c(t.ui.warning)),
        BodyMark::Alike => inner
            .child(div().flex_1())
            .child(ic("info", 11., t.ui.text_muted)),
        BodyMark::None => inner,
    };
    let inner = if own && mark != BodyMark::Clash {
        inner.border_1().border_color(c(t.ui.accent))
    } else {
        inner
    };
    let key = id.clone();
    let el = cell(t, w)
        .px(dense(4.))
        .id(gpui::SharedString::from(id))
        .hover(move |s| s.bg(c(hover)))
        .cursor(gpui::CursorStyle::IBeam)
        .child(inner)
        .on_click(command(st, "configuration.edit_body", args))
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
    crate::kit::unless_refused(key, "configuration.edit_body", el, t).into_any_element()
}

/// A body's cell being typed: the Properties panel's field, a rule's names.
fn field_in(
    st: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    buf: &crate::text_field::TextField,
) -> AnyElement {
    crate::properties_panel::field(st, state, t, buf, true, "cfgt-body-field").into_any_element()
}

/// This Part's Configurations: the document's configurations under the
/// graph, folded until its heading is clicked. Each with its part number,
/// ★ on the default, the one showing lit; a click shows it. None for a
/// document with one configuration.
pub fn pdm_section(
    st: &Entity<AppState>,
    state: &AppState,
    doc: cad_core::ids::DocId,
) -> Option<AnyElement> {
    let t = &state.theme;
    let d = state.doc(doc)?;
    let all = d.configurations();
    if all.len() < 2 {
        return None;
    }
    let open = state.pdm.view.pane_configurations;
    let hover = t.ui.bg_hover;
    let head = div()
        .id("pdm-configurations")
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(12.))
        .py(px(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(c(hover)))
        .child(ic(
            if open {
                "chevron-down"
            } else {
                "chevron-right"
            },
            10.,
            t.ui.text_faint,
        ))
        .child(crate::pdm_marks::heading(t, words::CONFIGURATIONS.text()))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(all.len().to_string()),
        )
        .on_click(command(
            st,
            "pdm.ui",
            json!({ "what": "pane_configurations" }),
        ))
        .region(|| "pdm/configurations".to_owned());
    let mut col = div().flex().flex_col().child(head);
    if open {
        for cfg in all {
            let id = cfg.id;
            let number = cfg.properties.get("part_number").cloned();
            let mut row = div()
                .id(gpui::SharedString::from(format!("pdm-cfg-{}", id.0)))
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(24.))
                .pl(px(24.))
                .pr(px(12.))
                .cursor_pointer()
                .hover(move |s| s.bg(c(hover)))
                .child(radio(t, cfg.showing))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.5))
                        .text_color(c(if cfg.showing {
                            t.ui.text_strong
                        } else {
                            t.ui.text
                        }))
                        .child(cfg.name.clone()),
                );
            if let Some(n) = number {
                row = row.child(
                    div()
                        .flex_none()
                        .max_w(px(120.))
                        .truncate()
                        .font_family(crate::assets::MONO)
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(n),
                );
            }
            if cfg.default {
                row = row.child(ic("star-fill", 11., t.ui.text_faint));
            }
            col = col.child(row.on_click(command(st, "configuration.show", json!({ "id": id.0 }))));
        }
    }
    Some(col.pb(px(4.)).into_any_element())
}
