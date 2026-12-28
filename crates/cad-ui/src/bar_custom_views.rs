//! Customise Command Bar… drawn (Cancel and OK at the bar's right end). The
//! tab row of every bar (its tabs in the user's order, the user's own among
//! them), the customised tools (each group framed with its heading strip,
//! the handles between groups, every button draggable), the Commands list
//! under the bar, and the questions Reset and Delete ask. What a drag or
//! click does is `app_bar_custom`'s; this draws the state and turns pointer
//! events into its commands.

use crate::app_state::AppState;
use crate::bar_custom::{Ask, Carried, Frames, Naming, Target, geom};
use crate::bar_layout::{self, BarTab, Item, Metrics, Size};
use crate::kit::{TextFit as _, Tooltip, c, command, ic, key_hint};
use crate::targets::Named as _;
use cad_theme::Theme;
use cad_words::ui::bar_custom_views as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Div, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Stateful, StatefulInteractiveElement, Styled, Window, div, px,
};
use serde_json::{Value, json};

/// What a drag on the bar carries (gpui's payload): the thing, and what
/// its ghost shows.
#[derive(Clone)]
pub struct BarCarried {
    pub what: Carried,
}

/// The Commands list's lower edge, dragged.
#[derive(Clone)]
struct ListEdge;

fn send(st: &Entity<AppState>, cx: &mut App, id: &'static str, args: Value) {
    st.update(cx, |s, cx| {
        s.run(id, args);
        cx.notify();
    });
}

/// `el` drags `what`; a chip with its icon and name follows the pointer.
fn draggable(
    el: Stateful<Div>,
    st: &Entity<AppState>,
    t: &Theme,
    what: Carried,
    label: String,
    icon: Option<&'static str>,
) -> Stateful<Div> {
    let st = st.clone();
    let theme = t.clone();
    el.on_drag(BarCarried { what }, move |carried, offset, _, cx| {
        let what = crate::app_bar_custom::carried_json(&carried.what);
        st.update(cx, |s, cx| {
            s.run("command_bar.drag", json!({ "what": what }));
            cx.notify();
        });
        let ghost = Ghost {
            label: label.clone(),
            icon,
            theme: theme.clone(),
            offset: (f32::from(offset.x), f32::from(offset.y)),
        };
        cx.new(move |_| ghost)
    })
}

/// What follows the pointer while something on the bar is carried: its
/// icon and name, just past the pointer (gpui draws a drag's view where the
/// source's corner would be, so the press's offset is put back).
struct Ghost {
    label: String,
    icon: Option<&'static str>,
    theme: Theme,
    offset: (f32, f32),
}

impl gpui::Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let t = &self.theme;
        div()
            .pl(px(self.offset.0 + 12.))
            .pt(px(self.offset.1 + 12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(crate::kit::dense(8.))
                    .py(crate::kit::dense(4.))
                    .rounded(crate::kit::radius(6.))
                    .bg(c(t.ui.bg_elevated))
                    .border_1()
                    .border_color(c(t.ui.accent))
                    .shadow(crate::kit::float_shadow(t, 4., 12.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_strong))
                    .children(self.icon.map(|i| ic(i, 14., t.ui.accent)))
                    .child(div().grows_to_text().child(self.label.clone())),
            )
    }
}

/// Nothing: the list's edge drags with no ghost.
struct NoGhost;

impl gpui::Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
    }
}

/// A probe filling its parent that records the parent's box (window
/// pixels) as it is laid out.
fn probe(f: impl Fn([f32; 4], &mut App) + 'static) -> impl IntoElement {
    gpui::canvas(
        move |b, _, cx| {
            f(
                [
                    f32::from(b.origin.x),
                    f32::from(b.origin.y),
                    f32::from(b.size.width),
                    f32::from(b.size.height),
                ],
                cx,
            )
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The field typed in, its box recorded so a press outside it keeps it; a
/// press in it puts the caret where it lands, a drag selects (field_mouse).
fn field(st: &Entity<AppState>, s: &AppState, w: f32) -> Stateful<Div> {
    let t = &s.theme;
    let mut f = div()
        .id("bar-name-field")
        .relative()
        .w(px(w))
        .h(crate::kit::dense(22.))
        .px(crate::kit::dense(6.))
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(crate::kit::radius(5.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.accent))
        .text_color(c(t.ui.text_strong))
        .cursor_text();
    let probe = {
        let st = st.clone();
        probe(move |b, cx| {
            if let Some(s) = &st.read(cx).bar_custom {
                s.field_box.set(Some(b));
            }
        })
    };
    let Some((_, buf)) = s.bar_session().and_then(|b| b.naming.as_ref()) else {
        return f.child(probe);
    };
    let mouse = crate::field_mouse::Mouse::new(
        st,
        &buf.text,
        crate::assets::SANS,
        12.5,
        crate::field_mouse::buf(|s| s.bar_custom.as_mut()?.naming.as_mut().map(|n| &mut n.1)),
        |_| {},
    );
    f = f
        .child(mouse.wrap(crate::drawing_panels::typed_text(t, buf)))
        .child(probe);
    mouse.on(f)
}

// ------------------------------------------------------------- tab row

/// A tab's label in the row, underlined while it shows.
fn tab_label(t: &Theme, id: String, label: String, on: bool) -> Stateful<Div> {
    let el = div()
        .id(gpui::ElementId::Name(id.into()))
        .h_full()
        .px(crate::kit::dense(16.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .border_b_2()
        .text_size(px(13.))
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
        .child(div().grows_to_text().child(label));
    if on {
        el.border_color(c(t.ui.accent))
    } else {
        let text = t.ui.text;
        // the island's own colour: an underline nobody sees, so the labels
        // sit at the same height
        el.border_color(c(t.ui.bg_surface))
            .hover(move |s| s.text_color(c(text)))
    }
}

/// The bar's tabs as the row shows them, at rest and customising: the
/// user's order, their own tabs among Volastra's. Customising, a tab drags
/// along the row, a double-click renames it, ⋯ on the one showing opens its
/// menu, + makes one, and the hidden ones are listed at the end.
pub fn tab_row(st: &Entity<AppState>, state: &AppState, mut row: Div) -> Div {
    let t = &state.theme;
    let custom = state.bar_session();
    if let Some(s) = custom {
        s.tab_boxes.borrow_mut().clear();
    }
    let showing = state.bar_tab();
    let drag = custom
        .and_then(|s| s.drag.as_ref())
        .filter(|d| !d.cancelled);
    let naming = custom.and_then(|s| s.naming.as_ref()).map(|(n, _)| *n);
    let row_order: Vec<BarTab> = state
        .bar_row()
        .map(|r| state.bar_arrangement().row_tabs(r, &state.row_available(r)))
        .unwrap_or_default();
    let shown = state.bar_row_tabs();
    // the tab the guide's tool is on, where the tab showing has it not, worked out once for the row
    let guide_tab = crate::command_bar::guide_tab(state);
    for (i, tab) in shown.iter().copied().enumerate() {
        let id = tab.id().into_owned();
        let on = showing == Some(tab);
        if naming == Some(Naming::Tab(tab)) {
            row = row.child(
                div()
                    .h_full()
                    .px(crate::kit::dense(8.))
                    .flex()
                    .items_center()
                    .child(field(st, state, 120.)),
            );
            continue;
        }
        let name = state.bar_tab_name(tab);
        let mut el = tab_label(t, format!("bar-tab-{id}"), name.clone(), on).on_click(command(
            st,
            "command_bar.tab",
            json!({ "tab": id }),
        ));
        if custom.is_none() {
            let menu = st.clone();
            el = el.on_mouse_down(gpui::MouseButton::Right, move |ev, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                menu.update(cx, |s, cx| {
                    s.open_bar_row_menu(at);
                    cx.notify();
                })
            });
            let el = el.named(move || format!("bar-tab/{id}"));
            // the guide's tool is on this tab: the tab first
            row = match guide_tab.as_ref().filter(|(on, _)| *on == tab) {
                Some((_, ring)) => row.child(crate::show_me_view::ringed(
                    el,
                    state,
                    ring,
                    6.,
                    &format!("ring-tab-{}", tab.id()),
                )),
                None => row.child(el),
            };
            continue;
        }
        // customising
        let rename = st.clone();
        let tab_id = id.clone();
        el = el.on_click(move |ev, _, cx| {
            if ev.click_count() >= 2 {
                send(
                    &rename,
                    cx,
                    "command_bar.rename_tab",
                    json!({ "tab": tab_id }),
                );
            }
        });
        let menu = st.clone();
        el = el.on_mouse_down(gpui::MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            menu.update(cx, |s, cx| {
                s.open_bar_tab_menu(tab, at);
                cx.notify();
            })
        });
        if on {
            let dots = st.clone();
            el = el.child(
                div()
                    .id(gpui::ElementId::Name(format!("bar-tab-menu-{id}").into()))
                    .px(px(3.))
                    .rounded(crate::kit::radius(4.))
                    .text_color(c(t.ui.text_muted))
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .child("⋯")
                    .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
                        cx.stop_propagation();
                        let at = (f32::from(ev.position.x), f32::from(ev.position.y) + 12.);
                        dots.update(cx, |s, cx| {
                            s.open_bar_tab_menu(tab, at);
                            cx.notify();
                        })
                    })
                    .named({
                        let id = id.clone();
                        move || format!("bar-tab-menu/{id}")
                    }),
            );
        }
        // where a dragged tab would go, and the tab a button is held over
        let mark = match drag.map(|d| (&d.carried, d.target)) {
            Some((Carried::Tab(_), Some(Target::TabAt(at)))) => {
                let here = row_order.iter().position(|o| *o == tab);
                let next = shown
                    .get(i + 1)
                    .and_then(|n| row_order.iter().position(|o| o == n));
                if here == Some(at) {
                    Some(true)
                } else if i + 1 == shown.len()
                    && here.is_some_and(|h| h + 1 == at)
                    && next.is_none()
                {
                    Some(false)
                } else {
                    None
                }
            }
            _ => None,
        };
        let over = matches!(drag.map(|d| d.target), Some(Some(Target::OnTab(o))) if o == tab);
        let mut wrap =
            div()
                .relative()
                .h_full()
                .child(draggable(el, st, t, Carried::Tab(tab), name, None));
        if over {
            wrap = wrap.bg(c(t.ui.accent_bg)).rounded_t(crate::kit::radius(6.));
        }
        if let Some(before) = mark {
            let line = div()
                .absolute()
                .top(px(6.))
                .bottom(px(6.))
                .w(px(2.))
                .rounded(px(1.))
                .bg(c(t.ui.accent));
            wrap = wrap.child(if before {
                line.left_0()
            } else {
                line.right_0()
            });
        }
        let boxes = st.clone();
        wrap = wrap.child(probe(move |b, cx| {
            if let Some(s) = &boxes.read(cx).bar_custom {
                s.tab_boxes.borrow_mut().push((tab, b));
            }
        }));
        row = row.child(wrap.named(move || format!("bar-tab/{id}")));
    }
    let Some(_) = custom else {
        return row;
    };
    // + makes a tab of the user's own
    row = row.child(
        div()
            .id("bar-new-tab")
            .h_full()
            .px(crate::kit::dense(10.))
            .flex()
            .items_center()
            .text_color(c(t.ui.text_muted))
            .hover(|s| s.text_color(c(t.ui.text)))
            .child(ic("plus", 14., t.ui.text_muted))
            .tooltip({
                let theme = t.clone();
                move |_, cx| Tooltip::why(words::NEW_TAB.text(), None, None, &theme, cx)
            })
            .on_click(command(st, "command_bar.new_tab", Value::Null))
            .named(|| "bar/new-tab".into()),
    );
    // the hidden, at the row's end: a click shows one again
    for tab in state.bar_hidden_tabs() {
        let id = tab.id().into_owned();
        row = row.child(
            div()
                .h_full()
                .flex()
                .items_center()
                .px(crate::kit::dense(3.))
                .child(
                    div()
                        .id(gpui::ElementId::Name(format!("bar-hidden-{id}").into()))
                        .h(crate::kit::dense(22.))
                        .px(crate::kit::dense(8.))
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(5.))
                        .rounded_full()
                        .border_1()
                        .border_dashed()
                        .border_color(c(t.ui.border_strong))
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .hover(|s| s.bg(c(t.ui.bg_hover)))
                        .child(ic("eye", 12., t.ui.text_faint))
                        .child(div().grows_to_text().child(state.bar_tab_name(tab)))
                        .tooltip({
                            let theme = t.clone();
                            move |_, cx| {
                                Tooltip::why(
                                    words::SHOW_TAB.text(),
                                    None,
                                    Some(words::HIDDEN.text().to_owned()),
                                    &theme,
                                    cx,
                                )
                            }
                        })
                        .on_click(command(st, "command_bar.show_tab", json!({ "tab": id }))),
                ),
        );
    }
    let rowbox = st.clone();
    row.relative().child(probe(move |b, cx| {
        if let Some(s) = &rowbox.read(cx).bar_custom {
            s.row_box.set(Some(b));
        }
    }))
}

// ------------------------------------------------------------- the tools

/// The customised bar's tools row: each group framed, the handles between
/// them, every button draggable, and Cancel and OK at the right end.
/// `width` is the bar's, as the view under it: what fits at rest is marked
/// (More takes the rest), and the tools fade where the bar cuts them off.
pub fn tools_row(st: &Entity<AppState>, state: &AppState, width: f32) -> Div {
    let t = &state.theme;
    let m = Metrics::current();
    let f = Frames::of(&m);
    let Some(s) = state.bar_session() else {
        return div();
    };
    let Some(tab) = state.bar_tab() else {
        return div();
    };
    let groups = crate::command_bar::grouped(state);
    let items: Vec<Vec<Item>> = groups.iter().map(|g| g.items.clone()).collect();
    let g = geom(&items, &m);
    let drag = s.drag.as_ref().filter(|d| !d.cancelled);
    let placeholder: Option<String> = match drag.map(|d| (&d.carried, d.target)) {
        Some((
            Carried::Button { command, .. },
            Some(Target::Insert { .. } | Target::NewGroup { .. }),
        )) => Some(command.clone()),
        _ => None,
    };
    let lit_gap: Option<usize> = match drag.map(|d| (&d.carried, d.target)) {
        Some((Carried::Handle { .. } | Carried::Divider, Some(Target::Split { group, .. }))) => {
            Some(group)
        }
        _ => None,
    };
    let lit_group: Option<usize> = match drag.map(|d| (&d.carried, d.target)) {
        Some((Carried::Heading { .. }, Some(Target::MoveGroup { to }))) => Some(to),
        _ => None,
    };
    let naming = s.naming.as_ref().map(|(n, _)| *n);
    let scroll = s.scroll;
    let hover = s.hover.clone();
    let mut tools = div()
        .id("bar-custom-tools")
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(f.height))
        .overflow_hidden();
    {
        let plan = st.clone();
        tools = tools.on_drag_move::<BarCarried>(move |ev, _, cx| {
            let b = ev.bounds;
            let r = [
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            ];
            let (x, y) = (
                f32::from(ev.event.position.x),
                f32::from(ev.event.position.y),
            );
            let alt = ev.event.modifiers.alt;
            plan.update(cx, |s, cx| {
                if s.bar_plan_at(x, y, r, alt) {
                    cx.notify();
                }
            });
        });
        let wheel = st.clone();
        let width = g.width;
        tools = tools.on_scroll_wheel(move |ev, _, cx| {
            let d = ev.delta.pixel_delta(px(16.));
            let dx = f32::from(d.x) + f32::from(d.y);
            wheel.update(cx, |s, cx| {
                if let Some(b) = &mut s.bar_custom {
                    let room = b.row_box.get().map_or(width, |r| r[2] - 260.);
                    let most = (width - room).max(0.);
                    b.scroll = (b.scroll - dx).clamp(0., most);
                    cx.notify();
                }
            });
        });
    }
    if g.frames.is_empty() {
        // an empty tab says where commands come from
        tools = tools.child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .w(px(360.))
                .h(px(f.height))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(7.))
                .border_1()
                .border_dashed()
                .border_color(c(if drag.is_some() {
                    t.ui.accent
                } else {
                    t.ui.border_strong
                }))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(words::DRAG_COMMANDS_HERE_FROM_THE_LIST.text()),
        );
    }
    for fr in &g.frames {
        let gi = fr.group;
        let heading = groups.get(gi).and_then(|g| g.heading.clone());
        let lit = lit_group == Some(gi);
        let mut frame = div()
            .absolute()
            .left(px(fr.x - scroll))
            .top_0()
            .w(px(fr.w))
            .h(px(f.height))
            .rounded(crate::kit::radius(7.))
            .border_1()
            .border_dashed()
            .border_color(c(if lit { t.ui.accent } else { t.ui.border_strong }));
        if lit {
            frame = frame.bg(c(t.ui.accent_bg));
        }
        tools = tools.child(frame);
        // the heading strip under the group: its name, or + Heading
        let strip_y = f.strip_y(&m);
        if naming == Some(Naming::Heading(tab, gi)) {
            tools = tools.child(
                div()
                    .absolute()
                    .left(px(fr.x - scroll + 2.))
                    .top(px(strip_y - 3.))
                    .child(field(st, state, (fr.w - 4.).max(80.))),
            );
            continue;
        }
        let narrow = fr.w < 72.;
        let text = match (&heading, narrow) {
            (Some(h), _) => h.clone(),
            (None, false) => words::HEADING.text().to_owned(),
            (None, true) => "+".to_owned(),
        };
        let mut strip = div()
            .id(("bar-heading", gi))
            .absolute()
            .left(px(fr.x - scroll + 1.))
            .top(px(strip_y))
            .w(px(fr.w - 2.))
            .h(px(f.strip - 1.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_b(crate::kit::radius(6.))
            .text_size(px(10.5))
            .text_color(c(if heading.is_some() {
                t.ui.text
            } else {
                t.ui.text_faint
            }))
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .child(div().truncate().child(text))
            .tooltip({
                let theme = t.clone();
                let has = heading.is_some();
                move |_, cx| {
                    let (title, note) = if has {
                        (
                            words::RENAME_HEADING.text(),
                            words::DRAG_TO_MOVE_THE_GROUP.text(),
                        )
                    } else {
                        (
                            words::NAME_GROUP.text(),
                            words::A_HEADING_SHOWS_UNDER_THE_GROUP.text(),
                        )
                    };
                    Tooltip::why(title, None, Some(note.to_owned()), &theme, cx)
                }
            })
            .on_click(command(
                st,
                "command_bar.set_heading",
                json!({ "tab": tab.id(), "group": gi }),
            ));
        if let Some(h) = heading.clone() {
            strip = draggable(strip, st, t, Carried::Heading { group: gi }, h, None);
        }
        tools = tools.child(strip.named(move || format!("bar/heading/{gi}")));
    }
    // the handles between groups
    for gap in &g.gaps {
        let lit = lit_gap == Some(gap.after);
        let handle = div()
            .id(("bar-handle", gap.after))
            .absolute()
            .left(px(gap.x - scroll))
            .top(px(f.pad))
            .w(px(gap.w))
            .h(px(m.height_of(2)))
            .flex()
            .justify_center()
            .cursor_grab()
            .child(
                div()
                    .w(px(if lit { 2. } else { 1. }))
                    .h_full()
                    .bg(c(if lit { t.ui.accent } else { t.ui.border })),
            )
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .tooltip({
                let theme = t.clone();
                move |_, cx| {
                    Tooltip::why(
                        words::DIVIDER.text(),
                        None,
                        Some(words::DRAG_TO_MOVE_IT_DRAG_IT.text().to_owned()),
                        &theme,
                        cx,
                    )
                }
            });
        let after = gap.after;
        tools = tools.child(
            draggable(
                handle,
                st,
                t,
                Carried::Handle { after },
                words::DIVIDER.text().into(),
                None,
            )
            .named(move || format!("bar/handle/{after}")),
        );
    }
    // the buttons
    for p in &g.buttons {
        let Some(item) = items.get(p.group).and_then(|g| g.get(p.index)) else {
            continue;
        };
        let Item::Button {
            command: cmd,
            icon,
            label,
            disabled,
            size,
            ..
        } = item.clone()
        else {
            continue;
        };
        // Exit Isolate is Isolate's place
        let place = crate::app_bar_custom::slot(cmd);
        let ph = placeholder.as_deref() == Some(place);
        let large = size == Size::Large;
        let color = if disabled { t.ui.text_faint } else { t.ui.text };
        let title = state
            .commands
            .get(cmd)
            .map(|s| s.title())
            .unwrap_or(label)
            .to_owned();
        let mut b = div()
            .id(gpui::ElementId::Name(format!("bar-custom-{cmd}").into()))
            .absolute()
            .left(px(p.x - scroll))
            .top(px(p.y))
            .w(px(p.w))
            .h(px(p.h))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(if large { 7. } else { 5. }))
            .text_color(c(color))
            .cursor_grab();
        b = if large {
            b.flex_col()
                .gap(crate::kit::dense(3.))
                .child(ic(icon, 20., color))
                .child(
                    div()
                        .text_size(px(bar_layout::LABEL_SIZE))
                        .line_height(px(12.))
                        .grows_to_text()
                        .child(label),
                )
        } else {
            b.child(ic(icon, 16., color))
        };
        if ph {
            b = b
                .border_1()
                .border_dashed()
                .border_color(c(t.ui.accent))
                .bg(c(t.ui.accent_bg))
                .opacity(0.7);
        } else {
            b = b.bg(c(t.ui.bg_surface)).hover(|s| s.bg(c(t.ui.bg_hover)));
            if disabled {
                b = b.opacity(0.6);
            }
        }
        let theme = t.clone();
        let tip_title = title.clone();
        b = b.tooltip(move |_, cx| {
            Tooltip::why(
                tip_title.clone(),
                None,
                Some(words::DRAG_TO_MOVE_IT.text().to_owned()),
                &theme,
                cx,
            )
        });
        let hov = st.clone();
        let hc = cmd.to_owned();
        b = b.on_hover(move |on, _, cx| {
            let hc = hc.clone();
            hov.update(cx, |s, cx| {
                if let Some(b) = &mut s.bar_custom {
                    if *on {
                        b.hover = Some(hc);
                    } else if b.hover.as_deref() == Some(hc.as_str()) {
                        b.hover = None;
                    }
                    cx.notify();
                }
            })
        });
        let menu = st.clone();
        b = b.on_mouse_down(gpui::MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            menu.update(cx, |s, cx| {
                s.open_bar_menu(tab, cmd, at);
                cx.notify();
            })
        });
        let b = draggable(
            b,
            st,
            t,
            Carried::Button {
                command: place.to_owned(),
                size,
                from: Some(tab),
            },
            title,
            Some(icon),
        );
        tools = tools.child(b.named(move || format!("bar/{cmd}")));
        // hovered: × takes it off, the badge switches its size
        if hover.as_deref() == Some(cmd) && drag.is_none() {
            let other = if large { Size::Small } else { Size::Large };
            tools = tools
                .child(
                    corner(t, ("bar-remove", p.index + p.group * 1000), "x")
                        .left(px(p.x - scroll - 5.))
                        .top(px(p.y - 4.))
                        .tooltip({
                            let theme = t.clone();
                            move |_, cx| {
                                Tooltip::why(words::REMOVE_FROM_TAB.text(), None, None, &theme, cx)
                            }
                        })
                        .on_click(command(
                            st,
                            "command_bar.remove",
                            json!({ "tab": tab.id(), "command": cmd }),
                        ))
                        .on_hover(keep_hover(st, cmd)),
                )
                .child(
                    corner(t, ("bar-size", p.index + p.group * 1000), other.icon())
                        .left(px(p.x - scroll + p.w - 11.))
                        .top(px(p.y - 4.))
                        .tooltip({
                            let theme = t.clone();
                            move |_, cx| Tooltip::why(other.title(), None, None, &theme, cx)
                        })
                        .on_click(command(
                            st,
                            other.command(),
                            json!({ "tab": tab.id(), "command": cmd }),
                        ))
                        .on_hover(keep_hover(st, cmd)),
                );
        }
    }
    // what will sit under More at rest: a line before the first of it
    if width > 1.0 {
        let flat: Vec<Item> = crate::command_bar::flatten(groups.clone());
        let acts = if state.drawing().is_some() {
            crate::drawing_panels::bar_actions(state)
        } else {
            crate::command_bar::actions(state)
        };
        let keep = crate::command_bar::fitting(&flat, &acts, width - 20.0);
        let total = flat.iter().filter(|i| **i != Item::Separator).count();
        let kept = flat[..keep.min(flat.len())]
            .iter()
            .filter(|i| **i != Item::Separator)
            .count();
        if kept < total {
            // the kept'th button, counted through the groups
            let mut n = 0;
            let mut at = None;
            'find: for (gi, gr) in items.iter().enumerate() {
                for i in 0..gr.len() {
                    if n == kept {
                        at = Some((gi, i));
                        break 'find;
                    }
                    n += 1;
                }
            }
            if let Some(p) = at.and_then(|(gi, i)| g.placed(gi, i)) {
                let x = p.x - scroll - 3.;
                tools = tools.child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top_0()
                        .w(px(2.))
                        .h(px(f.height))
                        .bg(c(t.ui.warning)),
                );
                tools = tools.child(
                    div()
                        .id("bar-more-mark")
                        .absolute()
                        .left(px(x + 4.))
                        .top(px(-1.))
                        .px(px(4.))
                        .rounded(px(3.))
                        .bg(c(t.ui.bg_surface))
                        .text_size(px(9.5))
                        .text_color(c(t.ui.warning))
                        .child(words::kept_under_more(&(total - kept)).to_string())
                        .tooltip({
                            let theme = t.clone();
                            move |_, cx| {
                                Tooltip::why(
                                    words::UNDER_MORE_AT_REST.text(),
                                    None,
                                    Some(words::THE_WINDOW_IS_TOO_NARROW_FOR.text().to_owned()),
                                    &theme,
                                    cx,
                                )
                            }
                        }),
                );
            }
        }
        // the bar runs under Cancel and OK: it fades there, and scrolls
        let room = width - 20.0 - 270.0 * crate::kit::density_factor();
        if g.width - scroll > room {
            let mut clear = t.ui.bg_surface;
            clear.a = 0.;
            tools = tools.child(
                div()
                    .absolute()
                    .right_0()
                    .top_0()
                    .w(px(28.))
                    .h(px(f.height))
                    .bg(gpui::linear_gradient(
                        90.,
                        gpui::linear_color_stop(c(clear), 0.),
                        gpui::linear_color_stop(c(t.ui.bg_surface), 1.),
                    )),
            );
        }
    }
    let gap = crate::kit::dense(14.);
    div()
        .h(px(f.height + 10.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(m.gap))
        .px(crate::kit::dense(10.))
        .child(tools)
        .child(crate::command_bar::divider(t))
        .child(
            div()
                .flex()
                .items_center()
                .gap(gap)
                .child(finish(
                    st,
                    t,
                    cad_words::app::CANCEL.text(),
                    words::ESC.text(),
                    false,
                    "command_bar.cancel",
                ))
                .child(finish(
                    st,
                    t,
                    cad_words::app::OK.text(),
                    crate::command_bar::OK_KEYS.text(),
                    true,
                    "command_bar.done",
                )),
        )
}

/// A small round button at a hovered button's corner.
fn corner(t: &Theme, id: (&'static str, usize), icon: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .size(px(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic(icon, 10., t.ui.text))
}

/// The pointer on a corner button keeps its button hovered.
fn keep_hover(
    st: &Entity<AppState>,
    cmd: &'static str,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    let st = st.clone();
    move |on, _, cx| {
        if *on {
            st.update(cx, |s, cx| {
                if let Some(b) = &mut s.bar_custom {
                    b.hover = Some(cmd.to_owned());
                    cx.notify();
                }
            })
        }
    }
}

/// Cancel or OK at the bar's right end, as the tray draws its actions.
fn finish(
    st: &Entity<AppState>,
    t: &Theme,
    label: &'static str,
    keys: &'static str,
    primary: bool,
    id: &'static str,
) -> impl IntoElement {
    let (fg, faint) = if primary {
        (t.ui.accent_fg, t.ui.accent_fg)
    } else {
        (t.ui.text, t.ui.text_faint)
    };
    let mut el = div()
        .id(id)
        .h(crate::kit::dense(34.))
        .px(crate::kit::dense(14.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(7.))
        .rounded(crate::kit::radius(7.))
        .text_size(px(12.5))
        .text_color(c(fg))
        .children(primary.then(|| ic("check", 14., fg)))
        .child(label)
        .child(
            div()
                .opacity(0.75)
                .child(key_hint(keys.to_owned(), faint, 10.5)),
        )
        .on_click(command(st, id, Value::Null));
    el = if primary {
        el.bg(c(t.ui.accent))
            .font_weight(FontWeight::SEMIBOLD)
            .hover(|s| s.opacity(0.92))
    } else {
        el.bg(c(t.ui.bg_base)).hover(|s| s.bg(c(t.ui.bg_hover)))
    };
    el.named(move || format!("tray/{id}"))
}

// ------------------------------------------------------------- the list

/// The Commands list, an island under the bar while customising: the row's
/// tabs as categories and a search, the commands as tiles to drag onto the
/// bar (a tick on those the tab showing has; a double-click adds one at its
/// end), Divider first. Its lower edge drags to resize it.
pub fn list(st: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let s = state.bar_session()?;
    let row = state.bar_row()?;
    let showing = state.bar_tab()?;
    let t = &state.theme;
    let cats = state.row_available(row);
    let cat = s
        .category
        .as_deref()
        .and_then(BarTab::from_id)
        .filter(|c| cats.contains(c))
        .or_else(|| cats.contains(&showing).then_some(showing))
        .or_else(|| cats.first().copied())?;
    let searching = matches!(s.naming, Some((Naming::Search, _)));
    let query = match &s.naming {
        Some((Naming::Search, f)) => f.text.clone(),
        _ => s.search.clone(),
    }
    .trim()
    .to_lowercase();
    let showing_layout = state.custom_layout(showing);
    let on_tab: Vec<String> = showing_layout.commands().map(str::to_owned).collect();
    let all = crate::command_bar::catalogue(state);
    let shown: Vec<Item> = if query.is_empty() {
        crate::command_bar::offered_all(state, cat)
            .into_iter()
            .map(|(i, _)| i)
            .collect()
    } else {
        all.iter()
            .map(|(i, _)| i.clone())
            .filter(|i| match i {
                Item::Button { command, label, .. } => {
                    label.to_lowercase().contains(&query)
                        || state.commands.get(command).is_some_and(|s| s.has(&query))
                }
                Item::Separator => false,
            })
            .collect()
    };
    let h = state.settings.command_bar_list;
    // the categories and the search
    let mut side = div()
        .w(crate::kit::dense(170.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .p(crate::kit::dense(8.))
        .border_r_1()
        .border_color(c(t.ui.border));
    let search = if searching {
        div().child(field(st, state, 152.))
    } else {
        div().child(
            div()
                .id("bar-list-search")
                .h(crate::kit::dense(22.))
                .px(crate::kit::dense(6.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .rounded(crate::kit::radius(5.))
                .bg(c(t.ui.bg_base))
                .border_1()
                .border_color(c(t.ui.border))
                .text_size(px(12.))
                .text_color(c(if s.search.is_empty() {
                    t.ui.text_faint
                } else {
                    t.ui.text
                }))
                .child(ic("search", 12., t.ui.text_faint))
                .child(div().truncate().child(if s.search.is_empty() {
                    words::SEARCH.text().to_owned()
                } else {
                    s.search.clone()
                }))
                .on_click(command(st, "command_bar.search", json!({ "open": true })))
                .named(|| "bar-list/search".into()),
        )
    };
    side = side.child(search).child(div().h(crate::kit::dense(6.)));
    for ct in &cats {
        let on = *ct == cat && query.is_empty();
        let id = ct.id().into_owned();
        side = side.child(
            div()
                .id(gpui::ElementId::Name(format!("bar-cat-{id}").into()))
                .h(crate::kit::dense(24.))
                .px(crate::kit::dense(8.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(5.))
                .text_size(px(12.5))
                .text_color(c(if on {
                    t.ui.text_strong
                } else {
                    t.ui.text_muted
                }))
                .when(on, |d| d.bg(c(t.ui.bg_selected)))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(div().truncate().child(state.bar_tab_name(*ct)))
                .on_click(command(
                    st,
                    "command_bar.category",
                    json!({ "tab": id.clone() }),
                ))
                .named(move || format!("bar-cat/{id}")),
        );
    }
    // the tiles
    let (scroll_el, handle) = crate::controls::scroll_y("bar-list-tiles");
    let mut tiles = scroll_el
        .flex_1()
        .min_h_0()
        .p(crate::kit::dense(8.))
        .flex()
        .flex_wrap()
        .content_start()
        .gap(crate::kit::dense(6.));
    if query.is_empty() {
        let divider = div()
            .id("bar-list-divider")
            .w(crate::kit::dense(92.))
            .h(crate::kit::dense(60.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(crate::kit::dense(4.))
            .rounded(crate::kit::radius(7.))
            .border_1()
            .border_dashed()
            .border_color(c(t.ui.border_strong))
            .text_size(px(11.))
            .text_color(c(t.ui.text_muted))
            .cursor_grab()
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .child(
                div()
                    .w(px(1.))
                    .h(crate::kit::dense(18.))
                    .bg(c(t.ui.text_muted)),
            )
            .child(words::DIVIDER.text())
            .tooltip({
                let theme = t.clone();
                move |_, cx| {
                    Tooltip::why(
                        words::DIVIDER.text(),
                        None,
                        Some(words::DRAG_BETWEEN_TWO_BUTTONS_TO_SPLIT.text().to_owned()),
                        &theme,
                        cx,
                    )
                }
            });
        tiles = tiles.child(
            draggable(
                divider,
                st,
                t,
                Carried::Divider,
                words::DIVIDER.text().into(),
                None,
            )
            .named(|| "bar-list/divider".into()),
        );
    }
    if shown.is_empty() {
        tiles = tiles.child(
            div()
                .p(crate::kit::dense(8.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(words::NO_COMMAND_MATCHES.text()),
        );
    }
    for item in shown {
        let Item::Button {
            command: cmd,
            icon,
            label,
            ..
        } = item
        else {
            continue;
        };
        let ticked = on_tab.iter().any(|c| c == crate::app_bar_custom::slot(cmd));
        let title = state
            .commands
            .get(cmd)
            .map(|s| s.title())
            .unwrap_or(label)
            .to_owned();
        let add = st.clone();
        let tab_id = showing.id().into_owned();
        let tile = div()
            .id(gpui::ElementId::Name(format!("bar-list-{cmd}").into()))
            .relative()
            .w(crate::kit::dense(92.))
            .h(crate::kit::dense(60.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(crate::kit::dense(4.))
            .px(crate::kit::dense(4.))
            .rounded(crate::kit::radius(7.))
            .bg(c(t.ui.bg_base))
            .border_1()
            .border_color(c(if ticked {
                t.ui.border_strong
            } else {
                t.ui.border
            }))
            .text_color(c(t.ui.text))
            .cursor_grab()
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .child(ic(icon, 18., t.ui.text))
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .text_size(px(10.5))
                    .child(div().truncate().child(label)),
            )
            .children(ticked.then(|| {
                div()
                    .absolute()
                    .top(px(4.))
                    .right(px(4.))
                    .child(ic("check", 11., t.ui.accent))
            }))
            .tooltip({
                let theme = t.clone();
                let title = title.clone();
                move |_, cx| {
                    let note = if ticked {
                        words::ON_THIS_TAB_DRAG_IT_TO.text()
                    } else {
                        words::DRAG_ONTO_THE_BAR_OR_DOUBLE.text()
                    };
                    Tooltip::why(title.clone(), None, Some(note.to_owned()), &theme, cx)
                }
            })
            .on_click(move |ev, _, cx| {
                if ev.click_count() >= 2 {
                    send(
                        &add,
                        cx,
                        "command_bar.place",
                        json!({ "tab": tab_id, "command": cmd }),
                    );
                }
            });
        // from the list, the tab having it or not: let go off the bar,
        // nothing changes; on it, one the tab has moves
        let place = crate::app_bar_custom::slot(cmd);
        let size = showing_layout.size_of(place).unwrap_or(Size::Large);
        tiles = tiles.child(
            draggable(
                tile,
                st,
                t,
                Carried::Button {
                    command: place.to_owned(),
                    size,
                    from: None,
                },
                title,
                Some(icon),
            )
            .named(move || format!("bar-list/{cmd}")),
        );
    }
    // the lower edge: drag to resize, a double-click resets
    let edge = {
        let grab = st.clone();
        div()
            .id("bar-list-edge")
            .absolute()
            .left(px(8.))
            .right(px(8.))
            .bottom(px(-5.))
            .h(px(8.))
            .rounded(px(3.))
            .cursor_row_resize()
            .hover(|s| s.bg(c(t.ui.accent_bg)))
            .on_drag(ListEdge, move |_, _, window, cx| {
                let y = f32::from(window.mouse_position().y);
                grab.update(cx, |s, _| {
                    let h = s.settings.command_bar_list;
                    if let Some(b) = &mut s.bar_custom {
                        b.edge = Some((y, h));
                    }
                });
                cx.new(|_| NoGhost)
            })
            .on_click({
                let st = st.clone();
                move |ev, _, cx| {
                    if ev.click_count() >= 2 {
                        send(&st, cx, "command_bar.list_height", Value::Null);
                    }
                }
            })
            .named(|| "bar-list/edge".into())
    };
    let island = {
        let st = st.clone();
        div()
            .id("bar-list")
            .relative()
            .flex_none()
            .h(px(h))
            .flex()
            .bg(c(t.ui.bg_surface))
            .rounded(crate::kit::radius(10.))
            .on_drag_move::<ListEdge>(move |ev, _, cx| {
                let y = f32::from(ev.event.position.y);
                st.update(cx, |s, cx| {
                    let Some((y0, h0)) = s.bar_custom.as_ref().and_then(|b| b.edge) else {
                        return;
                    };
                    let h = (h0 + y - y0)
                        .clamp(crate::app_bar_custom::LIST.0, crate::app_bar_custom::LIST.2);
                    if (h - s.settings.command_bar_list).abs() >= 1. {
                        s.run("command_bar.list_height", json!({ "height": h }));
                        cx.notify();
                    }
                });
            })
            .child(side)
            .child(crate::controls::with_thumb(tiles, handle, true, t).min_w_0())
            .child(edge)
            .region(|| "bar-list".into())
    };
    Some(island.into_any_element())
}

// ------------------------------------------------------------- questions

/// Reset Tab Layout… and Delete Tab… ask first, over the window.
pub fn ask_dialog(st: &Entity<AppState>, s: &AppState) -> Option<AnyElement> {
    let ask = s.bar_ask()?;
    let t = &s.theme;
    let (title, body, ok, id, tab) = match ask {
        Ask::Reset(tab) => (
            words::reset_the_tab_tab(&s.bar_tab_name(tab)).to_string(),
            words::ITS_BUTTONS_GROUPS_AND_HEADINGS_GO.text().to_owned(),
            words::RESET.text(),
            "command_bar.reset_tab",
            tab,
        ),
        Ask::Delete(tab) => (
            words::delete_the_tab_tab(&s.bar_tab_name(tab)).to_string(),
            words::ITS_COMMANDS_STAY_IN_THE_COMMANDS.text().to_owned(),
            words::DELETE.text(),
            "command_bar.delete_tab",
            tab,
        ),
    };
    let card = div()
        .id("bar-ask")
        .w(crate::kit::dense(400.))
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
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(title),
        )
        .child(div().min_w_0().text_color(c(t.ui.text_muted)).child(body))
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(div().flex_1())
                .child(crate::file_views::button(
                    st,
                    t,
                    "bar-ask-cancel".into(),
                    cad_words::app::CANCEL.text(),
                    Some(words::ESC.text()),
                    false,
                    (id, json!({ "tab": tab.id(), "cancel": true })),
                ))
                .child(crate::file_views::button(
                    st,
                    t,
                    "bar-ask-ok".into(),
                    ok,
                    Some("↵"),
                    true,
                    (id, json!({ "tab": tab.id(), "confirm": true })),
                )),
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
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card)
            .into_any_element(),
    )
}
