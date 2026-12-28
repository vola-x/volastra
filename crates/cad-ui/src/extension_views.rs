//! An extension's tab drawn from the view it sent (protocol 2): the left pane's
//! tree of nodes (a flow
//! tab's simulations, analyses and reports) with their Run buttons and
//! progress; the selected node's settings floating over the view where a
//! feature's panel is (`feature_overlay`), Simple | Advanced in its
//! heading; a report or a run in the right pane; a run's progress in a
//! pill at the bottom of the view; the command bar's tabs; the legends of
//! the layers showing and a banner. The app's own controls and theme
//! tokens only: `controls::segmented` for a one-of choice,
//! `controls::switch_row` for on and off, the panels' fields and buttons;
//! data colours come from `cad_theme::data`. Every click runs a
//! command (`extension.<verb>`, `extension.input`, `extension.action` or
//! the manifest's own), so keys, the palette and scripts reach the same
//! code.

use crate::app_state::AppState;
use crate::assets::MONO;
use crate::bar_layout::{self, Metrics};
use crate::controls::{Segment, Tone, segmented};
use crate::extension_refusal::{Place, Press};
use crate::extension_refusal_views::{self as refusal_views, Side};
use crate::extension_state::{ExtTab, TreeRow, Typing, format_value, icon_path};
use crate::kit::{TextFit as _, Tooltip, c, float_shadow, ic};
use crate::targets::Named as _;
use cad_extension::protocol::{
    Align, Asked, AxisControl, BarsControl, ButtonItem, CardsControl, ChartControl, Control, Item,
    KindItem, Legend, ListControl, NoteControl, NumberControl, PaletteName, Panel, Phase,
    ProgressControl, Section, SelectControl, Size, StepState, StepsControl, TableControl,
    Tone as NoteTone, ValuesControl, VerdictsControl,
};
use cad_extension::protocol::{Mark, MarkSymbol, ScaleControl};
use cad_theme::Theme;
use cad_theme::data::{self, Palette};
use cad_words::ui::extension_views as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, PathBuilder, SharedString, StatefulInteractiveElement, Styled, Window, canvas,
    div, point, px,
};
use serde_json::{Value, json};

/// The report pane's width (one column, scrolling): Settings' (`report_pane`), dragged by its edge,
/// at the density's scale as the right pane's.
pub fn report_width(state: &AppState) -> gpui::Pixels {
    crate::kit::dense(state.settings.report_pane)
}

/// Runs a command (an extension's ids are not static, so not `kit::command`).
fn run(
    state: &Entity<AppState>,
    id: String,
    args: Value,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let state = state.clone();
    move |_, _, cx| {
        state.update(cx, |s, cx| {
            s.run(&id, args.clone());
            cx.notify();
        });
    }
}

/// A click's handler, either kind.
type Click = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App)>;

/// Runs a control's command as a click on it: the control pressed goes
/// with the request it sends, so a refusal shows by it.
fn run_pressed(
    state: &Entity<AppState>,
    press: Press,
    id: String,
    args: Value,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let state = state.clone();
    move |_, _, cx| {
        state.update(cx, |s, cx| {
            s.ext_press(press.clone());
            s.run(&id, args.clone());
            s.ext_press_done();
            cx.notify();
        });
    }
}

/// The command a button runs: the manifest's for its action, else the
/// generic one; `node`: the panel it is in.
fn action_command(
    state: &AppState,
    tab: &ExtTab,
    b: &ButtonItem,
    node: Option<&str>,
) -> (String, Value) {
    match state
        .extensions
        .host
        .manifest(&tab.extension)
        .and_then(|m| m.command_for_action(&b.action))
        .filter(|_| b.args.is_null())
    {
        Some(c) => (c.id.clone(), json!({ "node": node })),
        None => (
            "extension.action".into(),
            json!({ "action": b.action, "args": b.args, "node": node }),
        ),
    }
}

/// An icon by the extension's name for it: its own (`icons/<name>.svg` in
/// its folder) or the app's of that name.
/// In a box of its size, as `kit::ic` draws the app's, so the two lay out
/// alike; an extension's icons are one colour whatever Settings' icon
/// colours.
fn icon(tab: &ExtTab, name: &str, size: f32, color: cad_theme::Rgba) -> Div {
    div().size(crate::kit::icon_px(size)).flex_none().child(
        gpui::svg()
            .path(icon_path(&tab.extension, name))
            .size_full()
            .text_color(c(color)),
    )
}

fn stop(_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// A verdict's colour.
pub(crate) fn tone_color(t: &Theme, tone: NoteTone) -> cad_theme::Rgba {
    match tone {
        NoteTone::Good => t.ui.success,
        NoteTone::Warning => t.ui.warning,
        NoteTone::Error => t.ui.error,
        NoteTone::Muted => t.ui.text_faint,
        NoteTone::Info => t.ui.text_strong,
    }
}

// ------------------------------------------------------------ left pane

/// The left pane: the tree, full height, scrolling.
pub fn left_pane(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let Some(tab) = state.ext_tab() else {
        return div().into_any_element();
    };
    let title = if tab.view.tree.title.is_empty() {
        tab.mode_title(&state.extensions.host)
    } else {
        tab.view.tree.title.clone()
    };
    let new = tab.bar_tab().and_then(|b| b.new.clone());
    let mut head = div()
        .flex_none()
        .min_h(crate::kit::dense(40.))
        .pl(crate::kit::dense(14.))
        .pr(crate::kit::dense(8.))
        .flex()
        .items_center()
        .child(
            div()
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(title),
        );
    if let Some(new) = new.filter(|_| tab.stopped.is_none()) {
        let theme = t.clone();
        let tip = new.tip.clone().unwrap_or_else(|| new.label.clone());
        head = head.child(
            div()
                .id("ext-tree-new")
                .size(crate::kit::dense(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(6.))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic("plus", 14., t.ui.text_muted))
                .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                .on_click(run(
                    state_entity,
                    "extension.new".into(),
                    json!({ "kind": new.kind }),
                )),
        );
    }
    let (scroll, handle) =
        crate::controls::scroll_y(SharedString::from(format!("ext-tree-{}", tab.session)));
    let mut body = scroll
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(1.))
        .px(crate::kit::dense(6.))
        .pb(crate::kit::dense(10.));
    if let Some(why) = &tab.stopped {
        body = body.child(stopped_card(state_entity, state, tab, &why.render()));
    } else if !tab.opened && tab.view.tree.nodes.is_empty() {
        body = body.child(faint_line(t, words::STARTING.text()));
    } else if tab.view.tree.nodes.is_empty()
        && let Some(empty) = &tab.view.tree.empty
    {
        body = body.child(faint_line(t, empty));
    }
    for (i, row) in tab.rows().into_iter().enumerate() {
        body = body.child(tree_row(state_entity, state, tab, i, row));
    }
    div()
        .children(crate::targets::mark_region(|| "ext/tree".into()))
        .w(px(state.settings.left_pane))
        .flex_none()
        .flex()
        .flex_col()
        .bg(c(t.ui.bg_surface))
        .rounded(crate::kit::radius(10.))
        .overflow_hidden()
        .child(head)
        .child(crate::controls::with_thumb(body, handle, true, t))
        .into_any_element()
}

fn faint_line(t: &Theme, text: &str) -> Div {
    div()
        .px(crate::kit::dense(8.))
        .py(crate::kit::dense(8.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(c(t.ui.text_faint))
        .child(text.to_owned())
}

/// A small outlined button in a row (Run, Stop).
fn row_button(
    t: &Theme,
    id: SharedString,
    glyph: AnyElement,
    tip: String,
    enabled: bool,
) -> gpui::Stateful<Div> {
    let theme = t.clone();
    let el = div()
        .id(id)
        .flex_none()
        .w(crate::kit::dense(24.))
        .h(crate::kit::dense(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .child(glyph)
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .on_mouse_down(MouseButton::Left, stop);
    if enabled {
        el.cursor_pointer().hover(|s| s.bg(c(t.ui.bg_hover)))
    } else {
        el.opacity(0.45)
    }
}

/// One row of the tree: its fold, icon and name (or the name being
/// typed), its summary or headline, and Run or its progress and Stop. A
/// running row grows a bar and its step under it.
fn tree_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    index: usize,
    row: TreeRow<'_>,
) -> AnyElement {
    let t = &state.theme;
    let n = row.node;
    let selected = tab.selected() == Some(n.id.as_str());
    let running = n
        .run
        .as_ref()
        .filter(|r| r.state == Phase::Running)
        .cloned();
    let mut line = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .h(crate::kit::dense(28.))
        .pl(crate::kit::dense(6. + row.depth as f32 * 16.))
        .pr(crate::kit::dense(6.));
    // the fold
    let mut chevron = div()
        .id(("ext-tree-fold", index))
        .w(crate::kit::dense(12.))
        .flex_none()
        .flex();
    if let Some(open) = row.open {
        let st = state_entity.clone();
        let node = n.id.clone();
        chevron = chevron
            .child(ic(
                if open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                12.,
                t.ui.text_faint,
            ))
            .on_mouse_down(MouseButton::Left, stop)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                st.update(cx, |s, cx| {
                    s.run(
                        if open {
                            "extension.collapse"
                        } else {
                            "extension.expand"
                        },
                        json!({ "node": node }),
                    );
                    cx.notify();
                })
            });
    }
    // the plot the view shows lights as the selection does: a report's
    // row selected shows its first
    let showing = n.is_plot()
        && tab
            .view
            .showing_plot(tab.selected())
            .is_some_and(|p| p.id == n.id);
    // the rows the selection is under read strong; the top one's icon and a plot's report's in the accent
    let sel = tab.selected();
    let above = sel.is_some_and(|s| tab.view.ancestors(s).contains(&n.id));
    let leads = above
        && (row.depth == 0
            || sel.is_some_and(|s| {
                tab.view.parent_of(s).is_some_and(|p| p.id == n.id)
                    && tab.view.node(s).is_some_and(|x| x.is_plot())
            }));
    let icon_color = if selected || showing || leads {
        t.ui.accent
    } else if n.kind == "report" {
        t.ui.text_faint
    } else {
        t.ui.text_muted
    };
    line = line.child(chevron).child(icon(
        tab,
        n.icon.as_deref().unwrap_or("info"),
        15.,
        icon_color,
    ));
    // the name, or the name being typed (F2)
    let renaming = tab
        .typing
        .as_ref()
        .filter(|e| e.renaming() == Some(n.id.as_str()));
    line = line.child(match renaming {
        Some(e) => rename_field(state_entity, tab, t, e),
        None => div()
            .flex_1()
            .min_w_0()
            .truncate()
            .when(row.depth == 0, |d| d.font_weight(FontWeight::MEDIUM))
            .child(n.label.clone())
            .into_any_element(),
    });
    // what it says at its right
    let right = match (&running, &n.headline, &n.summary) {
        (Some(r), _, _) => r.fraction.map(|f| {
            div()
                .font_family(MONO)
                .text_size(px(11.5))
                .text_color(c(t.ui.text))
                .child(format!("{:.0}%", f * 100.0))
        }),
        (None, Some(h), _) => Some(
            div()
                .text_size(px(12.))
                .text_color(c(match h.tone {
                    NoteTone::Info => t.ui.text_muted,
                    tone => tone_color(t, tone),
                }))
                .child(h.text.clone()),
        ),
        (None, None, Some(s)) => Some(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(s.clone()),
        ),
        _ => None,
    };
    line = line.children(right.map(|r| r.flex_none().grows_to_text()));
    if let Some(r) = &n.run {
        let st = state_entity.clone();
        let node = n.id.clone();
        // a refusal of its Run or Stop stands by it
        let press = Press::new(Place::Tree, Asked::row(&n.id));
        let refused = tab.refused_at(&press);
        let pressed = move |s: &mut AppState, id: &str, node: &str| {
            s.ext_press(press.clone());
            s.run(id, json!({ "node": node }));
            s.ext_press_done();
        };
        let warned = |b: gpui::Stateful<Div>| match refused {
            Some(why) => refusal_views::warn_small(b.relative(), t).child(refusal_views::beside(
                Side::Right,
                refusal_views::card(state_entity, t, why, Some(Side::Right)),
            )),
            None => b,
        };
        match r.state {
            Phase::Idle => {
                let enabled = !r.disabled && tab.stopped.is_none();
                let glyph = match refused {
                    Some(_) => div().into_any_element(),
                    None => icon(
                        tab,
                        "play",
                        10.,
                        if enabled {
                            t.ui.accent
                        } else {
                            t.ui.text_faint
                        },
                    )
                    .into_any_element(),
                };
                let mut b = row_button(
                    t,
                    SharedString::from(format!("ext-run-{}", n.id)),
                    glyph,
                    r.tip
                        .clone()
                        .unwrap_or_else(|| words::run_label(&n.label).to_string()),
                    enabled,
                );
                if enabled {
                    b = b.on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        st.update(cx, |s, cx| {
                            pressed(s, "extension.run", &node);
                            cx.notify();
                        })
                    });
                }
                line = line.child(warned(b));
            }
            Phase::Running | Phase::Waiting => {
                if r.state == Phase::Waiting {
                    line = line.child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(c(t.ui.text_faint))
                            .child(words::WAITING.text()),
                    );
                }
                let glyph = match refused {
                    Some(_) => div().into_any_element(),
                    None => icon(tab, "stop", 10., t.ui.text).into_any_element(),
                };
                line = line.child(warned(
                    row_button(
                        t,
                        SharedString::from(format!("ext-stop-{}", n.id)),
                        glyph,
                        if r.state == Phase::Running {
                            words::stop_label(&n.label).to_string()
                        } else {
                            words::DONT_RUN_IT.text().into()
                        },
                        true,
                    )
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        st.update(cx, |s, cx| {
                            pressed(s, "extension.stop", &node);
                            cx.notify();
                        })
                    }),
                ));
            }
        }
    }
    let mut el = div()
        .id(SharedString::from(format!("ext-row-{}", n.id)))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(6.))
        .text_size(px(13.))
        .text_color(c(if selected || above {
            t.ui.text_strong
        } else {
            t.ui.text
        }))
        .child(line);
    // a run going: a thin bar and its step, under the name
    if let Some(r) = &running {
        let pad = crate::kit::dense(6. + row.depth as f32 * 16. + 12. + 6. + 15. + 6.);
        el = el.child(
            div()
                .pl(pad)
                .pr(crate::kit::dense(8.))
                .pb(crate::kit::dense(6.))
                .flex()
                .flex_col()
                .gap(crate::kit::dense(4.))
                .child(bar_track(t, r.fraction, 3.))
                .children(r.step.clone().map(|s| {
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .truncate()
                        .child(s)
                })),
        );
    }
    el = if selected {
        el.bg(c(t.ui.bg_selected))
    } else {
        el.hover(|s| s.bg(c(t.ui.bg_hover)))
    };
    let click = state_entity.clone();
    let node = n.id.clone();
    let renames = n.rename;
    el = el.on_click(move |event, _, cx| {
        click.update(cx, |s, cx| {
            if event.click_count() >= 2 && renames {
                s.run("extension.rename", json!({ "node": node }));
            } else {
                s.run("extension.select", json!({ "node": node }));
            }
            cx.notify();
        })
    });
    let menu = state_entity.clone();
    let node = n.id.clone();
    let name = format!("tree/{}", n.label);
    el.on_mouse_down(MouseButton::Right, move |ev, _, cx| {
        cx.stop_propagation();
        let at = (f32::from(ev.position.x), f32::from(ev.position.y));
        menu.update(cx, |s, cx| {
            s.open_ext_menu(&node, at);
            cx.notify();
        })
    })
    .named(|| name)
    .into_any_element()
}

/// A node's name being typed in its row.
fn rename_field(
    state_entity: &Entity<AppState>,
    tab: &ExtTab,
    t: &Theme,
    e: &Typing,
) -> AnyElement {
    let cell = tab.edit_box.clone();
    let probe = canvas(
        move |b, _, _| {
            cell.set(Some([
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            ]))
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        &e.buf.shown(),
        crate::assets::SANS,
        12.5,
        crate::field_mouse::buf(|s| s.ext_tab_mut()?.typing.as_mut().map(|e| &mut e.buf)),
        |_| {},
    );
    let el = div()
        .id("ext-rename")
        .relative()
        .flex_1()
        .min_w_0()
        .h(crate::kit::dense(22.))
        .px(crate::kit::dense(4.))
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(crate::kit::radius(4.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.accent))
        .text_color(c(t.ui.text_strong))
        .child(probe)
        .child(mouse.wrap(crate::drawing_panels::typed_text(t, &e.buf)));
    // presses in the name stay in it: the caret where it lands, a drag
    // selecting (field_mouse)
    mouse
        .on(el)
        .on_click(|_, _, cx| cx.stop_propagation())
        .into_any_element()
}

/// The card a stopped extension's tab shows, with Start Again.
fn stopped_card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    why: &str,
) -> AnyElement {
    let t = &state.theme;
    let starting = state.extensions.host.starting(&tab.extension);
    div()
        .m(crate::kit::dense(4.))
        .p(crate::kit::dense(10.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(8.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.error_bg))
        .text_size(px(12.))
        .child(
            div()
                .flex()
                .items_start()
                .gap(crate::kit::dense(6.))
                .text_color(c(t.ui.text))
                .child(ic("alert", 13., t.ui.error))
                .child(div().flex_1().min_w_0().child(why.to_owned())),
        )
        // what the extension or the system said, one click away, as the
        // tree's card has it
        .children(
            state
                .extensions
                .host
                .stopped_detail(&tab.extension)
                .map(|detail| {
                    let open = tab.stopped_details;
                    div()
                        .flex()
                        .flex_col()
                        .gap(crate::kit::dense(6.))
                        .child(
                            div()
                                .id("ext-why-details")
                                .flex()
                                .items_center()
                                .gap(crate::kit::dense(4.))
                                .text_size(px(11.5))
                                .text_color(c(t.ui.text_faint))
                                .cursor_pointer()
                                .hover(|s| s.text_color(c(t.ui.text)))
                                .child(crate::kit::ic(
                                    if open {
                                        "chevron-down"
                                    } else {
                                        "chevron-right"
                                    },
                                    12.,
                                    t.ui.text_faint,
                                ))
                                .child(words::DETAILS.text())
                                .on_click(crate::kit::command(
                                    state_entity,
                                    "extension.why_details",
                                    Value::Null,
                                )),
                        )
                        .children(open.then(|| {
                            div()
                                .min_w_0()
                                .px(crate::kit::dense(8.))
                                .py(crate::kit::dense(6.))
                                .rounded(crate::kit::radius(6.))
                                .bg(c(t.ui.bg_base))
                                .font_family(crate::assets::MONO)
                                .text_size(px(11.))
                                .line_height(px(16.))
                                .text_color(c(t.ui.text))
                                .child(detail.to_owned())
                        }))
                }),
        )
        .child(button(
            state_entity,
            t,
            tab,
            "ext-restart".into(),
            &ButtonItem {
                action: String::new(),
                label: if starting {
                    words::STARTING.text().into()
                } else {
                    words::START_AGAIN.text().into()
                },
                icon: Some("rebuild".into()),
                primary: true,
                disabled: starting,
                ..Default::default()
            },
            ("extension.restart".into(), Value::Null),
            None,
        ))
        .into_any_element()
}

// ------------------------------------------------------------ panels

/// A section: its heading over its controls. `node`: the panel's.
fn section_el(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    (place, node): (Place, Option<&str>),
    section: &Section,
    index: usize,
) -> Div {
    let t = &state.theme;
    let mut el = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(6.))
        .px(crate::kit::dense(12.))
        .pt(crate::kit::dense(10.))
        .pb(crate::kit::dense(8.));
    if index > 0 {
        el = el.border_t_1().border_color(c(t.ui.border));
    }
    // its heading: a switch (an optional group: a plot's Pressure), or its
    // title; at its right the link to the plot that shows it
    let link = section
        .plot
        .as_deref()
        .and_then(|plot| plot_link(state_entity, state, tab, plot, section.shown));
    if let Some(sw) = &section.switch {
        let mut row = switch_control(state_entity, t, node, sw)
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(c(t.ui.text_strong));
        if let Some(link) = link {
            row = row.child(link);
        }
        el = el.child(row);
    } else if section.title.is_some() || link.is_some() {
        el = el.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .min_h(crate::kit::dense(20.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_muted))
                        .child(section.title.clone().unwrap_or_default()),
                )
                .children(link),
        );
    }
    for (i, control) in section.controls.iter().enumerate() {
        el = el.child(control_el(
            state_entity,
            state,
            tab,
            (place, node),
            control,
            format!("{index}-{i}"),
        ));
    }
    el
}

fn control_el(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    (place, node): (Place, Option<&str>),
    control: &Control,
    key: String,
) -> AnyElement {
    let t = &state.theme;
    let input = |id: &str| {
        let st = state_entity.clone();
        let id = id.to_owned();
        let node = node.map(str::to_owned);
        move |value: Value, cx: &mut App| {
            st.update(cx, |s, cx| {
                s.run(
                    "extension.input",
                    json!({ "id": id, "value": value, "node": node }),
                );
                cx.notify();
            })
        }
    };
    match control {
        Control::Number(n) => labelled(t, &n.label, number(state_entity, t, tab, (place, node), n)),
        Control::Choice(ch) => {
            let send = input(&ch.id);
            let mut seg = segmented(
                SharedString::from(format!("ext-choice-{}", ch.id)),
                t,
                Tone::Subtle,
                ch.options
                    .iter()
                    .map(|o| {
                        let s = Segment::new(o.value.clone(), o.label.clone());
                        match &o.tip {
                            Some(tip) => s.tip(tip.clone()),
                            None => s,
                        }
                    })
                    .collect(),
                ch.value.as_ref(),
                // greyed: shown, never sent, as the
                // number, select and switch skip theirs
                {
                    let disabled = ch.disabled;
                    move |v, _, cx| {
                        if !disabled {
                            send(json!(v), cx)
                        }
                    }
                },
            )
            .flex_1();
            if ch.disabled {
                seg = seg.opacity(0.5);
            }
            // three or more choices, or one without a label (its section's
            // heading says it), take the panel's width, under their label
            if ch.options.len() > 2 || ch.label.is_empty() {
                return div()
                    .flex()
                    .flex_col()
                    .gap(crate::kit::dense(4.))
                    .when(!ch.label.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(t.ui.text_muted))
                                .child(ch.label.clone()),
                        )
                    })
                    .child(div().flex().child(seg))
                    .into_any_element();
            }
            labelled(t, &ch.label, seg.into_any_element())
        }
        Control::Select(sel) => labelled(t, &sel.label, select(state_entity, t, node, sel)),
        Control::Switch(sw) => switch_control(state_entity, t, node, sw).into_any_element(),
        Control::Range(r) => labelled(
            t,
            &r.label,
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(div().flex_1().min_w_0().flex().child(number(
                    state_entity,
                    t,
                    tab,
                    (place, node),
                    &r.from,
                )))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(words::TO.text()),
                )
                .child(div().flex_1().min_w_0().flex().child(number(
                    state_entity,
                    t,
                    tab,
                    (place, node),
                    &r.to,
                )))
                .into_any_element(),
        ),
        Control::Playback(p) => {
            crate::extension_motion_views::playback_control(state_entity, state, tab, p)
        }
        Control::Slider(sl) => {
            let shown = tab
                .slider
                .as_ref()
                .filter(|(id, _)| *id == sl.id)
                .map_or(sl.value, |(_, v)| *v);
            let span = (sl.max - sl.min).max(1e-12);
            let send = input(&sl.id);
            let (min, max, step) = (sl.min, sl.max, sl.step);
            let disabled = sl.disabled;
            // by where it is drawn too: a report's slider and its plot's
            // (a sweep's Angle) share an id, and a slider is held by its
            // element's id, so with one id a drag of either moved both, the
            // other's end sent last
            let slider = crate::controls::slider(
                SharedString::from(format!("ext-slider-{place:?}-{}", sl.id)),
                t,
                ((shown - sl.min) / span) as f32,
                ("", ""),
                move |f, _done, _, cx| {
                    // greyed: never sent
                    if disabled {
                        return;
                    }
                    let mut v = min + f as f64 * (max - min);
                    if let Some(s) = step.filter(|s| *s > 0.0) {
                        v = min + ((v - min) / s).round() * s;
                    }
                    send(json!(v), cx);
                },
            );
            let mut head = div()
                .flex()
                .items_center()
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(div().flex_1().child(sl.label.clone()));
            if let Some(text) = &sl.text {
                head = head.child(
                    div()
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(text.clone()),
                );
            }
            div()
                .flex()
                .flex_col()
                .gap(crate::kit::dense(2.))
                .when(sl.disabled, |d| d.opacity(0.5))
                .child(head)
                .child(slider)
                .into_any_element()
        }
        Control::Button(b) => {
            let cmd = action_command(state, tab, b, node);
            button(
                state_entity,
                t,
                tab,
                SharedString::from(format!("ext-button-{key}")),
                b,
                cmd,
                Some(Press::new(place, Asked::action(node, &b.action, &b.args))),
            )
        }
        Control::Progress(p) => progress(t, p),
        Control::Steps(s) => steps(t, s),
        Control::Values(v) => values(t, v),
        Control::Cards(k) => cards(t, k),
        Control::Bars(b) => bars(t, b),
        Control::Chart(ch) => chart(state_entity, tab, t, ch),
        Control::Table(tb) => table(t, tb),
        Control::Note(n) if n.title.is_some() => {
            // the settings' warning row: a refusal with nothing pressed
            // stands by it
            let beside = (place == Place::Settings
                && warning_row_key(tab).as_deref() == Some(key.as_str()))
            .then(|| tab.refused_beside_settings())
            .flatten();
            titled_note(state_entity, t, n, beside)
        }
        Control::Note(n) => note(t, &n.text, n.tone),
        Control::Scale(sc) => scale(state_entity, tab, t, sc, scale_width(state)),
        Control::Verdicts(v) => verdicts(state_entity, state, tab, (place, node), v),
        Control::List(l) => list(state_entity, state, tab, (place, node), l),
        Control::Axis(a) => labelled(t, &a.label, axis_field(state_entity, t, tab, node, a)),
        Control::Playhead(p) => {
            crate::extension_motion_views::playhead_control(state_entity, state, tab, p)
        }
    }
}

/// A switch (`controls::switch_row`): its row, or a section's heading.
fn switch_control(
    state_entity: &Entity<AppState>,
    t: &Theme,
    node: Option<&str>,
    sw: &cad_extension::protocol::SwitchControl,
) -> gpui::Stateful<Div> {
    let st = state_entity.clone();
    let id = sw.id.clone();
    let owner = node.map(str::to_owned);
    let disabled = sw.disabled;
    let row = crate::controls::switch_row(
        SharedString::from(format!("ext-switch-{}", sw.id)),
        t,
        sw.label.clone(),
        sw.tip.clone().map(Into::into),
        sw.value,
        move |on, _, cx| {
            if !disabled {
                st.update(cx, |s, cx| {
                    s.run(
                        "extension.input",
                        json!({ "id": id, "value": on, "node": owner }),
                    );
                    cx.notify();
                })
            }
        },
    );
    if disabled { row.opacity(0.5) } else { row }
}

/// A report section's link to the plot that shows it: "In the view" in the
/// accent while it shows; "Show in the
/// view", faint, selecting the plot, while another is selected; nothing
/// while its plot is selected with this part of it off.
fn plot_link(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    plot: &str,
    shown: bool,
) -> Option<AnyElement> {
    let t = &state.theme;
    let showing = tab.view.showing_plot(tab.selected()).map(|n| n.id.as_str()) == Some(plot);
    let label = tab.view.node(plot).map(|n| n.label.clone())?;
    if shown {
        return Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .py(px(1.))
                .rounded(crate::kit::radius(4.))
                .bg(c(t.ui.accent.with_alpha(0.16)))
                .text_size(px(11.))
                .text_color(c(t.ui.accent))
                .child(ic("eye", 12., t.ui.accent))
                .child(words::IN_THE_VIEW.text())
                .into_any_element(),
        );
    }
    if showing {
        return None;
    }
    let theme = t.clone();
    let tip = words::show_label_in_the_view(&label).to_string();
    Some(
        div()
            .id(SharedString::from(format!("ext-plot-link-{plot}")))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(6.))
            .py(px(1.))
            .rounded(crate::kit::radius(4.))
            .text_size(px(11.))
            .text_color(c(t.ui.text_faint))
            .cursor_pointer()
            .hover(|s| s.text_color(c(theme.ui.accent)).bg(c(theme.ui.bg_hover)))
            .child(ic("eye", 12., t.ui.text_faint))
            .child(words::SHOW_IN_THE_VIEW.text())
            .tooltip({
                let theme = t.clone();
                move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx)
            })
            .on_mouse_down(MouseButton::Left, stop)
            .on_click(run(
                state_entity,
                "extension.select".into(),
                json!({ "node": plot }),
            ))
            .into_any_element(),
    )
}

/// A label left of its control, as the drawing panels' rows.
pub(crate) fn labelled(t: &Theme, label: &str, control: AnyElement) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .min_h(crate::kit::dense(26.))
        .child(
            div()
                .w(crate::kit::dense(80.))
                .flex_none()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .truncate()
                .child(label.to_owned()),
        )
        .child(div().flex_1().min_w_0().flex().child(control))
        .into_any_element()
}

/// A number field: click to type, Enter or a click away keeps it; empty
/// goes back to the computed value, shown faint.
fn number(
    state_entity: &Entity<AppState>,
    t: &Theme,
    tab: &ExtTab,
    (place, node): (Place, Option<&str>),
    n: &NumberControl,
) -> AnyElement {
    if let Some(node) = node.filter(|_| !n.disabled) {
        tab.tab_order.add(
            place.form(),
            crate::extension_state::Target::Field {
                node: Some(node.to_owned()),
                id: n.id.clone(),
            },
            "extension.edit",
            json!({ "id": n.id, "node": node }),
        );
    }
    let editing = tab
        .typing
        .as_ref()
        .filter(|e| e.is_field(node.unwrap_or_default(), &n.id));
    let family: SharedString = MONO.into();
    let mut el = div()
        .id(SharedString::from(format!("ext-number-{}", n.id)))
        .relative()
        .flex_1()
        .min_w_0()
        .h(crate::kit::dense(26.))
        .flex()
        .items_center()
        .px(crate::kit::dense(8.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .text_size(px(11.5))
        .font_family(family)
        .text_color(c(t.ui.text_strong))
        .overflow_hidden()
        .cursor(gpui::CursorStyle::IBeam);
    match editing {
        Some(e) => {
            let cell = tab.edit_box.clone();
            let probe = canvas(
                move |b, _, _| {
                    cell.set(Some([
                        f32::from(b.origin.x),
                        f32::from(b.origin.y),
                        f32::from(b.size.width),
                        f32::from(b.size.height),
                    ]))
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full();
            // a press puts the caret where it lands, a drag selects
            let mouse = crate::field_mouse::Mouse::new(
                state_entity,
                &e.buf.shown(),
                MONO,
                11.5,
                crate::field_mouse::buf(|s| s.ext_tab_mut()?.typing.as_mut().map(|e| &mut e.buf)),
                |_| {},
            );
            el = el.border_color(c(t.ui.accent)).child(probe).child(
                div()
                    .flex_1()
                    .child(mouse.wrap(crate::drawing_panels::typed_text(t, &e.buf))),
            );
            el = mouse.on(el);
        }
        None => {
            let (text, faint) = match (n.value, n.placeholder) {
                (Some(v), _) => (format_value(v, n.decimals).to_string(), false),
                (None, Some(p)) => (format_value(p, n.decimals).to_string(), true),
                (None, None) => (String::new(), true),
            };
            el = el
                .border_color(c(t.ui.border))
                .when(!n.disabled, |d| {
                    d.hover(|s| s.border_color(c(t.ui.border_strong)))
                })
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_color(c(if faint {
                            t.ui.text_faint
                        } else {
                            t.ui.text_strong
                        }))
                        .child(text),
                );
            if n.disabled {
                el = el.opacity(0.5);
            } else {
                let st = state_entity.clone();
                let id = n.id.clone();
                let node = node.map(str::to_owned);
                el = el.on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    st.update(cx, |s, cx| {
                        s.commit_typing();
                        s.run("extension.edit", json!({ "id": id, "node": node }));
                        cx.notify();
                    })
                });
            }
        }
    }
    if !n.unit.is_empty() {
        el = el.child(
            div()
                .flex_none()
                .pl(crate::kit::dense(6.))
                .text_color(c(t.ui.text_faint))
                .child(n.unit.clone()),
        );
    }
    if let Some(tip) = &n.tip {
        let theme = t.clone();
        let tip = tip.clone();
        el = el.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
    }
    el.named(|| format!("number/{}", n.id)).into_any_element()
}

/// A pop-up choice: its value and a chevron; a click opens its options
/// as a menu at the pointer (`AppState::open_ext_select`).
fn select(
    state_entity: &Entity<AppState>,
    t: &Theme,
    node: Option<&str>,
    sel: &SelectControl,
) -> AnyElement {
    let shown = sel
        .options
        .iter()
        .find(|o| sel.value.as_deref() == Some(o.value.as_str()))
        .map(|o| o.label.clone())
        .unwrap_or_default();
    let faint = sel.value.as_deref() == Some("out");
    let mut el = div()
        .id(SharedString::from(format!("ext-select-{}", sel.id)))
        .flex_1()
        .min_w_0()
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
        .text_size(px(12.))
        .text_color(c(if faint {
            t.ui.text_muted
        } else {
            t.ui.text_strong
        }))
        .child(div().flex_1().min_w_0().truncate().child(shown))
        .child(ic("chevron-down", 12., t.ui.text_muted));
    if sel.disabled {
        el = el.opacity(0.5);
    } else {
        let st = state_entity.clone();
        let id = sel.id.clone();
        let node = node.map(str::to_owned);
        el = el
            .cursor_pointer()
            .hover(|s| s.border_color(c(t.ui.border_strong)))
            .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                st.update(cx, |s, cx| {
                    s.open_ext_select(node.as_deref(), &id, at);
                    cx.notify();
                })
            });
    }
    if let Some(tip) = &sel.tip {
        let theme = t.clone();
        let tip = tip.clone();
        el = el.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
    }
    el.named(|| format!("select/{}", sel.id)).into_any_element()
}

/// An axis picked in the view (a hinge): what was
/// picked, or what to pick faint; the view picks for it while its border
/// is the accent (the one the extension waits for, or a row clicked). A
/// click picks again; a click while it picks stops, as Esc does.
fn axis_field(
    state_entity: &Entity<AppState>,
    t: &Theme,
    tab: &ExtTab,
    node: Option<&str>,
    a: &AxisControl,
) -> AnyElement {
    let picking = node.is_some_and(|n| tab.axis_picking(n, &a.id));
    // the status bar says what to click
    let (text, colour) = match (&a.value, picking) {
        (Some(v), _) => (v.label.clone(), t.ui.text_strong),
        (None, true) => (words::CLICK_IN_THE_VIEW.text().to_owned(), t.ui.text),
        (None, false) => (
            a.empty
                .clone()
                .unwrap_or_else(|| words::NOT_PICKED.text().into()),
            t.ui.text_faint,
        ),
    };
    let mut el = div()
        .id(SharedString::from(format!("ext-axis-{}", a.id)))
        .flex_1()
        .min_w_0()
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if picking { t.ui.accent } else { t.ui.border }))
        .text_size(px(12.))
        .text_color(c(colour))
        .child(div().flex_1().min_w_0().truncate().child(text))
        .child(ic(
            "axis",
            13.,
            if picking {
                t.ui.accent
            } else {
                t.ui.text_muted
            },
        ));
    if a.disabled {
        el = el.opacity(0.5);
    } else {
        let st = state_entity.clone();
        let id = a.id.clone();
        let node = node.map(str::to_owned);
        el = el
            .cursor_pointer()
            .when(!picking, |d| {
                d.hover(|s| s.border_color(c(t.ui.border_strong)))
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                st.update(cx, |s, cx| {
                    if picking {
                        s.run("extension.cancel_pick", Value::Null);
                    } else {
                        s.run("extension.pick_axis", json!({ "id": id, "node": node }));
                    }
                    cx.notify();
                })
            });
    }
    if let Some(tip) = &a.tip {
        let theme = t.clone();
        let tip = tip.clone();
        el = el.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
    }
    el.into_any_element()
}

/// A panel button: primary in the accent, else plain.
fn button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    tab: &ExtTab,
    id: SharedString,
    b: &ButtonItem,
    (cmd, args): (String, Value),
    press: Option<Press>,
) -> AnyElement {
    // a refusal standing by it: the warning look, the popover beside it
    let refused = press
        .as_ref()
        .and_then(|p| tab.refused_at(p).map(|r| (p.place, r)));
    let (fg, bg) = if refused.is_some() {
        (t.ui.warning, Some(t.ui.warning_bg))
    } else if b.primary {
        (t.ui.accent_fg, Some(t.ui.accent))
    } else {
        (t.ui.text, None)
    };
    let glyph = if refused.is_some() {
        Some(ic("alert", 14., fg))
    } else {
        b.icon.as_deref().map(|i| icon(tab, i, 14., fg))
    };
    let mut el = div()
        .id(id)
        .relative()
        .h(crate::kit::dense(30.))
        .px(crate::kit::dense(12.))
        .flex()
        .items_center()
        .justify_center()
        .gap(crate::kit::dense(7.))
        .rounded(crate::kit::radius(7.))
        .text_size(px(12.5))
        .text_color(c(fg))
        .grows_to_text()
        .children(glyph)
        .child(b.label.clone());
    el = match (bg, refused.is_some()) {
        (Some(bg), true) => el.bg(c(bg)).border_1().border_color(c(t.ui.warning)),
        (Some(bg), false) => el.bg(c(bg)).font_weight(FontWeight::SEMIBOLD),
        (None, _) => el.border_1().border_color(c(t.ui.border)),
    };
    if b.disabled {
        el = el.opacity(0.5);
    } else {
        let click: Click = match press {
            Some(p) => Box::new(run_pressed(state_entity, p, cmd, args)),
            None => Box::new(run(state_entity, cmd, args)),
        };
        el = el
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, stop)
            .on_click(click)
            .hover(|s| s.opacity(0.9));
    }
    if let Some((place, r)) = refused {
        let side = Side::of(place);
        el = el.child(refusal_views::beside(
            side,
            refusal_views::card(state_entity, t, r, Some(side)),
        ));
    }
    if let Some(tip) = &b.tip {
        let theme = t.clone();
        let tip = tip.clone();
        el = el.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
    }
    el.named(|| format!("button/{}", b.label))
        .into_any_element()
}

/// A bar of how far, `h` points tall (none: how far is not known, a
/// still piece: captures must not move).
fn bar_track(t: &Theme, fraction: Option<f64>, h: f32) -> Div {
    let track = div()
        .relative()
        .h(px(h))
        .rounded_full()
        .bg(c(t.ui.bg_base))
        .overflow_hidden();
    match fraction {
        Some(f) => track.child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(gpui::relative(f.clamp(0.0, 1.0) as f32))
                .rounded_full()
                .bg(c(t.ui.accent)),
        ),
        None => track.child(
            div()
                .absolute()
                .left(gpui::relative(0.35))
                .w(gpui::relative(0.3))
                .top_0()
                .bottom_0()
                .rounded_full()
                .bg(c(t.ui.accent)),
        ),
    }
}

/// A run's steps: a tick for each done, a ring for the one going, a dot
/// for those to come.
fn steps(t: &Theme, s: &StepsControl) -> AnyElement {
    let mut el = div().flex().flex_col().gap(crate::kit::dense(4.));
    for step in &s.steps {
        let mark = match step.state {
            StepState::Done => ic("check", 13., t.ui.success).into_any_element(),
            StepState::Failed => ic("alert", 13., t.ui.error).into_any_element(),
            StepState::Running => div()
                .size(px(11.))
                .rounded_full()
                .border_2()
                .border_color(c(t.ui.accent))
                .into_any_element(),
            StepState::Waiting => div()
                .size(px(6.))
                .rounded_full()
                .bg(c(t.ui.border_strong))
                .into_any_element(),
        };
        let (label, detail) = match step.state {
            StepState::Running => (t.ui.text_strong, t.ui.text),
            StepState::Waiting => (t.ui.text_faint, t.ui.text_faint),
            _ => (t.ui.text, t.ui.text_muted),
        };
        el = el.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .min_h(crate::kit::dense(22.))
                .child(
                    div()
                        .w(px(14.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mark),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.5))
                        .text_color(c(label))
                        .child(step.label.clone()),
                )
                .children(step.detail.clone().map(|d| {
                    div()
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .text_color(c(detail))
                        .child(d)
                })),
        );
    }
    el.into_any_element()
}

/// Headline numbers, big, side by side, three to a row.
fn cards(t: &Theme, k: &CardsControl) -> AnyElement {
    let mut row = div().flex().flex_wrap().gap(crate::kit::dense(8.));
    for card in &k.cards {
        let color = match card.tone {
            NoteTone::Info => t.ui.text_strong,
            tone => tone_color(t, tone),
        };
        let mut el = div()
            .id(SharedString::from(format!("ext-card-{}", card.label)))
            .flex_1()
            .min_w(crate::kit::dense(110.))
            .px(crate::kit::dense(12.))
            .py(crate::kit::dense(10.))
            .flex()
            .flex_col()
            .gap(crate::kit::dense(2.))
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.bg_base))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(card.label.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(crate::kit::dense(4.))
                    .child(
                        div()
                            .font_family(MONO)
                            .text_size(px(20.))
                            .line_height(px(26.))
                            .text_color(c(color))
                            .child(card.value.clone()),
                    )
                    .children(card.unit.clone().map(|u| {
                        div()
                            .text_size(px(12.))
                            .text_color(c(t.ui.text_faint))
                            .child(u)
                    })),
            )
            .children(card.detail.clone().map(|d| {
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(d)
            }));
        if let Some(tip) = &card.tip {
            let theme = t.clone();
            let tip = tip.clone();
            el = el.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
        }
        row = row.child(el);
    }
    row.into_any_element()
}

/// Amounts as bars against the largest, in the first categorical colour.
fn bars(t: &Theme, b: &BarsControl) -> AnyElement {
    let top = b
        .rows
        .iter()
        .map(|r| r.value.abs())
        .fold(0.0f64, f64::max)
        .max(1e-12);
    let fill = data::categorical(0, t.variant);
    let mut el = div().flex().flex_col().gap(crate::kit::dense(5.));
    for r in &b.rows {
        el = el.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .text_size(px(12.))
                .child(
                    div()
                        .w(crate::kit::dense(96.))
                        .flex_none()
                        .text_color(c(t.ui.text))
                        .truncate()
                        .child(r.label.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .h(px(8.))
                        .rounded_full()
                        .bg(c(t.ui.bg_base))
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative((r.value.abs() / top).clamp(0.0, 1.0) as f32))
                                .rounded_full()
                                .bg(c(fill)),
                        ),
                )
                .child(
                    div()
                        .w(crate::kit::dense(72.))
                        .flex_none()
                        .flex()
                        .justify_end()
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_strong))
                        .child(r.text.clone()),
                ),
        );
    }
    el.into_any_element()
}

fn progress(t: &Theme, p: &ProgressControl) -> AnyElement {
    let track = div()
        .relative()
        .h(crate::kit::dense(6.))
        .rounded_full()
        .bg(c(t.ui.bg_selected))
        .overflow_hidden();
    let track = match p.fraction {
        Some(f) => track.child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(gpui::relative(f.clamp(0.0, 1.0) as f32))
                .rounded_full()
                .bg(c(t.ui.accent)),
        ),
        // how far is not known: a still piece (captures must not move)
        None => track.child(
            div()
                .absolute()
                .left(gpui::relative(0.35))
                .w(gpui::relative(0.3))
                .top_0()
                .bottom_0()
                .rounded_full()
                .bg(c(t.ui.accent)),
        ),
    };
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(5.))
        .child(
            div()
                .flex()
                .items_center()
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(div().flex_1().child(p.label.clone()))
                .children(p.fraction.map(|f| {
                    div()
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(format!("{:.0}%", f * 100.0))
                })),
        )
        .child(track)
        .children(p.detail.clone().map(|d| {
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(d)
        }))
        .into_any_element()
}

fn values(t: &Theme, v: &ValuesControl) -> AnyElement {
    let mut el = div().flex().flex_col().gap(crate::kit::dense(2.));
    for row in &v.rows {
        let mut value = div()
            .flex()
            .items_baseline()
            .gap(crate::kit::dense(4.))
            .grows_to_text()
            .child(
                div()
                    .font_family(MONO)
                    .text_size(px(if row.strong { 13. } else { 11.5 }))
                    .when(row.strong, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .text_color(c(t.ui.text_strong))
                    .child(row.value.clone()),
            );
        if let Some(unit) = &row.unit {
            value = value.child(
                div()
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_faint))
                    .child(unit.clone()),
            );
        }
        let mut r = div()
            .id(SharedString::from(format!("ext-value-{}", row.label)))
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .min_h(crate::kit::dense(if row.strong { 24. } else { 20. }))
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(c(if row.strong {
                        t.ui.text
                    } else {
                        t.ui.text_muted
                    }))
                    .child(row.label.clone()),
            )
            .child(value);
        if let Some(tip) = &row.tip {
            let theme = t.clone();
            let tip = tip.clone();
            r = r.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
        }
        el = el.child(r);
    }
    el.into_any_element()
}

fn note(t: &Theme, text: &str, tone: NoteTone) -> AnyElement {
    let (color, icon_name, icon_color) = match tone {
        NoteTone::Info => (t.ui.text_muted, Some("info"), t.ui.accent),
        NoteTone::Good => (t.ui.success, Some("check"), t.ui.success),
        NoteTone::Warning => (t.ui.warning, Some("alert"), t.ui.warning),
        NoteTone::Error => (t.ui.error, Some("alert"), t.ui.error),
        NoteTone::Muted => (t.ui.text_faint, None, t.ui.text_faint),
    };
    div()
        .flex()
        .items_start()
        .gap(crate::kit::dense(6.))
        .text_size(px(11.5))
        .line_height(px(16.))
        .text_color(c(color))
        .children(icon_name.map(|i| div().pt(px(2.)).child(ic(i, 12., icon_color))))
        .child(div().flex_1().min_w_0().child(text.to_owned()))
        .into_any_element()
}

fn table(t: &Theme, tb: &TableControl) -> AnyElement {
    let align = |i: usize| tb.align.get(i).copied().unwrap_or_default();
    let cell = |i: usize, text: String, head: bool| {
        let d = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(if head { 11. } else { 11.5 }))
            .text_color(c(if head { t.ui.text_faint } else { t.ui.text }));
        let d = if !head && align(i) == Align::Right {
            d.font_family(MONO)
        } else {
            d
        };
        match align(i) {
            Align::Right => d.flex().justify_end().child(text),
            Align::Left => d.child(text),
        }
    };
    let mut el = div().flex().flex_col();
    let mut head = div()
        .flex()
        .gap(crate::kit::dense(8.))
        .pb(crate::kit::dense(3.))
        .border_b_1()
        .border_color(c(t.ui.border));
    for (i, col) in tb.columns.iter().enumerate() {
        head = head.child(cell(i, col.clone(), true));
    }
    el = el.child(head);
    for row in &tb.rows {
        let mut r = div()
            .flex()
            .gap(crate::kit::dense(8.))
            .min_h(crate::kit::dense(20.))
            .items_center();
        for (i, v) in row.iter().enumerate() {
            r = r.child(cell(i, v.clone(), false));
        }
        el = el.child(r);
    }
    el.into_any_element()
}

/// The range a chart's y axis shows: from what comes after the first
/// tenth of the x range (a run's first iterations jump and would flatten
/// the rest, as solver plots show it), in log10 when `log`; a little
/// room above and below. None when there is nothing to show.
pub fn chart_range(series: &[(Vec<[f64; 2]>,)], log: bool) -> Option<(f64, f64, f64, f64)> {
    let fy = |y: f64| if log { y.max(1e-12).log10() } else { y };
    let (mut x0, mut x1) = (f64::MAX, f64::MIN);
    for (points,) in series {
        for p in points {
            x0 = x0.min(p[0]);
            x1 = x1.max(p[0]);
        }
    }
    if x0 > x1 {
        return None;
    }
    let settle = x0 + (x1 - x0) * 0.1;
    let (mut y0, mut y1) = (f64::MAX, f64::MIN);
    for (points,) in series {
        for p in points
            .iter()
            .filter(|p| p[0] >= settle || points.len() < 10)
        {
            if p[1].is_finite() {
                y0 = y0.min(fy(p[1]));
                y1 = y1.max(fy(p[1]));
            }
        }
    }
    if y0 > y1 {
        return None;
    }
    if (y1 - y0).abs() < 1e-9 {
        y0 -= 0.5;
        y1 += 0.5;
    }
    let pad = (y1 - y0) * 0.08;
    Some((x0, x1, y0 - pad, y1 + pad))
}

/// A line chart: each series in the categorical data palette's order, a
/// legend when there are several, the y axis log when asked.
fn chart(
    state_entity: &Entity<AppState>,
    tab: &ExtTab,
    t: &Theme,
    ch: &ChartControl,
) -> AnyElement {
    let variant = t.variant;
    // a motion's playhead bound to the chart: a line across at its time
    let head_at = ch
        .playhead
        .as_deref()
        .and_then(|l| crate::extension_motion_views::bound_at(tab, l));
    let head_color = c(t.ui.accent);
    let series = ch.series.clone();
    let log_y = ch.log_y;
    let grid = c(t.ui.border);
    let colors: Vec<gpui::Hsla> = (0..series.len())
        .map(|i| c(data::categorical(i, variant)))
        .collect();
    let range = chart_range(
        &series
            .iter()
            .map(|s| (s.points.clone(),))
            .collect::<Vec<_>>(),
        log_y,
    );
    // the extension's own range where it gives one (a sweep's angles
    // before they are run)
    let range = match (range, ch.x_range, ch.y_range) {
        (r, None, None) => r,
        (Some((x0, x1, y0, y1)), xr, yr) => {
            let [x0, x1] = xr.unwrap_or([x0, x1]);
            let [y0, y1] = yr.unwrap_or([y0, y1]);
            Some((x0, x1, y0, y1))
        }
        (None, Some([x0, x1]), Some([y0, y1])) => Some((x0, x1, y0, y1)),
        (None, _, _) => None,
    };
    let shade: Vec<(f64, f64, gpui::Hsla)> = ch
        .shade
        .iter()
        .map(|z| (z.from, z.to, c(tone_color(t, z.tone).with_alpha(0.18))))
        .collect();
    let mark_lines: Vec<f64> = ch.marks.iter().map(|m| m.x).collect();
    let mark_color = c(t.ui.text_muted);
    let (lo_label, hi_label) = match range {
        None => (String::new(), String::new()),
        Some((_, _, y0, y1)) if log_y => (
            format!("1e{:.0}", y0.floor()),
            format!("1e{:.0}", y1.ceil()),
        ),
        Some((_, _, y0, y1)) => (
            format_value(y0, 3).to_string(),
            format_value(y1, 3).to_string(),
        ),
    };
    let plot = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (bx, by) = (f64::from(bounds.origin.x), f64::from(bounds.origin.y));
            let (bw, bh) = (f64::from(bounds.size.width), f64::from(bounds.size.height));
            // three faint guides
            for k in 0..3 {
                let y = by + bh * (k as f64) / 2.0;
                let mut g = PathBuilder::stroke(px(1.0));
                g.move_to(point(px(bx as f32), px(y as f32)));
                g.line_to(point(px((bx + bw) as f32), px(y as f32)));
                if let Ok(p) = g.build() {
                    window.paint_path(p, grid);
                }
            }
            let Some((x0, x1, y0, y1)) = range else {
                return;
            };
            let fy = |y: f64| if log_y { y.max(1e-12).log10() } else { y };
            let sx = |x: f64| bx + (x - x0) / (x1 - x0).max(1e-12) * bw;
            // not `clamp`, which panics on a range the wrong way round or
            // NaN, and an extension says what the range is
            let sy = |y: f64| by + bh - (fy(y).max(y0).min(y1) - y0) / (y1 - y0).max(1e-12) * bh;
            // shaded bands of x under everything (where it stalls)
            for (a, b, colour) in &shade {
                let (l, r) = (sx(a.max(x0)), sx(b.min(x1)));
                if r > l {
                    let mut p = PathBuilder::fill();
                    p.add_polygon(
                        &[
                            point(px(l as f32), px(by as f32)),
                            point(px(r as f32), px(by as f32)),
                            point(px(r as f32), px((by + bh) as f32)),
                            point(px(l as f32), px((by + bh) as f32)),
                        ],
                        true,
                    );
                    if let Ok(p) = p.build() {
                        window.paint_path(p, *colour);
                    }
                }
            }
            // a mark's line across (the trim), dashed
            for x in &mark_lines {
                if *x < x0 || *x > x1 {
                    continue;
                }
                let mut g = PathBuilder::stroke(px(1.0)).dash_array(&[px(3.0), px(3.0)]);
                g.move_to(point(px(sx(*x) as f32), px(by as f32)));
                g.line_to(point(px(sx(*x) as f32), px((by + bh) as f32)));
                if let Ok(p) = g.build() {
                    window.paint_path(p, mark_color);
                }
            }
            for (i, s) in series.iter().enumerate() {
                if s.dots {
                    for p in s.points.iter().filter(|p| p[1].is_finite()) {
                        let (cx, cy) = (sx(p[0]) as f32, sy(p[1]) as f32);
                        let mut d = PathBuilder::fill();
                        d.add_polygon(&circle_points(cx, cy, 3.5, 16), true);
                        if let Ok(d) = d.build() {
                            window.paint_path(d, colors[i]);
                        }
                    }
                }
                let mut path = PathBuilder::stroke(px(1.5));
                if s.dash {
                    path = path.dash_array(&[px(5.0), px(4.0)]);
                }
                let mut started = false;
                for p in s.points.iter().filter(|p| p[1].is_finite()) {
                    let q = point(px(sx(p[0]) as f32), px(sy(p[1]) as f32));
                    if started {
                        path.line_to(q);
                    } else {
                        path.move_to(q);
                        started = true;
                    }
                }
                if started && let Ok(p) = path.build() {
                    window.paint_path(p, colors[i]);
                }
            }
            // the playhead's line, over the series
            if let Some(at) = head_at.filter(|a| (x0..=x1).contains(a)) {
                let mut g = PathBuilder::stroke(px(1.5));
                g.move_to(point(px(sx(at) as f32), px(by as f32)));
                g.line_to(point(px(sx(at) as f32), px((by + bh) as f32)));
                if let Ok(p) = g.build() {
                    window.paint_path(p, head_color);
                }
            }
        },
    )
    .w_full()
    .h(crate::kit::dense(96.));
    // bound to a playhead, the plot drags it along time
    let plot = match (&ch.playhead, range) {
        (Some(layer), Some((x0, x1, _, _))) if head_at.is_some() => {
            crate::extension_motion_views::scrub_area(
                state_entity,
                SharedString::from(format!("chart-head-{}", ch.id)),
                Some(layer.clone()),
                (x0, x1),
                div().w_full().child(plot),
            )
            .into_any_element()
        }
        _ => plot.into_any_element(),
    };
    let axis = |text: String| {
        div()
            .font_family(MONO)
            .text_size(px(10.))
            .text_color(c(t.ui.text_faint))
            .child(text)
    };
    let mut el = div().flex().flex_col().gap(crate::kit::dense(4.));
    if let Some(title) = &ch.title {
        el = el.child(
            div()
                .flex()
                .items_center()
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(div().flex_1().child(title.clone()))
                .children(ch.y_label.clone().map(|l| {
                    div()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(l)
                })),
        );
    }
    el = el.child(
        div()
            .flex()
            .gap(crate::kit::dense(6.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .h(crate::kit::dense(96.))
                    .child(axis(hi_label))
                    .child(axis(lo_label)),
            )
            .child(div().flex_1().min_w_0().child(plot)),
    );
    // a legend for two or more series: the label in text colour by its
    // swatch
    if ch.series.len() > 1 {
        let mut legend = div()
            .flex()
            .flex_wrap()
            .gap(crate::kit::dense(10.))
            .text_size(px(11.))
            .text_color(c(t.ui.text_muted));
        for (i, s) in ch.series.iter().enumerate() {
            legend = legend.child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(4.))
                    .child(if s.dash {
                        // a dashed series' swatch: two short dashes
                        div().flex().gap(px(2.)).children((0..2).map(|_| {
                            div()
                                .w(px(4.))
                                .h(px(2.))
                                .rounded_full()
                                .bg(c(data::categorical(i, variant)))
                        }))
                    } else {
                        div()
                            .w(px(10.))
                            .h(px(2.))
                            .rounded_full()
                            .bg(c(data::categorical(i, variant)))
                    })
                    .child(s.label.clone()),
            );
        }
        el = el.child(legend);
    }
    // what the marks and the shading are, in words
    let said: Vec<String> = ch
        .marks
        .iter()
        .map(|m| m.label.clone())
        .chain(ch.shade.iter().map(|z| z.label.clone()))
        .filter(|l| !l.is_empty())
        .collect();
    if !said.is_empty() {
        el = el.child(
            div()
                .text_size(px(11.))
                .text_color(c(t.ui.text_muted))
                .child(said.join(cad_words::app::CLAUSE_SEPARATOR.text())),
        );
    }
    if let Some(x) = &ch.x_label {
        el = el.child(
            div()
                .text_size(px(10.5))
                .text_color(c(t.ui.text_faint))
                .child(x.clone()),
        );
    }
    el.into_any_element()
}

/// A circle's outline as a polygon (paths have no circles).
fn circle_points(cx: f32, cy: f32, r: f32, n: usize) -> Vec<gpui::Point<gpui::Pixels>> {
    (0..n)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / n as f32;
            point(px(cx + r * a.cos()), px(cy + r * a.sin()))
        })
        .collect()
}

// --------------------------------------------------- scales

/// A scale's bar, its ticks and its labels: the bar's height, the ticks'
/// (across it), a label row's, px; the bar's width the labels are placed
/// for: the right pane's less its paddings (a scale with ticks is a
/// report's).
const SCALE_BAR: f32 = 6.;
const SCALE_TICK: f32 = 18.;
const SCALE_ROW: f32 = 15.;
/// The bar's width the labels are placed for: the report pane's less
/// its paddings, as wide as its edge was dragged.
fn scale_width(state: &AppState) -> f32 {
    f32::from(report_width(state)) - 56.
}

/// A value on a scale of toned zones: its label and verdict over a bar,
/// the zones along it where they are, a marker where the value is
/// (the static margin's band); or ticks across the bar in their tones,
/// each labelled along it, above, or below where labels crowd
/// (a speed bar), the scale's ends under it when it
/// has a unit; a line of detail.
fn scale(
    state_entity: &Entity<AppState>,
    tab: &ExtTab,
    t: &Theme,
    sc: &ScaleControl,
    scale_width: f32,
) -> AnyElement {
    let span = (sc.max - sc.min).max(1e-12);
    let at = |v: f64| ((v - sc.min) / span).clamp(0.0, 1.0) as f32;
    // a motion's playhead bound to the scale: a thumb, dragged
    // (the report's speed bar and the scrubber)
    let bound = sc
        .playhead
        .as_deref()
        .and_then(|l| crate::extension_motion_views::bound_at(tab, l).map(|v| (l, v)));
    let thumb = |v: f64, top: f32| {
        div()
            .absolute()
            .top(px(top))
            .left(gpui::relative(at(v)))
            .ml(px(-6.))
            .size(px(12.))
            .rounded_full()
            .bg(c(t.ui.text_strong))
            .border_2()
            .border_color(c(t.ui.accent))
    };
    let ticks = !sc.marks.is_empty();
    // zones under ticks are softened so the ticks read over them
    let zone_alpha = if ticks { 0.5 } else { 1.0 };
    let bar = |top: f32| {
        let mut bar = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(top))
            .h(px(SCALE_BAR + 2.))
            .rounded(px(4.))
            .overflow_hidden()
            .bg(c(t.ui.bg_base));
        for z in &sc.zones {
            let (a, b) = (at(z.from), at(z.to));
            if b > a {
                bar = bar.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(gpui::relative(a))
                        .w(gpui::relative(b - a))
                        .bg(c(tone_color(t, z.tone).with_alpha(zone_alpha))),
                );
            }
        }
        bar
    };
    let mut el = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(6.))
        .p(crate::kit::dense(10.))
        .rounded(crate::kit::radius(8.));
    el = el.bg(c(t.ui.bg_base));
    let mut head = div().flex().items_baseline().gap(px(8.));
    if !sc.label.is_empty() {
        head = head.child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(sc.label.clone()),
        );
    }
    if let Some(v) = &sc.verdict {
        head = head.child(
            div()
                .text_size(px(12.5))
                .text_color(c(tone_color(t, sc.tone)))
                .child(v.clone()),
        );
    }
    if !sc.label.is_empty() || sc.verdict.is_some() {
        el = el.child(head);
    }
    if ticks {
        // the labels along the bar, above it or below where they crowd
        let labels: Vec<String> = sc.marks.iter().map(|m| m.label.clone()).collect();
        let widths: Vec<f32> = labels
            .iter()
            .map(|l| crate::scale_labels::label_width(l))
            .collect();
        let ticks_at: Vec<f32> = sc.marks.iter().map(|m| at(m.at) * scale_width).collect();
        let placed = crate::scale_labels::place(&ticks_at, &widths, scale_width, 6.);
        let below = placed
            .iter()
            .any(|p| p.row == crate::scale_labels::Row::Below);
        let height = SCALE_ROW + SCALE_TICK + if below { SCALE_ROW } else { 0. };
        let mut stage = div()
            .relative()
            .w_full()
            .h(px(height))
            .child(bar(SCALE_ROW + 0.5 * (SCALE_TICK - SCALE_BAR) - 1.));
        for ((m, p), label) in sc.marks.iter().zip(&placed).zip(labels) {
            let color = m.tone.map_or(t.ui.accent, |tone| tone_color(t, tone));
            stage = stage
                .child(
                    div()
                        .absolute()
                        .top(px(SCALE_ROW))
                        .left(gpui::relative(at(m.at)))
                        .ml(px(-1.))
                        .w(px(2.))
                        .h(px(SCALE_TICK))
                        .rounded(px(1.))
                        .bg(c(color)),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(match p.row {
                            crate::scale_labels::Row::Above => 0.,
                            crate::scale_labels::Row::Below => SCALE_ROW + SCALE_TICK + 1.,
                        }))
                        .left(gpui::relative(p.left / scale_width))
                        .text_size(px(11.))
                        .line_height(px(SCALE_ROW - 1.))
                        .text_color(c(color))
                        .grows_to_text()
                        .child(label),
                );
        }
        // the thumb over the ticks
        if let Some((_, v)) = bound {
            stage = stage.child(thumb(v, SCALE_ROW + 0.5 * SCALE_TICK - 6.));
        }
        el = el.child(match bound {
            Some((layer, _)) => crate::extension_motion_views::scrub_area(
                state_entity,
                SharedString::from(format!("scale-head-{layer}")),
                Some(layer.to_owned()),
                (sc.min, sc.max),
                stage,
            )
            .into_any_element(),
            None => stage.into_any_element(),
        });
    } else {
        let mut track = div().relative().w_full().h(px(14.)).child(bar(3.));
        if let Some(v) = sc.value {
            track = track.child(
                div()
                    .absolute()
                    .top_0()
                    .left(gpui::relative(at(v)))
                    .ml(px(-1.5))
                    .w(px(3.))
                    .h(px(14.))
                    .rounded(px(1.5))
                    .bg(c(t.ui.text_strong))
                    .border_1()
                    .border_color(c(t.ui.bg_elevated)),
            );
        }
        el = el.child(track);
    }
    if let Some(unit) = &sc.unit {
        let end =
            |v: f64| cad_words::Shown::new(((v * 100.).round() / 100.).to_string()).to_string();
        el = el.child(
            div()
                .flex()
                .font_family(MONO)
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(end(sc.min))
                .child(div().flex_1())
                .child(format!("{} {unit}", end(sc.max))),
        );
    }
    if let Some(d) = &sc.detail {
        el = el.child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(d.clone()),
        );
    }
    match &sc.tip {
        Some(tip) => {
            let (tip, theme) = (tip.clone(), t.clone());
            div()
                .id(SharedString::from(format!("scale-{}", sc.label)))
                .child(el)
                .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                .into_any_element()
        }
        None => el.into_any_element(),
    }
}

// --------------------------------------------------- verdicts

/// Rows of verdicts, as the ReportFlight board has a flight report's
/// stability and flight modes: the label, then the verdict's word on a
/// badge in its tone (or, without a word, a dot in it), then what it
/// means.
fn verdicts(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    (place, node): (Place, Option<&str>),
    v: &VerdictsControl,
) -> AnyElement {
    let t = &state.theme;
    let mut col = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(6.))
        .px(crate::kit::dense(2.));
    for (i, row) in v.rows.iter().enumerate() {
        let color = tone_color(t, row.tone);
        let sign = match &row.verdict {
            Some(word) => div()
                .flex_none()
                .px(px(6.))
                .rounded(px(4.))
                .bg(c(color))
                .text_size(px(12.))
                .text_color(c(t.ui.bg_surface))
                .child(word.clone()),
            None => div().flex_none().size(px(8.)).rounded(px(4.)).bg(c(color)),
        };
        let words = div()
            .flex_1()
            .min_w_0()
            .text_size(px(12.))
            .text_color(c(if row.verdict.is_some() {
                t.ui.text_muted
            } else {
                t.ui.text
            }))
            .child(row.text.clone());
        let mut el = div()
            .id(SharedString::from(format!("ext-verdict-{i}-{}", row.label)))
            .flex()
            .items_center()
            .gap(crate::kit::dense(10.))
            .min_h(crate::kit::dense(22.))
            .child(
                div()
                    .w(crate::kit::dense(130.))
                    .flex_none()
                    .text_size(px(12.5))
                    .text_color(c(t.ui.text))
                    .child(row.label.clone()),
            )
            .child(sign)
            .child(words);
        // a small button at the row's end, its icon alone (a mode's Play)
        if let Some(b) = &row.button {
            let fg = if b.active {
                t.ui.accent
            } else {
                t.ui.text_muted
            };
            el = el.child(small_button(
                state_entity,
                state,
                tab,
                (place, node),
                b,
                SharedString::from(format!("ext-verdict-button-{i}-{}", row.label)),
                (22., 11., fg),
            ));
        }
        if let Some(tip) = &row.tip {
            let (tip, theme) = (tip.clone(), t.clone());
            el = el.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
        }
        col = col.child(el);
    }
    col.into_any_element()
}

/// A small square button at a row's end, its icon alone, its label in the
/// tooltip (a mode's Play): outlined, in the accent while `active`; in
/// its warning look with the popover beside it while a refusal stands by
/// it. `(h, glyph, fg)`: its height, its icon's size
/// and colour.
fn small_button(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    (place, node): (Place, Option<&str>),
    b: &ButtonItem,
    id: SharedString,
    (h, glyph, fg): (f32, f32, cad_theme::Rgba),
) -> AnyElement {
    let t = &state.theme;
    let (cmd, args) = action_command(state, tab, b, node);
    let press = Press::new(place, Asked::action(node, &b.action, &b.args));
    let refused = tab.refused_at(&press);
    let mut btn = div()
        .id(id)
        .relative()
        .flex_none()
        .w(crate::kit::dense(26.))
        .h(crate::kit::dense(h))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(if b.active { t.ui.accent } else { t.ui.border }));
    btn = match refused {
        Some(_) => refusal_views::warn_small(btn, t),
        None => btn.children(b.icon.as_deref().map(|ic| icon(tab, ic, glyph, fg))),
    };
    if b.disabled {
        btn = btn.opacity(0.5);
    } else {
        btn = btn
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, stop)
            .on_click(run_pressed(state_entity, press, cmd, args))
            .hover(|s| s.bg(c(t.ui.bg_hover)));
    }
    let tip = match refused {
        Some(r) => words::title_why(&r.title).to_string(),
        None => b.tip.clone().unwrap_or_else(|| b.label.clone()),
    };
    let theme = t.clone();
    btn = btn.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
    if let Some(r) = refused {
        let side = Side::of(place);
        btn = btn.child(refusal_views::beside(
            side,
            refusal_views::card(state_entity, t, r, Some(side)),
        ));
    }
    btn.into_any_element()
}

/// Rows to choose among, each a name and a small button at its end (a Flight Modes
/// plot's modes and their Play): the one the plot shows lit as a selected row is.
fn list(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    (place, node): (Place, Option<&str>),
    l: &ListControl,
) -> AnyElement {
    let t = &state.theme;
    let mut col = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .mx(crate::kit::dense(-8.));
    for (i, row) in l.rows.iter().enumerate() {
        let mut el = div()
            .id(SharedString::from(format!("ext-list-{i}-{}", row.label)))
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .h(crate::kit::dense(30.))
            .pl(crate::kit::dense(8.))
            .pr(crate::kit::dense(4.))
            .rounded(crate::kit::radius(6.))
            .text_size(px(13.))
            .text_color(c(if row.selected {
                t.ui.text_strong
            } else {
                t.ui.text
            }))
            .child(div().flex_1().min_w_0().truncate().child(row.label.clone()));
        if row.selected {
            el = el.bg(c(t.ui.bg_selected));
        }
        if let Some(b) = &row.button {
            el = el.child(small_button(
                state_entity,
                state,
                tab,
                (place, node),
                b,
                SharedString::from(format!("ext-list-button-{i}-{}", row.label)),
                (
                    24.,
                    10.,
                    if b.disabled {
                        t.ui.text_faint
                    } else {
                        t.ui.accent
                    },
                ),
            ));
        }
        if let Some(tip) = &row.tip {
            let (tip, theme) = (tip.clone(), t.clone());
            el = el.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
        }
        col = col.child(el);
    }
    col.into_any_element()
}

/// A note with a title: a row of its own tinted in its tone, its sign, the
/// title in the tone over the text (a plot's tool pane while it cannot do
/// what it is for: "The modes can't play"). `beside`: a refusal with
/// nothing pressed for it stands by it.
fn titled_note(
    state_entity: &Entity<AppState>,
    t: &Theme,
    n: &NoteControl,
    beside: Option<&cad_extension::protocol::Refusal>,
) -> AnyElement {
    let (color, bg) = match n.tone {
        NoteTone::Warning => (t.ui.warning, t.ui.warning_bg),
        NoteTone::Error => (t.ui.error, t.ui.error_bg),
        NoteTone::Good => (t.ui.success, t.ui.success.with_alpha(0.12)),
        NoteTone::Info | NoteTone::Muted => (t.ui.accent, t.ui.accent_bg),
    };
    let sign = match n.tone {
        NoteTone::Good => "check",
        NoteTone::Info | NoteTone::Muted => "info",
        _ => "alert",
    };
    let mut el = div()
        .relative()
        .flex()
        .items_start()
        .gap(crate::kit::dense(8.))
        .py(crate::kit::dense(8.))
        .px(crate::kit::dense(10.))
        .rounded(crate::kit::radius(8.))
        .bg(c(bg))
        .child(div().flex_none().pt(px(2.)).child(ic(sign, 14., color)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .text_size(px(12.))
                .line_height(px(17.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(color))
                        .child(n.title.clone().unwrap_or_default()),
                )
                .child(div().text_color(c(t.ui.text)).child(n.text.clone())),
        );
    if let Some(r) = beside {
        // right of the settings, its arrow at the row
        el = el.child(refusal_views::beside(
            Side::Right,
            refusal_views::card(state_entity, t, r, Some(Side::Right)),
        ));
    }
    el.into_any_element()
}

/// The settings' warning row (their first titled warning note at the
/// level showing): its key as `control_el` has it, `{section}-{control}`
/// or `foot-{i}`.
fn warning_row_key(tab: &ExtTab) -> Option<String> {
    let p = tab.view.settings.as_ref()?;
    let warning = |c: &Control| matches!(c, Control::Note(n) if n.title.is_some() && n.tone == NoteTone::Warning);
    p.level(tab.advanced)
        .iter()
        .enumerate()
        .find_map(|(si, s)| {
            s.controls
                .iter()
                .position(warning)
                .map(|ci| format!("{si}-{ci}"))
        })
        .or_else(|| p.foot.iter().position(warning).map(|i| format!("foot-{i}")))
}

// ------------------------------------------- marks in the view

/// A mark's colour: its tone's, the accent when it has none.
fn mark_color(t: &Theme, m: &Mark) -> cad_theme::Rgba {
    m.tone.map_or(t.ui.accent, |tone| tone_color(t, tone))
}

/// The layers' marks over the view: each a symbol a fixed size on screen
/// at its point, its label in a chip to its right; labels pushed apart
/// so they never overlap. A mark that is a handle's look grows under the
/// pointer and while dragged, as the handle's dot does.
pub fn layer_marks(t: &Theme, tab: &ExtTab, w: f64, h: f64) -> Vec<AnyElement> {
    let mut found: Vec<(f32, f32, &Mark, bool)> = Vec::new();
    for l in tab
        .view
        .layers
        .iter()
        .filter(|l| l.visible && !l.marks.is_empty())
    {
        for m in &l.marks {
            // a handle's mark goes where the handle is being dragged
            let at = m
                .handle
                .as_ref()
                .and_then(|hid| {
                    tab.handles()
                        .into_iter()
                        .find(|(hl, hd, _)| hl.id == l.id && hd.id == *hid)
                        .map(|(_, _, at)| at)
                })
                .unwrap_or_else(|| glam::DVec3::from_array(m.at));
            let Some((x, y)) = tab.camera.project(at, w, h) else {
                continue;
            };
            let is = |p: Option<(&String, &String)>| {
                p.is_some_and(|(a, b)| *a == l.id && Some(b) == m.handle.as_ref())
            };
            let hot = m.handle.is_some()
                && (is(tab.hover_handle.as_ref().map(|(a, b)| (a, b)))
                    || is(tab.handle_drag.as_ref().map(|d| (&d.layer, &d.handle))));
            found.push((x as f32, y as f32, m, hot));
        }
    }
    let mut out = Vec::new();
    for (x, y, m, hot) in &found {
        let colour = c(mark_color(t, m));
        let back = c(t.cad.viewport_bg_bottom);
        let r: f32 = match m.symbol {
            MarkSymbol::Cg => 10.0,
            MarkSymbol::Diamond => 7.0,
            MarkSymbol::Dot => 4.5,
        } * if *hot { 1.25 } else { 1.0 };
        let size = 2.0 * r + 4.0;
        let symbol = m.symbol;
        out.push(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let cx = f32::from(bounds.origin.x) + size / 2.0;
                    let cy = f32::from(bounds.origin.y) + size / 2.0;
                    let fill = |pts: &[gpui::Point<gpui::Pixels>], col, window: &mut Window| {
                        let mut p = PathBuilder::fill();
                        p.add_polygon(pts, true);
                        if let Ok(p) = p.build() {
                            window.paint_path(p, col);
                        }
                    };
                    let stroke =
                        |pts: &[gpui::Point<gpui::Pixels>], col, wd: f32, window: &mut Window| {
                            let mut p = PathBuilder::stroke(px(wd));
                            p.add_polygon(pts, true);
                            if let Ok(p) = p.build() {
                                window.paint_path(p, col);
                            }
                        };
                    match symbol {
                        MarkSymbol::Cg => {
                            fill(&circle_points(cx, cy, r, 40), back, window);
                            // two opposite quarters: up-right and down-left
                            for q in [0.0f32, 2.0] {
                                let mut pts = vec![point(px(cx), px(cy))];
                                for i in 0..=10 {
                                    let a = -std::f32::consts::FRAC_PI_2
                                        + (q + i as f32 / 10.0) * std::f32::consts::FRAC_PI_2;
                                    pts.push(point(px(cx + r * a.cos()), px(cy + r * a.sin())));
                                }
                                fill(&pts, colour, window);
                            }
                            stroke(&circle_points(cx, cy, r, 40), colour, 1.5, window);
                        }
                        MarkSymbol::Diamond => {
                            let pts = [
                                point(px(cx), px(cy - r)),
                                point(px(cx + r), px(cy)),
                                point(px(cx), px(cy + r)),
                                point(px(cx - r), px(cy)),
                            ];
                            fill(&pts, back, window);
                            stroke(&pts, colour, 2.0, window);
                        }
                        MarkSymbol::Dot => {
                            fill(&circle_points(cx, cy, r, 20), colour, window);
                        }
                    }
                },
            )
            .absolute()
            .left(px(x - size / 2.0))
            .top(px(y - size / 2.0))
            .size(px(size))
            .into_any_element(),
        );
    }
    // the labels: to the right of their marks, top to bottom, none over
    // another
    let mut labelled: Vec<_> = found
        .iter()
        .filter_map(|(x, y, m, _)| {
            m.label
                .as_ref()
                .map(|l| (*x, *y, l.clone(), mark_color(t, m)))
        })
        .collect();
    labelled.sort_by(|a, b| a.1.total_cmp(&b.1));
    let chip_h = 22.0f32;
    let mut last = f32::MIN;
    for (x, y, label, colour) in labelled {
        let top = (y - chip_h / 2.0).max(last + 4.0);
        last = top + chip_h;
        out.push(
            div()
                .absolute()
                .left(px(x + 18.0))
                .top(px(top))
                .h(px(chip_h))
                .flex()
                .items_center()
                .px(px(8.))
                .rounded(crate::kit::radius(6.))
                .bg(c(t.ui.bg_elevated))
                .border_1()
                .border_color(c(t.ui.border))
                .text_size(px(12.))
                .text_color(c(colour))
                .grows_to_text()
                .child(label)
                .into_any_element(),
        );
    }
    out
}

// ------------------------------------------------------------ the bar

/// The command bar of an extension's tab: its tabs (the kinds of thing it
/// makes), and under the one showing New, what can be added to the
/// selection, and its tools, laid out as a part's bar is (large buttons,
/// small ones two to a column), with what Add adds to at the right. After
/// its tabs, the app's View tab (Fit, the standard views).
pub fn command_bar(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let Some(tab) = state.ext_tab() else {
        return div().into_any_element();
    };
    let showing = tab
        .bar_tab()
        .map(|b| b.id.clone())
        .filter(|_| !tab.view_tab);
    let mut tabs = div()
        .h(crate::kit::dense(34.))
        .flex_none()
        .flex()
        .px(crate::kit::dense(6.))
        .border_b_1()
        .border_color(c(t.ui.border));
    let underline = |on: bool| {
        div()
            .h_full()
            .px(crate::kit::dense(16.))
            .flex()
            .items_center()
            .border_b_2()
            .border_color(c(if on { t.ui.accent } else { t.ui.bg_surface }))
            .text_size(px(13.))
    };
    if tab.view.bar.tabs.is_empty() {
        let on = !tab.view_tab;
        let mut el = underline(on)
            .id("ext-bar-mode")
            .font_weight(if on {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(c(if on {
                t.ui.text_strong
            } else {
                t.ui.text_muted
            }))
            .child(tab.mode_title(&state.extensions.host));
        if !on {
            let text = t.ui.text;
            el = el.hover(move |s| s.text_color(c(text))).on_click(run(
                state_entity,
                "extension.bar_tab".into(),
                Value::Null,
            ));
        }
        tabs = tabs.child(el.named(|| "bar-tab/mode".into()));
    }
    for (i, bt) in tab.view.bar.tabs.iter().enumerate() {
        let on = showing.as_deref() == Some(bt.id.as_str());
        let mut el = underline(on)
            .id(("ext-bar-tab", i))
            .font_weight(if on {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(c(if bt.disabled {
                t.ui.text_faint
            } else if on {
                t.ui.text_strong
            } else {
                t.ui.text_muted
            }))
            .child(bt.label.clone());
        if !bt.disabled && !on {
            let text = t.ui.text;
            el = el.hover(move |s| s.text_color(c(text))).on_click(run(
                state_entity,
                "extension.bar_tab".into(),
                json!({ "tab": bt.id }),
            ));
        }
        if let Some(tip) = bt.tip.clone() {
            let theme = t.clone();
            el = el.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
        }
        let name = format!("bar-tab/{}", bt.id);
        tabs = tabs.child(el.named(|| name));
    }
    // the app's View tab, after the extension's
    {
        let on = tab.view_tab;
        let mut el = underline(on)
            .id("ext-bar-view")
            .font_weight(if on {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(c(if on {
                t.ui.text_strong
            } else {
                t.ui.text_muted
            }))
            .child(crate::bar_layout::BarTab::View.name());
        if !on {
            let text = t.ui.text;
            el = el.hover(move |s| s.text_color(c(text))).on_click(run(
                state_entity,
                "extension.bar_tab".into(),
                json!({ "tab": crate::bar_layout::BarTab::View.id() }),
            ));
        }
        tabs = tabs.child(el.named(|| format!("bar-tab/{}", crate::bar_layout::BarTab::View.id())));
    }
    let m = Metrics::current();
    let mut row = div()
        .h(crate::kit::dense(58.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(m.gap))
        .px(crate::kit::dense(10.))
        .overflow_hidden();
    if tab.view_tab {
        let items = crate::command_bar::ext_view_items(state, tab);
        row = row.children(crate::command_bar::tool_grid(
            state_entity,
            state,
            crate::bar_layout::BarTab::View,
            items,
            "ext-view",
        ));
    } else if let Some(bt) = tab.bar_tab() {
        let stopped = tab.stopped.is_some();
        let mut groups = 0;
        if let Some(new) = &bt.new {
            row = row.child(kind_button(
                state_entity,
                t,
                tab,
                "extension.new",
                new,
                stopped,
                0,
            ));
            groups += 1;
        }
        if !bt.add.is_empty() {
            if groups > 0 {
                row = row.child(divider(t));
            }
            for (i, add) in bt.add.iter().enumerate() {
                row = row.child(kind_button(
                    state_entity,
                    t,
                    tab,
                    "extension.add",
                    add,
                    stopped,
                    i + 1,
                ));
            }
            groups += 1;
        }
        if !bt.items.is_empty() {
            if groups > 0 {
                row = row.child(divider(t));
            }
            // small buttons two to a column, as the part's bar has them
            let mut smalls: Vec<AnyElement> = Vec::new();
            let flush = |smalls: &mut Vec<AnyElement>, mut row: Div| -> Div {
                let mut it = std::mem::take(smalls).into_iter();
                while let Some(first) = it.next() {
                    let mut col = div()
                        .flex_none()
                        .w(px(m.cell_w))
                        .h(px(m.height_of(2)))
                        .flex()
                        .flex_col()
                        .gap(px(m.gap))
                        .child(first);
                    if let Some(second) = it.next() {
                        col = col.child(second);
                    }
                    row = row.child(col);
                }
                row
            };
            for (i, item) in bt.items.iter().enumerate() {
                match item {
                    Item::Separator { .. } => {
                        row = flush(&mut smalls, row);
                        row = row.child(divider(t));
                    }
                    Item::Button(b) => {
                        let el = tool_button(state_entity, state, tab, b, i);
                        if b.size == Size::Small {
                            smalls.push(el);
                        } else {
                            row = flush(&mut smalls, row);
                            row = row.child(el);
                        }
                    }
                }
            }
            row = flush(&mut smalls, row);
        }
        row = row.child(div().flex_1());
        if let Some(to) = &bt.adds_to {
            row = row.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(5.))
                    .pr(crate::kit::dense(6.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(words::ADDS_TO.text())
                    .child(div().text_color(c(t.ui.text)).child(to.clone())),
            );
        }
    }
    div()
        .flex_none()
        .flex()
        .flex_col()
        .bg(c(t.ui.bg_surface))
        .rounded(crate::kit::radius(10.))
        .overflow_hidden()
        .child(tabs)
        .child(row)
        .region(|| "command-bar".into())
        .into_any_element()
}

/// A large bar button: icon over label, `width_of` its label's columns.
fn large(label: &str, color: cad_theme::Rgba, glyph: Div) -> Div {
    let m = Metrics::current();
    let span = bar_layout::span(label, &m);
    div()
        .flex_none()
        .w(px(m.width_of(span)))
        .h(px(m.height_of(2)))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(crate::kit::dense(3.))
        .rounded(crate::kit::radius(7.))
        .text_color(c(color))
        .child(glyph)
        .child(
            div()
                .text_size(px(bar_layout::LABEL_SIZE))
                .line_height(px(12.))
                .grows_to_text()
                .child(label.to_owned()),
        )
}

/// New or Add: makes a thing of its kind.
fn kind_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    tab: &ExtTab,
    command: &'static str,
    k: &KindItem,
    stopped: bool,
    i: usize,
) -> AnyElement {
    let disabled = k.disabled || stopped;
    // `extension.new` or `extension.add`: a refusal names it `new` or `add`
    let verb = command.strip_prefix("extension.").unwrap_or(command);
    let press = Press::kind(verb, &k.kind);
    let refused = tab.refused_at(&press);
    let color = if refused.is_some() {
        t.ui.warning
    } else if disabled {
        t.ui.text_faint
    } else {
        t.ui.text
    };
    let glyph = match refused {
        Some(_) => ic("alert", 20., t.ui.warning),
        None => icon(
            tab,
            k.icon.as_deref().unwrap_or("plus"),
            20.,
            if disabled {
                t.ui.text_faint
            } else {
                t.ui.accent
            },
        ),
    };
    let theme = t.clone();
    let tip = k.tip.clone().unwrap_or_else(|| k.label.clone());
    let mut el = large(&k.label, color, glyph)
        .id(SharedString::from(format!("ext-kind-{command}-{i}")))
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
    if disabled {
        el = el.opacity(0.55);
    } else {
        el = el
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .active(|s| s.bg(c(t.ui.bg_selected)))
            .on_click(run_pressed(
                state_entity,
                press,
                command.into(),
                json!({ "kind": k.kind }),
            ));
    }
    if let Some(r) = refused {
        el = el
            .relative()
            .bg(c(t.ui.warning_bg))
            .child(refusal_views::beside(
                Side::Below,
                refusal_views::card(state_entity, t, r, Some(Side::Below)),
            ));
    }
    el.into_any_element()
}

/// One of the tab's tools: large (icon over label) or small (icon only,
/// its name in the tooltip); lit while on.
fn tool_button(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    b: &ButtonItem,
    i: usize,
) -> AnyElement {
    let t = &state.theme;
    let m = Metrics::current();
    let press = Press::new(Place::Bar, Asked::action(None, &b.action, &b.args));
    let refused = tab.refused_at(&press);
    let color = if refused.is_some() {
        t.ui.warning
    } else if b.disabled {
        t.ui.text_faint
    } else if b.active || b.primary {
        t.ui.accent
    } else {
        t.ui.text
    };
    let (cmd, args) = action_command(state, tab, b, None);
    let title = b.tip.clone().unwrap_or_else(|| b.label.clone());
    let title = if b.size == Size::Small && title != b.label {
        cad_words::app::label_value(&b.label, &title).to_string()
    } else {
        title
    };
    let keys = state.key_label(&cmd);
    let theme = t.clone();
    // refused: the warning sign for its icon
    let glyph = |size: f32| match refused {
        Some(_) => ic("alert", size, color),
        None => icon(tab, b.icon.as_deref().unwrap_or("info"), size, color),
    };
    let el = match b.size {
        Size::Large => large(&b.label, color, glyph(20.)),
        Size::Small => div()
            .flex_none()
            .w(px(m.cell_w))
            .h(px(m.cell_h))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(5.))
            .child(glyph(16.)),
    };
    let mut el = el
        .id(("ext-cmd", i))
        .tooltip(move |_, cx| Tooltip::view(title.clone(), keys.clone(), &theme, cx));
    if b.disabled || tab.stopped.is_some() {
        el = el.opacity(0.55);
    } else {
        el = el
            .on_click(run_pressed(state_entity, press, cmd, args))
            .hover(|s| s.bg(c(t.ui.bg_hover)));
    }
    if b.active {
        el = el.bg(c(t.ui.accent_bg));
    }
    if let Some(r) = refused {
        el = el
            .relative()
            .bg(c(t.ui.warning_bg))
            .child(refusal_views::beside(
                Side::Below,
                refusal_views::card(state_entity, t, r, Some(Side::Below)),
            ));
    }
    let name = format!("bar/{}", b.label);
    el.named(|| name).into_any_element()
}

fn divider(t: &Theme) -> Div {
    div()
        .w(crate::kit::dense(1.))
        .h(crate::kit::dense(28.))
        .flex_none()
        .mx(crate::kit::dense(6.))
        .bg(c(t.ui.border))
}

// ------------------------------------------------------------ the view

/// Over the 3D view: the banner at the top, the selection's settings at
/// the bottom left, a run's pill at the bottom, the legends of the layers
/// showing at the bottom right.
///
/// The host's rule: what only
/// informs (a legend) goes at the bottom right, always, stacking upwards
/// from the corner; the bottom left is for panes with controls (the
/// selection's settings, a report's Streamlines). So nothing moves when
/// a pane comes or goes.
pub fn view_overlays(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
) -> Vec<AnyElement> {
    let t = &state.theme;
    let mut out = Vec::new();
    if let Some(b) = &tab.view.banner {
        let (bg, icon_name, icon_color) = match b.tone {
            NoteTone::Warning => (t.ui.warning_bg, "alert", t.ui.warning),
            NoteTone::Error => (t.ui.error_bg, "alert", t.ui.error),
            _ => (t.ui.bg_elevated, "info", t.ui.accent),
        };
        out.push(
            div()
                .absolute()
                .top(px(14.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .rounded(crate::kit::radius(8.))
                        .bg(c(t.ui.bg_elevated))
                        .border_1()
                        .border_color(c(t.ui.border))
                        .shadow(float_shadow(t, 4., 14.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .px(px(12.))
                                .h(px(30.))
                                .rounded(crate::kit::radius(8.))
                                .bg(c(bg))
                                .text_size(px(12.))
                                .text_color(c(t.ui.text))
                                .child(ic(icon_name, 13., icon_color))
                                .child(b.text.clone()),
                        ),
                )
                .into_any_element(),
        );
    }
    let settings = tab.view.settings.as_ref();
    if let Some(p) = settings {
        out.push(settings_panel(state_entity, state, tab, p));
    }
    // a refusal with nothing pressed for it and no settings to stand by:
    // at the top of the view
    if let Some(r) = tab.refused_in_view() {
        out.push(
            div()
                .absolute()
                .top(px(14.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(refusal_views::card(state_entity, t, r, None))
                .into_any_element(),
        );
    }
    if let Some(p) = &tab.view.progress {
        out.push(progress_pill(state_entity, t, tab, p));
    }
    let legends = legends_showing(tab);
    if !legends.is_empty() {
        // the first in the corner, each next above it: one that comes
        // or goes moves none before it; a motion's bar stands beside them
        let mut col = div()
            .absolute()
            .right(px(14.))
            .bottom(px(14.))
            .flex()
            .flex_col_reverse()
            .items_end()
            .gap(px(8.));
        for l in legends {
            col = col.child(match l {
                Shown::Scale(g, marks) => legend(t, g, marks),
                Shown::Key(items) => key_card(t, items),
            });
        }
        out.push(col.into_any_element());
    }
    out
}

/// What the bottom right shows: a layer's colour legend, or its key.
enum Shown<'a> {
    Scale(&'a Legend, bool),
    Key(&'a [cad_extension::protocol::KeyItem]),
}

/// The legends and keys of the layers showing, in the view's order.
fn legends_showing(tab: &ExtTab) -> Vec<Shown<'_>> {
    let mut out = Vec::new();
    for l in tab
        .view
        .layers
        .iter()
        .filter(|l| l.visible && tab.layers.contains_key(&l.id))
    {
        if l.show_legend
            && let Some(g) = &l.legend
        {
            // a legend of lines shows their palette as lines take it
            let marks = matches!(
                tab.layers.get(&l.id),
                Some(cad_extension::geometry::LayerGeometry::Lines { .. })
            );
            out.push(Shown::Scale(g, marks));
        }
        if !l.key.is_empty() {
            out.push(Shown::Key(&l.key));
        }
    }
    out
}

/// A key's width, a legend's (its bar, padding and border).
const KEY_WIDTH: f32 = 150.;
const LEGEND_WIDTH: f32 = 180. + 2. * 10. + 2.;

/// How wide the bottom right's column of legends and keys is; 0 when it
/// is empty (a motion's bar stands left of it).
pub fn legend_column_width(tab: &ExtTab) -> f32 {
    legends_showing(tab)
        .iter()
        .map(|l| match l {
            Shown::Scale(..) => LEGEND_WIDTH,
            Shown::Key(_) => KEY_WIDTH,
        })
        .fold(0.0, f32::max)
}

/// A layer's key (PlotsFlightOne): each symbol in its colour beside what
/// it is.
fn key_card(t: &Theme, items: &[cad_extension::protocol::KeyItem]) -> AnyElement {
    use cad_extension::protocol::KeySymbol;
    let mut col = div()
        .w(px(KEY_WIDTH))
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(12.))
        .py(px(10.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 4., 14.))
        .text_size(px(12.))
        .text_color(c(t.ui.text));
    for it in items {
        let rgba = match it.tone {
            Some(tone) => tone_color(t, tone),
            None => t.ui.accent,
        };
        let (colour, soft) = (c(rgba), c(rgba.with_alpha(0.35)));
        let back = c(t.ui.bg_elevated);
        let symbol = it.symbol;
        let glyph = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let ox = f32::from(bounds.origin.x);
                let oy = f32::from(bounds.origin.y);
                let at = |x: f32, y: f32| point(px(ox + x), px(oy + y));
                let fill = |pts: &[gpui::Point<gpui::Pixels>], col, window: &mut Window| {
                    let mut p = PathBuilder::fill();
                    p.add_polygon(pts, true);
                    if let Ok(p) = p.build() {
                        window.paint_path(p, col);
                    }
                };
                let line = |pts: &[gpui::Point<gpui::Pixels>],
                            col,
                            wd: f32,
                            closed: bool,
                            window: &mut Window| {
                    let mut p = PathBuilder::stroke(px(wd));
                    p.add_polygon(pts, closed);
                    if let Ok(p) = p.build() {
                        window.paint_path(p, col);
                    }
                };
                match symbol {
                    KeySymbol::Cg => {
                        let (cx, cy, r) = (ox + 9., oy + 7., 5.5);
                        fill(&circle_points(cx, cy, r, 32), back, window);
                        for q in [0.0f32, 2.0] {
                            let mut pts = vec![point(px(cx), px(cy))];
                            for i in 0..=8 {
                                let a = -std::f32::consts::FRAC_PI_2
                                    + (q + i as f32 / 8.0) * std::f32::consts::FRAC_PI_2;
                                pts.push(point(px(cx + r * a.cos()), px(cy + r * a.sin())));
                            }
                            fill(&pts, colour, window);
                        }
                        line(&circle_points(cx, cy, r, 32), colour, 1.3, true, window);
                    }
                    KeySymbol::Diamond => {
                        let pts = [at(9., 2.), at(14., 7.), at(9., 12.), at(4., 7.)];
                        fill(&pts, back, window);
                        line(&pts, colour, 1.6, true, window);
                    }
                    KeySymbol::Dot => {
                        fill(&circle_points(ox + 9., oy + 7., 3.5, 16), colour, window)
                    }
                    KeySymbol::Surface => {
                        let pts = [at(2., 5.), at(16., 8.), at(16., 10.), at(2., 9.)];
                        fill(&pts, soft, window);
                        line(&pts, colour, 1.2, true, window);
                    }
                    KeySymbol::ArrowUp => {
                        line(&[at(9., 13.), at(9., 2.)], colour, 1.8, false, window);
                        line(
                            &[at(5., 6.), at(9., 2.), at(13., 6.)],
                            colour,
                            1.8,
                            false,
                            window,
                        );
                    }
                    KeySymbol::ArrowDown => {
                        line(&[at(9., 1.), at(9., 12.)], colour, 1.8, false, window);
                        line(
                            &[at(5., 8.), at(9., 12.), at(13., 8.)],
                            colour,
                            1.8,
                            false,
                            window,
                        );
                    }
                    KeySymbol::ArrowRight => {
                        line(&[at(2., 7.), at(16., 7.)], colour, 1.8, false, window);
                        line(
                            &[at(12., 3.), at(16., 7.), at(12., 11.)],
                            colour,
                            1.8,
                            false,
                            window,
                        );
                    }
                    KeySymbol::ArrowLeft => {
                        line(&[at(16., 7.), at(2., 7.)], colour, 1.8, false, window);
                        line(
                            &[at(6., 3.), at(2., 7.), at(6., 11.)],
                            colour,
                            1.8,
                            false,
                            window,
                        );
                    }
                    KeySymbol::Line => line(&[at(1., 7.), at(17., 7.)], colour, 2.2, false, window),
                    KeySymbol::Dash => {
                        for x in [1.0f32, 7.0, 13.0] {
                            line(&[at(x, 7.), at(x + 3.5, 7.)], colour, 2.2, false, window);
                        }
                    }
                }
            },
        )
        .flex_none()
        .w(px(18.))
        .h(px(14.));
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(glyph)
                .child(it.label.clone()),
        );
    }
    col.into_any_element()
}

/// The selected node's settings, where a feature's panel floats
/// (`feature_overlay::panel`): from the view's foot, as tall as it lets
/// it; its sections scroll when taller, its heading and foot stay.
fn settings_panel(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    p: &Panel,
) -> AnyElement {
    let t = &state.theme;
    let node = Some(p.node.as_str());
    let mut head = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(12.))
        .pt(crate::kit::dense(10.))
        .pb(crate::kit::dense(9.))
        .border_b_1()
        .border_color(c(t.ui.border))
        .children(p.icon.as_deref().map(|i| {
            // a plot's tool pane: its icon in the accent, as its row's
            let plot = tab.view.node(&p.node).is_some_and(|n| n.is_plot());
            icon(
                tab,
                i,
                16.,
                if plot { t.ui.accent } else { t.ui.text_strong },
            )
        }))
        .child(panel_title(t, p, 13.));
    if p.advanced.is_some() {
        let st = state_entity.clone();
        head = head.child(
            segmented(
                "ext-settings-level",
                t,
                Tone::Subtle,
                vec![
                    Segment::new("simple", words::SIMPLE.text()),
                    Segment::new("advanced", words::ADVANCED.text()),
                ],
                Some(&if tab.advanced { "advanced" } else { "simple" }),
                move |level, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run("extension.detail", json!({ "level": level }));
                        cx.notify();
                    })
                },
            )
            .flex_none(),
        );
    }
    let (body, scroll) =
        crate::controls::scroll_y(SharedString::from(format!("ext-settings-{}", p.node)));
    let mut body = body.flex().flex_col().min_h_0();
    tab.tab_order.begin(Place::Settings.form());
    for (i, section) in p.level(tab.advanced).iter().enumerate() {
        body = body.child(section_el(
            state_entity,
            state,
            tab,
            (Place::Settings, node),
            section,
            i,
        ));
    }
    let mut card = div()
        .relative()
        // as wide as its edge was dragged
        .w(crate::feature_overlay::panel_width(
            state,
            crate::settings::ToolPanel::Extension,
        ))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 20.))
        .on_mouse_down(MouseButton::Left, stop)
        // the wheel scrolls the panel, not the view under it
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
        .child(head)
        .child(crate::controls::with_thumb(body, scroll, false, t))
        .child(crate::feature_overlay::panel_edge(
            state_entity,
            state,
            crate::settings::ToolPanel::Extension,
        ));
    if !p.foot.is_empty() {
        card = card.child(foot(
            state_entity,
            state,
            tab,
            (Place::Settings, node),
            &p.foot,
        ));
    }
    // a refusal with nothing pressed for it and no warning row to stand
    // by: right of the panel, at its heading
    if warning_row_key(tab).is_none()
        && let Some(r) = tab.refused_beside_settings()
    {
        card = card.child(
            div()
                .absolute()
                .top_0()
                .right_0()
                .w(px(1.))
                .h(crate::kit::dense(56.))
                .child(refusal_views::beside(
                    Side::Right,
                    refusal_views::card(state_entity, t, r, Some(Side::Right)),
                )),
        );
    }
    div()
        .absolute()
        .left(px(14.))
        .top(px(14.))
        // a motion's bar stands right of it
        .bottom(px(14.))
        .flex()
        .flex_col()
        .justify_end()
        .child(card.max_h_full().region(|| "tool-panel".into()))
        .into_any_element()
}

/// A panel's title over its subtitle.
fn panel_title(t: &Theme, p: &Panel, size: f32) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(size))
                .text_color(c(t.ui.text_strong))
                .truncate()
                .child(p.title.clone()),
        )
        .children(p.subtitle.clone().map(|s| {
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .truncate()
                .child(s)
        }))
}

/// What stays at a panel's foot: its buttons the panel's width, notes
/// over them.
fn foot(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    (place, node): (Place, Option<&str>),
    controls: &[Control],
) -> AnyElement {
    let t = &state.theme;
    let mut el = div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(12.))
        .pt(crate::kit::dense(10.))
        .pb(crate::kit::dense(12.))
        .border_t_1()
        .border_color(c(t.ui.border));
    for (i, control) in controls.iter().enumerate() {
        el = el.child(div().flex().flex_col().child(control_el(
            state_entity,
            state,
            tab,
            (place, node),
            control,
            format!("foot-{i}"),
        )));
    }
    el.into_any_element()
}

/// A run going on, at the bottom of the view: what runs, its step and
/// bar, the time left, Stop.
fn progress_pill(
    state_entity: &Entity<AppState>,
    t: &Theme,
    tab: &ExtTab,
    p: &cad_extension::protocol::Progress,
) -> AnyElement {
    let pct = p.fraction.map(|f| format!("{:.0}%", f * 100.0));
    let pill = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(12.))
        .pl(crate::kit::dense(14.))
        .pr(crate::kit::dense(10.))
        .py(crate::kit::dense(8.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 20.))
        .on_mouse_down(MouseButton::Left, stop)
        .child(
            div()
                .size(px(13.))
                .flex_none()
                .rounded_full()
                .border_2()
                .border_color(c(t.ui.accent)),
        )
        .child(
            div()
                .w(crate::kit::dense(280.))
                .flex()
                .flex_col()
                .gap(crate::kit::dense(5.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(8.))
                        .text_size(px(12.5))
                        .child(
                            div()
                                .flex_none()
                                .text_color(c(t.ui.text_strong))
                                .child(p.label.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(c(t.ui.text_muted))
                                .child(p.step.clone().unwrap_or_default()),
                        )
                        .children(pct.map(|s| {
                            div()
                                .flex_none()
                                .font_family(MONO)
                                .text_size(px(11.5))
                                .text_color(c(t.ui.text))
                                .child(s)
                        })),
                )
                .child(bar_track(t, p.fraction, 3.)),
        )
        .children(p.left.clone().map(|l| {
            div()
                .flex_none()
                .font_family(MONO)
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(l)
        }))
        .child(
            div()
                .id("ext-pill-stop")
                .flex_none()
                .h(crate::kit::dense(26.))
                .px(crate::kit::dense(10.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .rounded(crate::kit::radius(6.))
                .border_1()
                .border_color(c(t.ui.border_strong))
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(icon(tab, "stop", 10., t.ui.text))
                .child(words::STOP.text())
                .on_click(run(
                    state_entity,
                    "extension.stop".into(),
                    json!({ "node": p.node }),
                )),
        );
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(16.))
        .flex()
        .justify_center()
        .child(pill)
        .into_any_element()
}

/// The right pane: a report, or a run going on (`View::pane`), one
/// column, scrolling, its actions in its heading.
pub fn right_pane(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let tab = state.ext_tab()?;
    let p = tab.view.pane.as_ref()?;
    let node = Some(p.node.as_str());
    let mut head = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(18.))
        .pt(crate::kit::dense(14.))
        .pb(crate::kit::dense(12.))
        .border_b_1()
        .border_color(c(t.ui.border));
    // the subtitle (whose it is) over the title
    let title = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .children(p.subtitle.clone().map(|s| {
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .truncate()
                .child(s)
        }))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(15.))
                .text_color(c(t.ui.text_strong))
                .truncate()
                .child(p.title.clone()),
        );
    head = head.child(title);
    for (i, b) in p.actions.iter().enumerate() {
        head = head.child(header_action(state_entity, state, tab, node, b, i));
    }
    let (body, scroll) =
        crate::controls::scroll_y(SharedString::from(format!("ext-pane-{}", p.node)));
    // a plot selected: its section at the pane's top; its report's row:
    // the report from its top
    if let Some(target) = tab.pane_scroll.borrow_mut().take() {
        let at = p
            .sections
            .iter()
            .position(|s| s.plot.as_deref() == Some(target.as_str()))
            .or((target == p.node).then_some(0));
        if let Some(i) = at {
            scroll.scroll_to_top_of_item(i);
        }
    }
    let mut body = body
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .px(crate::kit::dense(6.))
        .pt(crate::kit::dense(4.))
        .pb(crate::kit::dense(14.));
    tab.tab_order.begin(Place::Pane.form());
    for (i, section) in p.sections.iter().enumerate() {
        body = body.child(section_el(
            state_entity,
            state,
            tab,
            (Place::Pane, node),
            section,
            i,
        ));
    }
    let mut pane = div()
        .children(crate::targets::mark_region(|| "ext/report".into()))
        .w(report_width(state))
        .flex_none()
        .flex()
        .flex_col()
        .bg(c(t.ui.bg_surface))
        .rounded(crate::kit::radius(10.))
        .overflow_hidden()
        .child(head)
        .child(crate::controls::with_thumb(body, scroll, true, t));
    if !p.foot.is_empty() {
        pane = pane.child(foot(state_entity, state, tab, (Place::Pane, node), &p.foot));
    }
    Some(pane.into_any_element())
}

/// A button in a pane's heading: words (Compare…, Stop), or an icon alone
/// when it is small (Export), its name in the tooltip.
fn header_action(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    node: Option<&str>,
    b: &ButtonItem,
    i: usize,
) -> AnyElement {
    let t = &state.theme;
    let (cmd, args) = action_command(state, tab, b, node);
    let press = Press::new(Place::Pane, Asked::action(node, &b.action, &b.args));
    let refused = tab.refused_at(&press);
    let color = if refused.is_some() {
        t.ui.warning
    } else if b.disabled {
        t.ui.text_faint
    } else {
        t.ui.text
    };
    let mut el = div()
        .id(("ext-pane-action", i))
        .relative()
        .flex_none()
        .h(crate::kit::dense(28.))
        .flex()
        .items_center()
        .justify_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border))
        .text_size(px(12.))
        .text_color(c(color));
    let glyph = |size: f32| match refused {
        Some(_) => Some(ic("alert", size, color)),
        None => b.icon.as_deref().map(|i| icon(tab, i, size, color)),
    };
    el = if b.size == Size::Small {
        el.w(crate::kit::dense(28.)).children(glyph(14.))
    } else {
        el.px(crate::kit::dense(10.))
            .children(glyph(11.))
            .child(b.label.clone())
    };
    if refused.is_some() {
        el = el.border_color(c(t.ui.warning)).bg(c(t.ui.warning_bg));
    }
    let tip = match (&b.tip, b.size) {
        (Some(tip), Size::Small) => Some(cad_words::app::label_value(&b.label, &tip).to_string()),
        (Some(tip), _) => Some(tip.clone()),
        (None, Size::Small) => Some(b.label.clone()),
        (None, _) => None,
    };
    if let Some(tip) = tip {
        let theme = t.clone();
        el = el.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
    }
    if b.disabled {
        el = el.opacity(0.6);
    } else {
        el = el
            .cursor_pointer()
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .on_click(run_pressed(state_entity, press, cmd, args));
    }
    if let Some(r) = refused {
        el = el.child(refusal_views::beside(
            Side::Left,
            refusal_views::card(state_entity, t, r, Some(Side::Left)),
        ));
    }
    el.into_any_element()
}

/// The layers' handles over the view: the app's drag handle (the feature
/// tools' dot), bigger under the pointer or while dragged. Their arrows
/// are lines in the scene (`extension_state::sync_handles`).
pub fn handle_dots(t: &Theme, tab: &ExtTab, w: f64, h: f64) -> Vec<AnyElement> {
    let mut out = Vec::new();
    for (l, hd, at) in tab.handles() {
        // a mark that names it is its look (`layer_marks`)
        if l.marks
            .iter()
            .any(|m| m.handle.as_deref() == Some(hd.id.as_str()))
        {
            continue;
        }
        let Some((x, y)) = tab.camera.project(at, w, h) else {
            continue;
        };
        let is = |p: Option<(&String, &String)>| p.is_some_and(|(a, b)| *a == l.id && *b == hd.id);
        let hot = is(tab.hover_handle.as_ref().map(|(a, b)| (a, b)))
            || is(tab.handle_drag.as_ref().map(|d| (&d.layer, &d.handle)));
        let size = if hot { 16.0 } else { 12.0 };
        let (x, y) = (x as f32, y as f32);
        out.push(
            div()
                .absolute()
                .left(px(x - size / 2.0))
                .top(px(y - size / 2.0))
                .size(px(size))
                .rounded(px(size))
                .bg(c(t.cad.manipulator))
                .border_2()
                .border_color(c(t.cad.viewport_bg_bottom))
                .into_any_element(),
        );
    }
    out
}

/// A legend: its title and unit, a bar of the palette (as lines take it
/// when `marks`), its ends and middle.
fn legend(t: &Theme, l: &Legend, marks: bool) -> AnyElement {
    let palette = match l.palette {
        PaletteName::Sequential => Palette::Sequential,
        PaletteName::Diverging => Palette::Diverging,
    };
    let stops = if marks {
        data::ramp_marks(palette, t.variant, 48)
    } else {
        data::ramp(palette, t.variant, 48)
    };
    let bar = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let n = stops.len();
            let w = f32::from(bounds.size.width) / n as f32;
            for (i, s) in stops.iter().enumerate() {
                let b = gpui::Bounds::new(
                    point(bounds.origin.x + px(w * i as f32), bounds.origin.y),
                    gpui::size(px(w + 0.6), bounds.size.height),
                );
                window.paint_quad(gpui::fill(b, c(*s)));
            }
        },
    )
    .w(px(180.))
    .h(px(8.));
    let num = |v: f64| {
        div()
            .font_family(MONO)
            .text_size(px(10.5))
            .text_color(c(t.ui.text_muted))
            .child(tick(v))
    };
    let title = if l.unit.is_empty() {
        l.title.clone()
    } else {
        cad_words::app::with_aside(&l.unit, &l.title).to_string()
    };
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(10.))
        .py(px(8.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 4., 14.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text))
                .child(title),
        )
        .child(div().rounded(px(2.)).overflow_hidden().child(bar))
        .child(
            div()
                .w(px(180.))
                .flex()
                .justify_between()
                .child(num(l.min))
                .child(num(0.5 * (l.min + l.max)))
                .child(num(l.max)),
        )
        .into_any_element()
}

/// A legend's tick: as few digits as read well.
fn tick(v: f64) -> String {
    let a = v.abs();
    let s = if a >= 100.0 {
        format!("{v:.0}")
    } else if a >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    };
    match s.strip_prefix('-') {
        Some(rest) if rest.chars().all(|ch| ch == '0' || ch == '.') => cad_words::Shown::new(rest),
        _ => cad_words::Shown::new(s),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::{chart_range, tick};

    #[test]
    fn ticks_read_well() {
        assert_eq!(tick(-1.5), "-1.50");
        assert_eq!(tick(0.0), "0.00");
        assert_eq!(tick(-0.0001), "0.00");
        assert_eq!(tick(25.0), "25.0");
        assert_eq!(tick(1234.5), "1234");
    }

    #[test]
    fn a_charts_range_skips_the_start_and_reads_logs() {
        // a jump at the start does not flatten the rest
        let points: Vec<[f64; 2]> = (0..100)
            .map(|i| [i as f64, if i < 3 { 50.0 } else { 1.0 + i as f64 * 0.001 }])
            .collect();
        let (x0, x1, y0, y1) = chart_range(&[(points,)], false).unwrap();
        assert_eq!((x0, x1), (0.0, 99.0));
        assert!(y1 < 2.0 && y0 > 0.9, "{y0} {y1}");
        // residuals in decades
        let points = vec![[0.0, 1.0], [1.0, 1e-3], [2.0, 1e-5]];
        let (_, _, y0, y1) = chart_range(&[(points,)], true).unwrap();
        assert!(y0 < -5.0 && y1 > 0.0, "{y0} {y1}");
        assert!(chart_range(&[], false).is_none());
    }
}
