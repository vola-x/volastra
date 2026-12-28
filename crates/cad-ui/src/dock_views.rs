//! The docks drawn: the icon bars,
//! the left, right and bottom docks with their panels or groups, the drop
//! zones while a drag runs, the Layout button and menu, and the group
//! popover. What they show is `AppState::layout` and `AppState::docks`;
//! every click and drop runs a command (`app_docks`).

use crate::app_state::AppState;
use crate::app_state::docks_cmd::{dragged_json, drop_json};
use crate::docks::{Dragged, Drop, Entry, Key, Kind, PanelId, Side};
use crate::kit::{TextFit as _, Tooltip, c, command, ic};
use crate::targets::Named as _;
use cad_theme::Theme;
use cad_words::ui::dock_views as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Div, ElementId, Entity, InteractiveElement, IntoElement,
    ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, anchored,
    deferred, div, point, px,
};
use serde_json::{Value, json};

/// A bar's width, and its icons'.
const BAR: f32 = 40.;
const ICON: f32 = 38.;

/// What a dock drag carries (gpui's drag payload).
#[derive(Clone, Debug)]
pub struct Carried {
    pub what: Dragged,
}

fn send(st: &Entity<AppState>, cx: &mut App, id: &'static str, args: Value) {
    st.update(cx, |s, cx| {
        s.run(id, args);
        cx.notify();
    });
}

/// An entry's name and icon for the kind showing.
pub fn entry_title(e: &Entry, kind: Kind) -> String {
    e.title(kind)
}

fn entry_icon(e: &Entry) -> String {
    e.icon()
}

/// What a drag of `e` carries, as a sentence names it: a panel's name, a
/// stack's panels', "the Tools group".
fn carried_name(e: &Entry, kind: Kind) -> String {
    match e {
        Entry::Group(g) if !g.is_stack() => words::the_kind_group(&g.title(kind)).to_string(),
        _ => cad_words::and_list(
            &e.panels()
                .iter()
                .map(|p| p.title(kind).to_owned())
                .collect::<Vec<_>>(),
        ),
    }
}

/// `el` drags `what`; a ghost with its name follows the pointer.
fn draggable(
    el: Stateful<Div>,
    st: &Entity<AppState>,
    t: &Theme,
    what: Dragged,
    label: String,
) -> Stateful<Div> {
    let st = st.clone();
    let theme = t.clone();
    el.on_drag(Carried { what }, move |carried, offset, _, cx| {
        let what = carried.what;
        st.update(cx, |s, cx| {
            s.run("dock.drag", json!({ "what": dragged_json(what) }));
            cx.notify();
        });
        let ghost = Ghost {
            label: label.clone(),
            theme: theme.clone(),
            offset: (f32::from(offset.x), f32::from(offset.y)),
        };
        cx.new(move |_| ghost)
    })
}

/// What follows the pointer while a panel is dragged: its name, by the
/// pointer. gpui draws a drag's view where its source's corner would be
/// under the pointer as pressed, so a wide header pressed in its middle put
/// the name far up and left of it: the name is moved back by where the
/// press was.
struct Ghost {
    label: String,
    theme: Theme,
    offset: (f32, f32),
}

impl gpui::Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let t = &self.theme;
        div()
            .pl(px(self.offset.0 + 12.))
            .pt(px(self.offset.1 + 10.))
            .child(
                div()
                    .px(crate::kit::dense(8.))
                    .py(crate::kit::dense(3.))
                    .rounded(crate::kit::radius(5.))
                    .bg(c(t.ui.bg_elevated))
                    .border_1()
                    .border_color(c(t.ui.border_strong))
                    .shadow(crate::kit::float_shadow(t, 4., 12.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_strong))
                    .grows_to_text()
                    .child(self.label.clone()),
            )
    }
}

/// How a drop zone lights while the drag is over it.
#[derive(Clone, Copy)]
enum Mark {
    /// A line at the zone's top, bottom, left or right edge.
    Top,
    Bottom,
    Left,
    Right,
    /// The zone filled.
    Fill,
}

/// A drop zone: lit while a drag is over it, `to` where a drop lands.
fn zone(
    st: &Entity<AppState>,
    t: &Theme,
    id: impl Into<ElementId>,
    to: Drop,
    mark: Mark,
) -> Stateful<Div> {
    let st = st.clone();
    let accent = c(t.ui.accent);
    let fill = c(t.ui.accent_bg);
    div()
        .id(id)
        .absolute()
        .drag_over::<Carried>(move |style, _, _, _| match mark {
            Mark::Top => style.border_t_2().border_color(accent),
            Mark::Bottom => style.border_b_2().border_color(accent),
            Mark::Left => style.border_l_2().border_color(accent),
            Mark::Right => style.border_r_2().border_color(accent),
            Mark::Fill => style.bg(fill).border_2().border_color(accent),
        })
        .on_drop::<Carried>(move |carried, _, cx| {
            let what = dragged_json(carried.what);
            send(
                &st,
                cx,
                "dock.move",
                json!({ "what": what, "to": drop_json(to) }),
            );
        })
}

/// Whether the drag running is a stack (or a panel): what goes in as
/// panels. A group made by name doesn't.
fn dragged_loose(s: &AppState, kind: Kind, k: Key) -> Option<Vec<PanelId>> {
    let layout = s.layout();
    let (_, e) = layout.arrangement(kind).entry(k)?;
    e.is_loose().then(|| e.panels())
}

/// Whether the drag running can go into group `g`: a panel, a stack, or
/// a section of another group.
fn can_join(s: &AppState, kind: Kind, g: u32) -> bool {
    match s.docks.drag {
        Some(Dragged::Entry(Key::Panel(_))) => true,
        Some(Dragged::Entry(k @ Key::Group(h))) => h != g && dragged_loose(s, kind, k).is_some(),
        Some(Dragged::Section(p)) => {
            s.layout().arrangement(kind).holder(p).map(|(_, k)| k) != Some(Key::Group(g))
        }
        None => false,
    }
}

/// Whether the drag running can go onto panel `t` on its own, a stack of
/// the two under its name.
fn can_merge(s: &AppState, kind: Kind, t: PanelId) -> bool {
    match s.docks.drag {
        Some(Dragged::Entry(Key::Panel(q))) | Some(Dragged::Section(q)) => q != t,
        Some(Dragged::Entry(k @ Key::Group(_))) => dragged_loose(s, kind, k).is_some(),
        None => false,
    }
}

/// Whether the drag running can go among a group's sections next to `p`.
fn can_stack(s: &AppState, kind: Kind, p: PanelId) -> bool {
    match s.docks.drag {
        Some(Dragged::Entry(Key::Panel(q))) | Some(Dragged::Section(q)) => q != p,
        Some(Dragged::Entry(k @ Key::Group(_))) => {
            dragged_loose(s, kind, k).is_some_and(|ps| !ps.contains(&p))
        }
        None => false,
    }
}

/// Records where `el` was drawn under `name` (the menu and popover open by
/// it).
pub(crate) fn anchor(s: &AppState, st: &Entity<AppState>, name: &'static str) -> impl IntoElement {
    let st = st.clone();
    let _ = s;
    gpui::canvas(
        move |bounds, _, cx| {
            st.read(cx).docks.anchors.borrow_mut().insert(
                name,
                (
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.y),
                    f32::from(bounds.size.width),
                    f32::from(bounds.size.height),
                ),
            );
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

/// One icon on a bar (`tab`: a tab in a dock's header instead).
fn icon_item(
    st: &Entity<AppState>,
    s: &AppState,
    kind: Kind,
    side: Side,
    e: &Entry,
    on: bool,
    tab: Option<bool>,
) -> Stateful<Div> {
    let t = &s.theme;
    let key = e.key();
    let title = entry_title(e, kind);
    let icon = entry_icon(e);
    let count = e.panels().len();
    let id = key.id();
    let self_drag = s.docks.drag == Some(Dragged::Entry(key));
    let theme = t.clone();
    let tip = match e {
        Entry::Group(g) if g.is_stack() => {
            let under: Vec<String> = g
                .panels
                .iter()
                .skip(1)
                .map(|p| p.title(kind).to_owned())
                .collect();
            words::title_with_under_under_it(&title, &cad_words::and_list(&under)).to_string()
        }
        Entry::Group(_) => words::title_a_group_of_count_panels(&count, &title).to_string(),
        Entry::Panel(_) => title.clone(),
    };
    let mut el = match tab {
        None => div()
            .id(SharedString::from(format!("dock-icon-{id}")))
            .relative()
            .size(crate::kit::dense(ICON))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(9.))
            .hover(|h| h.bg(c(t.ui.bg_hover)))
            .when(on, |el| el.bg(c(t.ui.bg_selected)))
            .child(ic(
                &icon,
                18.,
                if on { t.ui.accent } else { t.ui.text_muted },
            )),
        Some(wide) => div()
            .id(SharedString::from(format!("dock-tab-{id}")))
            .relative()
            .flex_none()
            .h(crate::kit::dense(26.))
            .px(crate::kit::dense(8.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(6.))
            .rounded(crate::kit::radius(7.))
            .text_size(px(12.5))
            .text_color(c(if on {
                t.ui.text_strong
            } else {
                t.ui.text_muted
            }))
            .hover(|h| h.text_color(c(t.ui.text)))
            .when(on, |el| el.bg(c(t.ui.bg_selected)))
            .child(ic(&icon, 13., t.ui.text_muted))
            .when(wide || on, |el| {
                el.child(div().grows_to_text().child(title.clone()))
            }),
    };
    if self_drag {
        el = el.opacity(0.4);
    }
    // the open one's mark on the bar's outer edge
    if tab.is_none() && on {
        el = el.child(
            div()
                .absolute()
                .top(crate::kit::dense(10.))
                .h(crate::kit::dense(18.))
                .w(px(3.))
                .rounded_full()
                .bg(c(t.ui.accent))
                .when(side == Side::Right, |m| m.right(px(-6.)))
                .when(side != Side::Right, |m| m.left(px(-6.))),
        );
    }
    let tab_click = tab.is_some();
    el = el
        .on_click(command(
            st,
            "dock.toggle",
            json!({ "entry": id, "tab": tab_click }),
        ))
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
    el = draggable(el, st, t, Dragged::Entry(key), title);
    // while a drag runs: before, after, and into a group or onto a panel
    // (a bar's and a tab's zones named apart: both show while a drag runs,
    // bars off)
    let zid = format!("{}-{id}", if tab.is_some() { "t" } else { "b" });
    if s.docks.drag.is_some() && !self_drag {
        let across = tab.is_some();
        let into = match e {
            Entry::Group(g) if can_join(s, kind, g.id) => Some(Drop::Into(g.id)),
            Entry::Panel(p) if can_merge(s, kind, *p) => Some(Drop::Merge(*p)),
            _ => None,
        };
        let edge = if into.is_some() { 0.3 } else { 0.5 };
        // the middle lights the whole icon or tab: its zone fills it, under
        // the ends' zones, which keep the pointer over them from it
        if let Some(to) = into {
            el = el.child(
                zone(st, t, format!("z-{zid}-in"), to, Mark::Fill)
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(crate::kit::radius(if across { 7. } else { 9. })),
            );
        }
        let (a, b) = if across {
            (
                zone(st, t, format!("z-{zid}-a"), Drop::Before(key), Mark::Left)
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(gpui::relative(edge)),
                zone(st, t, format!("z-{zid}-b"), Drop::After(key), Mark::Right)
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(gpui::relative(edge)),
            )
        } else {
            (
                zone(st, t, format!("z-{zid}-a"), Drop::Before(key), Mark::Top)
                    .left_0()
                    .right_0()
                    .top_0()
                    .h(gpui::relative(edge)),
                zone(st, t, format!("z-{zid}-b"), Drop::After(key), Mark::Bottom)
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(gpui::relative(edge)),
            )
        };
        let (a, b) = if into.is_some() {
            (a.occlude(), b.occlude())
        } else {
            (a, b)
        };
        el = el.child(a).child(b);
    }
    el
}

/// The empty end of a bar or tab strip: while a drag runs, a drop there
/// puts it last on that side.
fn end_zone(st: &Entity<AppState>, s: &AppState, side: Side, bar: bool) -> Div {
    let t = &s.theme;
    let mut free = div().relative().flex_1().min_w(px(24.));
    if bar {
        free = free
            .w(crate::kit::dense(ICON))
            .min_h(crate::kit::dense(24.));
    } else {
        free = free.self_stretch().my(crate::kit::dense(5.));
    }
    if s.docks.drag.is_some() {
        free = free.child(
            zone(
                st,
                t,
                format!("z-end-{}", side.id()),
                Drop::End(side),
                Mark::Fill,
            )
            .size_full()
            .rounded(crate::kit::radius(8.))
            .border_1()
            .border_color(c(t.ui.border_strong))
            .flex()
            .items_start()
            .justify_center()
            .pt(crate::kit::dense(8.))
            .child(ic("plus", 14., t.ui.text_faint)),
        );
    }
    free
}

/// The icon bar on the left or right: an icon for each panel or group,
/// the + at its foot. `ghost`: Icon Bars off, shown only while a drag
/// runs, over the dock's edge.
pub fn bar(
    st: &Entity<AppState>,
    s: &AppState,
    kind: Kind,
    side: Side,
    ghost: bool,
) -> impl IntoElement + use<> {
    let t = &s.theme;
    let open = s.dock_open(kind, side).map(|e| e.key());
    let shown = s.dock_shown(kind, side);
    let mut col = div()
        .w(crate::kit::dense(BAR))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(crate::kit::dense(4.));
    if ghost {
        col = col
            .bg(c(t.ui.bg_window))
            .rounded(crate::kit::radius(10.))
            .border_1()
            .border_color(c(t.ui.border))
            .shadow(crate::kit::float_shadow(t, 6., 18.))
            .pt(crate::kit::dense(4.));
    }
    for e in s.dock_entries(kind, side) {
        let on = shown && open == Some(e.key());
        let name = e.key().id();
        col =
            col.child(icon_item(st, s, kind, side, &e, on, None).named(|| format!("icon/{name}")));
    }
    col = col.child(end_zone(st, s, side, true));
    if !ghost {
        let theme = t.clone();
        let name: &'static str = if side == Side::Left {
            "plus-left"
        } else {
            "plus-right"
        };
        col = col.child(
            div()
                .id(SharedString::from(format!("dock-new-group-{}", side.id())))
                .relative()
                .size(crate::kit::dense(ICON))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(9.))
                .hover(|h| h.bg(c(t.ui.bg_hover)))
                .child(ic("plus", 16., t.ui.text_muted))
                .child(anchor(s, st, name))
                .on_click(command(st, "dock.new_group", json!({ "side": side.id() })))
                .tooltip(move |_, cx| {
                    Tooltip::why(
                        words::NEW_GROUP.text(),
                        None,
                        Some(words::A_GROUP_WITH_A_NAME_AND.text().into()),
                        &theme,
                        cx,
                    )
                })
                .named(|| format!("icons/{}/new-group", side.id())),
        );
    }
    col.region(|| format!("icons/{}", side.id()))
}

/// The body of panel `p` for the kind showing, at width `w`.
fn panel_body(st: &Entity<AppState>, s: &AppState, kind: Kind, p: PanelId, w: f32) -> AnyElement {
    use crate::drawing_edit::LeftTab;
    s.panel_w.set(w);
    let body = match (kind, p) {
        (Kind::Part, PanelId::Features) => crate::feature_tree::features(st, s).into_any_element(),
        (Kind::Part | Kind::Algo, PanelId::Outliner) => crate::part_panels::outliner(st, s, false),
        (Kind::Part | Kind::Assembly, PanelId::DisplayStates) => div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .pt(crate::kit::dense(4.))
            .child(crate::display_states_view::section(st, s))
            .into_any_element(),
        (Kind::Assembly, PanelId::ExplodedViews) => crate::exploded_view::list(st, s),
        (Kind::Part, PanelId::Materials) => {
            crate::part_panels::materials(st, s, cad_core::materials::LookKind::Material)
        }
        (Kind::Part | Kind::Assembly, PanelId::Finishes) => {
            crate::part_panels::materials(st, s, cad_core::materials::LookKind::Finish)
        }
        (Kind::Part | Kind::Assembly, PanelId::Variables) => crate::variables_panel::pane(st, s),
        (Kind::Part | Kind::Assembly, PanelId::Configurations) => {
            crate::configurations_view::panel(st, s)
        }
        (Kind::Part | Kind::Assembly, PanelId::ConfigurationTable) => {
            crate::configurations_view::table(st, s)
        }
        (Kind::Assembly, PanelId::Outliner) => {
            crate::assembly_panels::tree(st, s).into_any_element()
        }
        (Kind::Drawing, PanelId::Outliner) => {
            crate::drawing_panels::panel_body(st, s, LeftTab::Outliner)
        }
        (Kind::Drawing, PanelId::Models) => {
            crate::drawing_panels::panel_body(st, s, LeftTab::Models)
        }
        (Kind::Drawing, PanelId::Styles) => {
            crate::drawing_panels::panel_body(st, s, LeftTab::Styles)
        }
        (Kind::Drawing, PanelId::Variables) => {
            crate::drawing_panels::panel_body(st, s, LeftTab::Variables)
        }
        (_, PanelId::Properties) => crate::properties::render(st, s).into_any_element(),
        (Kind::Part | Kind::Assembly, PanelId::ModelProperties) => {
            crate::properties_panel::panel(st, s)
        }
        (_, PanelId::Pdm) => crate::pdm_release_views::compare_pane(st, s)
            .unwrap_or_else(|| crate::pdm_pane::panel(st, s, false)),
        (_, PanelId::Browse) => crate::pdm_pane::panel(st, s, true),
        (_, PanelId::Terminal) => match s.terminals.views.get(&s.windows.current()) {
            Some(v) => v.clone().into_any_element(),
            None => div().into_any_element(),
        },
        (Kind::Algo, PanelId::Script) => match s.scripts.views.get(&s.windows.current()) {
            Some(v) => v.clone().into_any_element(),
            None => div().into_any_element(),
        },
        (Kind::Algo, PanelId::Arguments) => crate::arguments_panel::panel(st, s),
        _ => div().into_any_element(),
    };
    // a press in it makes it the document's tab: what ⌫ and F2 act on
    // follows where the user works
    let st = st.clone();
    div()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .flex()
        .flex_col()
        .capture_any_mouse_down(move |_, _, cx| {
            st.update(cx, |s, cx| {
                if s.asked_panel() != Some(p) && tab_panel(kind, p) {
                    s.run("dock.show", json!({ "panel": p.id() }));
                    cx.notify();
                }
            })
        })
        .child(body)
        .into_any_element()
}

/// Whether `p` is one of the document's tabs (what a part's `left_tab`
/// says).
fn tab_panel(kind: Kind, p: PanelId) -> bool {
    match kind {
        Kind::Part => matches!(
            p,
            PanelId::Features
                | PanelId::Outliner
                | PanelId::Materials
                | PanelId::Finishes
                | PanelId::Variables
        ),
        Kind::Assembly => matches!(p, PanelId::Outliner | PanelId::Variables),
        Kind::Algo => false,
        Kind::Drawing => matches!(
            p,
            PanelId::Outliner | PanelId::Models | PanelId::Styles | PanelId::Variables
        ),
    }
}

/// Whether the dock's panels are all a part's tabs, which build again
/// only when the part's pane key changes (`DockPane`).
pub fn cacheable(s: &AppState, kind: Kind, side: Side) -> bool {
    kind == Kind::Part
        && s.docks.drag.is_none()
        && s.dock_open(kind, side).is_some_and(|e| {
            e.panels()
                .iter()
                .all(|p| tab_panel(Kind::Part, *p) && *p != PanelId::Properties)
        })
}

/// A dock's small header button.
fn head_button(
    st: &Entity<AppState>,
    t: &Theme,
    id: SharedString,
    icon: &'static str,
    title: &'static str,
    cmd: &'static str,
    args: Value,
) -> Stateful<Div> {
    let theme = t.clone();
    div()
        .id(id)
        .flex_none()
        .size(crate::kit::dense(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(6.))
        .hover(|h| h.bg(c(t.ui.bg_hover)))
        .child(ic(icon, 13., t.ui.text_muted))
        .on_click(command(st, cmd, args))
        .tooltip(move |_, cx| Tooltip::view(title, None, &theme, cx))
}

/// Whether a dock's header is the Features panel's: the panel on its own,
/// a group led by it, or its tab showing, in a part. What a panel puts in
/// its header after its name, the dock's or its section's: the Script
/// panel how its run stands, Run Script or Stop; the Arguments panel
/// Defaults, or that a change builds.
fn panel_head(st: &Entity<AppState>, s: &AppState, kind: Kind, p: PanelId) -> Option<AnyElement> {
    match (kind, p) {
        (Kind::Algo, PanelId::Script) => crate::app_script_run::status(st, s),
        (Kind::Algo, PanelId::Arguments) => crate::arguments_panel::head(st, s),
        _ => None,
    }
}

fn features_head(s: &AppState, kind: Kind, entry: &Entry, lead: Option<PanelId>) -> bool {
    kind == Kind::Part
        && s.active()
            .is_some_and(|d| d.state.part.is_some() && d.assembly.is_none())
        && match entry {
            Entry::Panel(p) => *p == PanelId::Features,
            Entry::Group(_) => lead == Some(PanelId::Features),
        }
}

/// The Features panel's ⋯ (more options): its menu where it was clicked.
fn more_button(st: &Entity<AppState>, t: &Theme, side: Side) -> impl IntoElement {
    let theme = t.clone();
    let open = st.clone();
    div()
        .id(SharedString::from(format!("dock-more-{}", side.id())))
        .flex_none()
        .size(crate::kit::dense(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(6.))
        .hover(|h| h.bg(c(t.ui.bg_hover)))
        .child(ic("more", 15., t.ui.text_muted))
        .on_click(move |ev, _, cx| {
            let at = (f32::from(ev.position().x), f32::from(ev.position().y));
            open.update(cx, |s, cx| {
                s.open_features_more(at);
                cx.notify();
            })
        })
        .tooltip(move |_, cx| Tooltip::view(words::MORE_OPTIONS.text(), None, &theme, cx))
        .named(move || format!("dock/{}/more", side.id()))
}

/// The tag a dock's title carries for the Features panel of a part in
/// Freeform: the mode, in the accent.
fn freeform_tag(t: &Theme) -> Div {
    div()
        .flex_none()
        .px(crate::kit::dense(6.))
        .rounded(crate::kit::radius(5.))
        .border_1()
        .border_color(c(t.ui.accent))
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(c(t.ui.accent))
        .child(words::FREEFORM.text())
}

/// A dock: its header (title or tabs, the group's pencil, −) and its
/// panel or group, `w` wide (and `h` high at the bottom).
pub fn dock(
    st: &Entity<AppState>,
    s: &AppState,
    kind: Kind,
    side: Side,
    w: f32,
    h: f32,
) -> AnyElement {
    let t = &s.theme;
    let Some(entry) = s.dock_open(kind, side) else {
        return div().into_any_element();
    };
    let bars = s.layout().icon_bars;
    let row = side == Side::Bottom;
    let tabs = row || !bars;
    let each = !s.settings.one_island;
    let key = entry.key();
    let title = entry_title(&entry, kind);
    // a group's first section named as the dock is (a stack's always):
    // the dock's header is that section's, its fold and its drag, rather
    // than the same name twice; the group moves
    // by its icon. Tabs name the entries, not the section: not there.
    let lead: Option<PanelId> = match &entry {
        Entry::Group(g) if !tabs => g
            .panels
            .iter()
            .copied()
            .find(|p| s.panel_applies(*p))
            .filter(|p| p.title(kind) == title),
        _ => None,
    };
    let mut head = div()
        .flex_none()
        .h(crate::kit::dense(38.))
        .px(crate::kit::dense(6.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(2.));
    if tabs {
        let mut strip = div()
            .flex_1()
            .min_w_0()
            .self_stretch()
            .flex()
            .items_center()
            .gap(crate::kit::dense(2.))
            .overflow_hidden();
        for e in s.dock_entries(kind, side) {
            let on = e.key() == key;
            let name = e.key().id();
            strip = strip.child(
                icon_item(st, s, kind, side, &e, on, Some(row))
                    .named(|| format!("dock-tab/{name}")),
            );
        }
        strip = strip.child(end_zone(st, s, side, false));
        head = head.child(strip);
        if !row {
            head = head.child(
                head_button(
                    st,
                    t,
                    SharedString::from(format!("dock-new-group-tab-{}", side.id())),
                    "plus",
                    words::NEW_GROUP.text(),
                    "dock.new_group",
                    json!({ "side": side.id() }),
                )
                .named(|| format!("dock/{}/new-group", side.id())),
            );
        }
    } else {
        let theme = t.clone();
        let tip = match lead {
            Some(p) => words::drag_kind_out_on_its_own(&p.title(kind)).to_string(),
            None => words::drag_kind_onto_the_other_bar(
                &(if entry.is_loose() {
                    words::ONTO_A_PANEL_OR_INTO_A.text()
                } else {
                    ""
                }),
                &carried_name(&entry, kind),
            )
            .to_string(),
        };
        let what = lead.map_or(Dragged::Entry(key), Dragged::Section);
        let label = div()
            .id(SharedString::from(format!("dock-title-{}", side.id())))
            .flex_1()
            .min_w_0()
            .h(crate::kit::dense(30.))
            .px(crate::kit::dense(8.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .rounded(crate::kit::radius(7.))
            .hover(|h| h.bg(c(t.ui.bg_hover)))
            .child(ic(&entry_icon(&entry), 13., t.ui.text_muted))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(title.clone()),
            )
            // right after the name
            .when(
                features_head(s, kind, &entry, lead) && s.active().is_some_and(|d| d.is_free()),
                |l| l.child(freeform_tag(t)),
            )
            .child(div().flex_1())
            .when(lead.is_some(), |l| {
                l.child(ic("grip", 12., t.ui.text_faint))
            })
            .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
        let label = if s.docks.drag == Some(what) {
            label.opacity(0.4)
        } else {
            label
        };
        if let Some(p) = lead {
            head = head.child(fold_button(st, t, p, s.docks.folds.contains(&p)));
        }
        head = head.child(
            draggable(label, st, t, what, title.clone())
                .named(|| format!("dock/{}/title", side.id())),
        );
    }
    // a stack goes by its first panel: nothing to edit
    if let Entry::Group(g) = &entry
        && !g.is_stack()
    {
        let name: &'static str = match side {
            Side::Left => "edit-left",
            Side::Right => "edit-right",
            Side::Bottom => "edit-bottom",
        };
        head = head.child(
            head_button(
                st,
                t,
                SharedString::from(format!("dock-edit-group-{}", side.id())),
                "pencil",
                words::EDIT_GROUP.text(),
                "dock.edit_group",
                json!({ "id": g.id }),
            )
            .relative()
            .child(anchor(s, st, name))
            .named(|| format!("dock/{}/edit", side.id())),
        );
    }
    // the Features panel's ⋯: Convert to Freeform…, or
    // to Features, semi-hidden beside its −
    if features_head(s, kind, &entry, lead) {
        head = head.child(more_button(st, t, side));
    }
    // what the panel the header names puts after its name
    let named = match &entry {
        Entry::Panel(p) if !tabs => Some(*p),
        Entry::Group(_) => lead,
        _ => None,
    };
    if let Some(extra) = named.and_then(|p| panel_head(st, s, kind, p)) {
        head = head.child(extra);
    }
    let hide: &'static str = match side {
        Side::Left => "window.toggle_tree",
        Side::Right => "window.toggle_properties",
        Side::Bottom => "window.toggle_bottom",
    };
    let hide_title: &'static str = match side {
        Side::Left => words::HIDE_THE_LEFT_DOCK.text(),
        Side::Right => words::HIDE_THE_RIGHT_DOCK.text(),
        Side::Bottom => words::HIDE_THE_BOTTOM_DOCK.text(),
    };
    head = head.child(
        head_button(
            st,
            t,
            SharedString::from(format!("dock-hide-{}", side.id())),
            "minus",
            hide_title,
            hide,
            Value::Null,
        )
        .named(|| format!("dock/{}/hide", side.id())),
    );
    let island = |d: Div| d.bg(c(t.ui.bg_surface)).rounded(crate::kit::radius(10.));
    // a group of islands: its header in the topmost one; side by side at the bottom, its tabs over them all
    let merge = each && !row && matches!(entry, Entry::Group(_));
    let mut head = Some(head);
    let mut body = div().flex_1().min_h_0().min_w_0().flex();
    body = if row {
        body.flex_row()
    } else {
        body.flex_col()
    };
    let inner_w = w;
    match &entry {
        Entry::Panel(p) => {
            if s.panel_applies(*p) {
                let mut solo = div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(panel_body(st, s, kind, *p, inner_w));
                // a panel on its own is one island, its header in it
                solo = solo.rounded_b(crate::kit::radius(10.));
                // dropped on, what is dragged goes under it
                if can_merge(s, kind, *p) {
                    solo = solo.relative().child(
                        zone(
                            st,
                            t,
                            format!("z-solo-{}", p.id()),
                            Drop::Merge(*p),
                            Mark::Bottom,
                        )
                        .top_0()
                        .left_0()
                        .size_full(),
                    );
                }
                body = body.child(solo.region(|| format!("panel/{}", p.id())));
            }
        }
        Entry::Group(g) => {
            let shown: Vec<PanelId> = g
                .panels
                .iter()
                .copied()
                .filter(|p| s.panel_applies(*p))
                .collect();
            if g.panels.is_empty() {
                let mut hint = div()
                    .id(SharedString::from(format!("dock-empty-{}", g.id)))
                    .relative()
                    .flex_1()
                    .m(crate::kit::dense(if each && !merge { 0. } else { 8. }))
                    .p(crate::kit::dense(16.))
                    .rounded(crate::kit::radius(8.))
                    .border_1()
                    .border_color(c(t.ui.border_strong))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_center()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(
                        div()
                            .min_w_0()
                            .child(words::title_is_empty_drag_a_panels(&title).to_string()),
                    );
                if each && !merge {
                    hint = hint.bg(c(t.ui.bg_surface));
                }
                if can_join(s, kind, g.id) {
                    hint = hint.child(
                        zone(
                            st,
                            t,
                            format!("z-empty-{}", g.id),
                            Drop::Into(g.id),
                            Mark::Fill,
                        )
                        .size_full()
                        .top_0()
                        .left_0()
                        .rounded(crate::kit::radius(8.)),
                    );
                }
                body = body.child(if merge {
                    island(div().flex_1().flex().flex_col())
                        .children(head.take())
                        .child(hint)
                        .into_any_element()
                } else {
                    hint.into_any_element()
                });
            } else if shown.is_empty() {
                let text = div()
                    .p(crate::kit::dense(14.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_faint))
                    .child(words::nothing_in_title_has_anything_to(&title).to_string());
                body = body.child(if merge {
                    island(div().flex_none().flex().flex_col())
                        .children(head.take())
                        .child(text)
                } else {
                    text
                });
            }
            let layout = s.layout();
            let shares = &layout.arrangement(kind).shares;
            let total: f32 = shown
                .iter()
                .filter(|p| !s.docks.folds.contains(p) || row)
                .map(|p| shares.get(p).copied().unwrap_or(1.))
                .sum::<f32>()
                .max(0.0001);
            let folds: Vec<bool> = shown
                .iter()
                .map(|p| !row && s.docks.folds.contains(p))
                .collect();
            for (i, p) in shown.iter().enumerate() {
                let folded = folds[i];
                let weight = shares.get(p).copied().unwrap_or(1.);
                // a sash between two open sections
                if i > 0 && !folded && !folds[i - 1] {
                    body = body.child(
                        sash(st, s, shown[i - 1], *p, row).named(|| format!("sash/{}", p.id())),
                    );
                } else if i > 0 && each {
                    body = body.child(div().flex_none().size(crate::kit::dense(6.)));
                }
                let sw = if row { w * weight / total } else { w };
                let lead_head = if merge && i == 0 { head.take() } else { None };
                let bare = lead == Some(*p);
                body = body.child(
                    section(
                        st,
                        s,
                        kind,
                        *p,
                        folded,
                        weight,
                        sw,
                        row,
                        each,
                        i == 0,
                        bare,
                        lead_head,
                    )
                    .region(|| format!("panel/{}", p.id())),
                );
            }
        }
    }
    let mut d = div()
        .w(px(w))
        .flex_none()
        .flex()
        .flex_col()
        .overflow_hidden();
    if row {
        d = d.h(px(h));
    } else {
        d = d.h_full();
    }
    if each && matches!(entry, Entry::Group(_)) {
        // a group: an island for each of its panels, the header in the
        // topmost (or over them, at the bottom)
        d = d
            .gap(crate::kit::dense(6.))
            .children(head.map(island))
            .child(body);
    } else {
        d = island(d).children(head).child(body);
    }
    d.region(|| format!("dock/{}", side.id()))
        .into_any_element()
}

/// A section's fold button.
fn fold_button(
    st: &Entity<AppState>,
    t: &Theme,
    p: PanelId,
    folded: bool,
) -> impl IntoElement + use<> {
    div()
        .id(SharedString::from(format!("dock-fold-{}", p.id())))
        .size(crate::kit::dense(20.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(5.))
        .hover(|h| h.bg(c(t.ui.bg_hover)))
        .child(ic(
            if folded {
                "chevron-right"
            } else {
                "chevron-down"
            },
            11.,
            t.ui.text_muted,
        ))
        .on_click(command(st, "dock.fold", json!({ "panel": p.id() })))
        .named(|| format!("fold/{}", p.id()))
}

/// A group's section: its header (fold, name, drag) over its panel;
/// `bare`, none of its own (the dock's header is its, [`dock`]).
#[allow(clippy::too_many_arguments)]
fn section(
    st: &Entity<AppState>,
    s: &AppState,
    kind: Kind,
    p: PanelId,
    folded: bool,
    weight: f32,
    w: f32,
    row: bool,
    each: bool,
    first: bool,
    bare: bool,
    lead: Option<Div>,
) -> Stateful<Div> {
    let t = &s.theme;
    let title = p.title(kind).to_owned();
    let mut head = div()
        .id(SharedString::from(format!("dock-section-{}", p.id())))
        .flex_none()
        .h(crate::kit::dense(30.))
        .pl(crate::kit::dense(4.))
        .pr(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(4.));
    if !row {
        head = head.child(fold_button(st, t, p, folded));
    }
    head = head
        .child(ic(p.icon(), 13., t.ui.text_muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_muted))
                .child(title.clone()),
        )
        .children(panel_head(st, s, kind, p))
        .child(ic("grip", 12., t.ui.text_faint));
    let head = draggable(head, st, t, Dragged::Section(p), title);
    let mut sec = div()
        .id(SharedString::from(format!("dock-sec-{}", p.id())))
        .relative()
        .min_w_0()
        .when(!bare, |d| d.min_h(crate::kit::dense(30.)))
        .flex()
        .flex_col()
        .overflow_hidden();
    if folded {
        sec = sec.flex_none();
    } else {
        let style = sec.style();
        style.flex_grow = Some(weight);
        style.flex_shrink = Some(1.);
        style.flex_basis = Some(px(0.).into());
    }
    if each {
        sec = sec.bg(c(t.ui.bg_surface)).rounded(crate::kit::radius(10.));
    } else if !first {
        sec = if row {
            sec.border_l_1().border_color(c(t.ui.border))
        } else {
            sec.border_t_1().border_color(c(t.ui.border))
        };
    }
    if s.docks.drag == Some(Dragged::Section(p)) {
        sec = sec.opacity(0.4);
    }
    // its size as drawn, for the sash beside it
    let rec = st.clone();
    sec = sec.child(
        gpui::canvas(
            move |bounds, _, cx| {
                let v = if row {
                    f32::from(bounds.size.width)
                } else {
                    f32::from(bounds.size.height)
                };
                rec.read(cx).docks.section_px.borrow_mut().insert(p, v);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full(),
    );
    // the group's header, in its topmost island
    sec = sec.children(lead);
    if !bare {
        sec = sec.child(head.named(|| format!("section/{}", p.id())));
    }
    if !folded {
        sec = sec.child(panel_body(st, s, kind, p, w));
    }
    if can_stack(s, kind, p) {
        let (a, b) = if row {
            (
                zone(
                    st,
                    t,
                    format!("zs-{}-a", p.id()),
                    Drop::BeforeSection(p),
                    Mark::Left,
                )
                .top_0()
                .bottom_0()
                .left_0()
                .w(gpui::relative(0.5)),
                zone(
                    st,
                    t,
                    format!("zs-{}-b", p.id()),
                    Drop::AfterSection(p),
                    Mark::Right,
                )
                .top_0()
                .bottom_0()
                .right_0()
                .w(gpui::relative(0.5)),
            )
        } else {
            (
                zone(
                    st,
                    t,
                    format!("zs-{}-a", p.id()),
                    Drop::BeforeSection(p),
                    Mark::Top,
                )
                .left_0()
                .right_0()
                .top_0()
                .h(gpui::relative(0.5)),
                zone(
                    st,
                    t,
                    format!("zs-{}-b", p.id()),
                    Drop::AfterSection(p),
                    Mark::Bottom,
                )
                .left_0()
                .right_0()
                .bottom_0()
                .h(gpui::relative(0.5)),
            )
        };
        sec = sec.child(a).child(b);
    }
    sec
}

/// The gap between two of a group's sections: dragged, it shares their
/// room; a double-click shares it evenly.
fn sash(
    st: &Entity<AppState>,
    s: &AppState,
    a: PanelId,
    b: PanelId,
    across: bool,
) -> Stateful<Div> {
    let t = &s.theme;
    let on = s.docks.sash.is_some_and(|x| x.b == b);
    let down = st.clone();
    let id = SharedString::from(format!("dock-sash-{}", b.id()));
    let line = div().rounded_full().bg(c(if on {
        t.ui.accent
    } else {
        cad_theme::Rgba::default()
    }));
    let line = if across {
        line.w(crate::kit::dense(2.)).h_full()
    } else {
        line.h(crate::kit::dense(2.)).w_full()
    };
    let group: SharedString = format!("sash-{}", b.id()).into();
    let hover = t.ui.border_strong;
    let gname = group.clone();
    let mut el = div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .group(group)
        .child(line.group_hover(gname, move |h| h.bg(c(hover))));
    el = if across {
        el.w(crate::kit::dense(6.))
            .self_stretch()
            .cursor(gpui::CursorStyle::ResizeLeftRight)
    } else {
        el.h(crate::kit::dense(6.))
            .w_full()
            .cursor(gpui::CursorStyle::ResizeUpDown)
    };
    el.on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
        cx.stop_propagation();
        down.update(cx, |s, cx| {
            if ev.click_count >= 2 {
                s.run(
                    "dock.shares",
                    json!({ "a": a.id(), "b": b.id(), "even": true }),
                );
            } else {
                let kind = s.dock_kind().unwrap_or(Kind::Part);
                let layout = s.layout().into_owned();
                let shares = &layout.arrangement(kind).shares;
                let px_of =
                    |p: PanelId| s.docks.section_px.borrow().get(&p).copied().unwrap_or(100.);
                let pos = if across {
                    f32::from(ev.position.x)
                } else {
                    f32::from(ev.position.y)
                };
                s.docks.sash = Some(crate::docks::Sash {
                    a,
                    b,
                    across,
                    start: pos,
                    size_a: px_of(a),
                    size_b: px_of(b),
                    weight_a: shares.get(&a).copied().unwrap_or(1.),
                    weight_b: shares.get(&b).copied().unwrap_or(1.),
                });
            }
            cx.notify();
        })
    })
}

/// A sash being dragged, the pointer at `pos`: the two sections' new
/// weights, each at least 60 px.
pub fn sash_moved(s: &mut AppState, x: f32, y: f32, done: bool) {
    let Some(sh) = s.docks.sash else {
        return;
    };
    let pos = if sh.across { x } else { y };
    let total = sh.size_a + sh.size_b;
    if total <= 0. {
        return;
    }
    let least = crate::kit::dense_f(60.).min(total / 2.);
    let a = (sh.size_a + pos - sh.start).clamp(least, total - least);
    let k = (sh.weight_a + sh.weight_b) / total;
    let (wa, wb) = (a * k, (total - a) * k);
    s.run(
        "dock.shares",
        json!({ "a": sh.a.id(), "b": sh.b.id(), "wa": wa, "wb": wb, "done": done }),
    );
}

/// The bottom dock's top edge: dragged, its height; a double-click its
/// default.
pub fn bottom_edge(st: &Entity<AppState>, s: &AppState) -> Stateful<Div> {
    let t = &s.theme;
    let on = s.docks.edge.is_some_and(|(side, ..)| side == Side::Bottom);
    let down = st.clone();
    div()
        .id("bottom-dock-edge")
        .absolute()
        .left_0()
        .right_0()
        .top(px(-6.))
        .h(crate::kit::dense(6.))
        .flex()
        .items_center()
        .cursor(gpui::CursorStyle::ResizeUpDown)
        .group("bottom-dock-edge")
        .child(
            div()
                .h(crate::kit::dense(2.))
                .w_full()
                .rounded_full()
                .bg(c(if on {
                    t.ui.accent
                } else {
                    cad_theme::Rgba::default()
                }))
                .group_hover("bottom-dock-edge", |h| h.bg(c(t.ui.border_strong))),
        )
        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            down.update(cx, |s, cx| {
                if ev.click_count >= 2 {
                    s.run("dock.size", json!({ "side": "bottom", "reset": true }));
                } else {
                    let h = s.layout().sizes.bottom;
                    s.docks.edge = Some((Side::Bottom, f32::from(ev.position.y), h));
                }
                cx.notify();
            })
        })
}

/// While a drag runs: the band at the bottom of the view a drop docks
/// it in (not for what is at the bottom already).
pub fn bottom_zone(st: &Entity<AppState>, s: &AppState, kind: Kind) -> Option<Stateful<Div>> {
    let what = s.docks.drag?;
    let t = &s.theme;
    let arr = s.layout().arrangement(kind).clone();
    let name = match what {
        Dragged::Entry(k) => {
            let (side, e) = arr.entry(k)?;
            if side == Side::Bottom {
                return None;
            }
            carried_name(e, kind)
        }
        Dragged::Section(p) => p.title(kind).to_owned(),
    };
    Some(
        zone(st, t, "z-bottom-band", Drop::End(Side::Bottom), Mark::Fill)
            .left(crate::kit::dense(24.))
            .right(crate::kit::dense(24.))
            .bottom(crate::kit::dense(12.))
            .h(crate::kit::dense(120.))
            .rounded(crate::kit::radius(10.))
            .border_1()
            .border_color(c(t.ui.border_strong))
            .bg(c(t.ui.bg_window.with_alpha(0.6)))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.5))
            .text_color(c(t.ui.text_muted))
            .child(words::dock_name_at_the_bottom(&name).to_string()),
    )
}

/// The title bar's Layout button: the layout showing, its menu.
pub fn layout_button(st: &Entity<AppState>, s: &AppState) -> impl IntoElement + use<> {
    let t = &s.theme;
    let theme = t.clone();
    let name = s.layout().name.clone();
    div()
        .id("layout-button")
        .relative()
        .flex_none()
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .text_size(px(12.5))
        .text_color(c(t.ui.text))
        .hover(|h| h.bg(c(t.ui.bg_hover)))
        .when(s.docks.menu, |el| el.bg(c(t.ui.bg_hover)))
        .child(ic("dock-layout", 15., t.ui.text_muted))
        .child(div().grows_to_text().child(name))
        .child(ic("chevron-down", 10., t.ui.text_muted))
        .child(anchor(s, st, "layout"))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(command(st, "layout.menu", Value::Null))
        .tooltip(move |_, cx| {
            Tooltip::view(words::LAYOUTS_SWITCH_SAVE_RENAME.text(), None, &theme, cx)
        })
        .named(|| "title/layout.menu".into())
}

/// A menu row: a radio for a layout, a command's name, greyed with why.
#[allow(clippy::too_many_arguments)]
fn menu_row(
    st: &Entity<AppState>,
    t: &Theme,
    id: SharedString,
    label: String,
    side: Option<String>,
    radio: Option<bool>,
    run: Option<(&'static str, Value)>,
    why: Option<&'static str>,
) -> impl IntoElement + use<> {
    // a layout by its name, else what the row does: `layout/save-as`
    let name = match radio {
        Some(_) => format!("layout/{label}"),
        None => format!("layout/{}", id.strip_prefix("layout-").unwrap_or(&id)),
    };
    let off = run.is_none();
    let mut row = div()
        .id(id)
        .h(crate::kit::dense(30.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(9.))
        .rounded(crate::kit::radius(6.));
    if let Some(on) = radio {
        let dot = div()
            .flex_none()
            .size(px(12.))
            .rounded_full()
            .border_color(c(if on { t.ui.accent } else { t.ui.text_faint }));
        row = row.child(if on { dot.border_4() } else { dot.border_1() });
    }
    row = row
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c(if off { t.ui.text_faint } else { t.ui.text }))
                .child(label),
        )
        .children(side.map(|s| {
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(s)
        }));
    match run {
        Some((cmd, args)) => row
            .hover(|h| h.bg(c(t.ui.bg_hover)))
            .on_click(command(st, cmd, args)),
        None => {
            let theme = t.clone();
            match why {
                Some(why) => row.tooltip(move |_, cx| Tooltip::view(why, None, &theme, cx)),
                None => row,
            }
        }
    }
    .named(|| name)
}

/// A field being typed in the menu or the popover: a press puts the caret
/// where it lands, a drag selects (field_mouse).
fn name_field(st: &Entity<AppState>, s: &AppState, t: &Theme) -> Stateful<Div> {
    let mut f = div()
        .id("dock-name-field")
        .h(crate::kit::dense(30.))
        .px(crate::kit::dense(10.))
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.accent))
        .text_color(c(t.ui.text_strong))
        .cursor_text();
    let Some(buf) = &s.docks.field else {
        return f;
    };
    let mouse = crate::field_mouse::Mouse::new(
        st,
        &buf.text,
        crate::assets::SANS,
        12.5,
        crate::field_mouse::buf(|s| s.docks.field.as_mut()),
        |_| {},
    );
    f = f.child(mouse.wrap(crate::drawing_panels::typed_text(t, buf)));
    mouse.on(f)
}

fn note(t: &Theme, text: String) -> Div {
    div()
        .px(crate::kit::dense(8.))
        .pb(crate::kit::dense(6.))
        .pt(crate::kit::dense(2.))
        .text_size(px(11.5))
        .line_height(px(16.))
        .text_color(c(t.ui.text_muted))
        .child(div().min_w_0().child(text))
}

fn separator(t: &Theme) -> Div {
    div()
        .h(px(1.))
        .mx(crate::kit::dense(4.))
        .my(crate::kit::dense(5.))
        .bg(c(t.ui.border))
}

/// A layer over the window that closes what is open on a press outside it.
fn layer(st: &Entity<AppState>, id: &'static str, close: (&'static str, Value)) -> Stateful<Div> {
    let st = st.clone();
    div()
        .id(id)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
            send(&st, cx, close.0, close.1.clone());
        })
}

fn card(t: &Theme, w: f32) -> Div {
    div()
        .w(crate::kit::dense(w))
        .p(crate::kit::dense(5.))
        .rounded(crate::kit::radius(9.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 10., 30.))
        .flex()
        .flex_col()
        .occlude()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// The app's layout's Reset, beside its row in the Layout menu: asks, then
/// puts it back as it comes; greyed while it is.
fn reset_button(st: &Entity<AppState>, s: &AppState) -> AnyElement {
    let t = &s.theme;
    let changed = s.settings.layouts.cad_changed();
    let theme = t.clone();
    let b = div()
        .id("layout-reset")
        .flex_none()
        .h(crate::kit::dense(22.))
        .px(crate::kit::dense(8.))
        .mr(crate::kit::dense(4.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(5.))
        .border_1()
        .border_color(c(t.ui.border))
        .text_size(px(11.5))
        .text_color(c(if changed { t.ui.text } else { t.ui.text_faint }))
        .child(words::RESET.text());
    if changed {
        b.cursor_pointer()
            .hover(|h| h.bg(c(t.ui.bg_hover)))
            .tooltip(move |_, cx| {
                Tooltip::view(
                    words::PUT_VOLASTRAS_LAYOUT_BACK_AS_IT.text(),
                    None,
                    &theme,
                    cx,
                )
            })
            .on_click(command(st, "layout.reset", Value::Null))
    } else {
        b.tooltip(move |_, cx| {
            Tooltip::why(
                words::RESET.text().to_owned(),
                None,
                Some(words::VOLASTRAS_LAYOUT_IS_AS_IT_COMES.text().to_owned()),
                &theme,
                cx,
            )
        })
    }
    .named(|| "layout/reset".to_owned())
    .into_any_element()
}

/// Reset's question, over the window: the app's layout back as it comes,
/// with Save Layout As… to keep a copy first.
pub fn layout_reset_dialog(st: &Entity<AppState>, s: &AppState) -> Option<AnyElement> {
    if !s.docks.resetting {
        return None;
    }
    let t = &s.theme;
    let card = div()
        .id("layout-reset-dialog")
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
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::RESET_VOLASTRAS_LAYOUT.text()),
        )
        .child(
            div()
                .min_w_0()
                .text_color(c(t.ui.text_muted))
                .child(words::THIS_WILL_RESET_ALL_CHANGES_TO.text()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(crate::file_views::button(
                    st,
                    t,
                    "layout-reset-save-as".into(),
                    words::SAVE_LAYOUT_AS.text(),
                    None,
                    false,
                    ("layout.save_as", Value::Null),
                ))
                .child(div().flex_1())
                .child(crate::file_views::button(
                    st,
                    t,
                    "layout-reset-cancel".into(),
                    cad_words::app::CANCEL.text(),
                    Some(words::ESC.text()),
                    false,
                    ("layout.reset", json!({ "cancel": true })),
                ))
                .child(crate::file_views::button(
                    st,
                    t,
                    "layout-reset-ok".into(),
                    words::RESET.text(),
                    Some("↵"),
                    true,
                    ("layout.reset", json!({ "confirm": true })),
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

/// The Layout menu, open under its button.
pub fn layout_menu(st: &Entity<AppState>, s: &AppState) -> Option<AnyElement> {
    if !s.docks.menu {
        return None;
    }
    let t = &s.theme;
    let cad = s.settings.layouts.is_cad();
    let current = s.layout().name.clone();
    let mut menu = card(t, 312.).child(
        div()
            .px(crate::kit::dense(8.))
            .pt(crate::kit::dense(6.))
            .pb(crate::kit::dense(4.))
            .text_size(px(12.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(c(t.ui.text_muted))
            .child(words::LAYOUTS.text()),
    );
    for (i, name) in s.settings.layouts.names().into_iter().enumerate() {
        let on = name == current;
        let row = menu_row(
            st,
            t,
            SharedString::from(format!("layout-{i}")),
            name.clone(),
            None,
            Some(on),
            Some(("layout.switch", json!({ "name": name }))),
            None,
        );
        menu = menu.child(if i == 0 {
            // the app's alone has Reset: back as it comes
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(4.))
                .child(div().flex_1().min_w_0().child(row))
                .child(reset_button(st, s))
                .into_any_element()
        } else {
            row.into_any_element()
        });
    }
    if let Some(rename) = s.docks.naming {
        menu = menu
            .child(
                div()
                    .px(crate::kit::dense(4.))
                    .pt(crate::kit::dense(4.))
                    .child(name_field(st, s, t)),
            )
            .child(note(
                t,
                words::current_keeps_it_esc_cancels(
                    &(if rename {
                        words::rename_current(&current).to_string()
                    } else {
                        words::a_copy_of_current(&current).to_string()
                    }),
                )
                .to_string(),
            ));
    }
    menu = menu.child(note(
        t,
        if cad {
            words::CHANGES_ARE_SAVED_TO_VOLASTRAS_LAYOUT
                .text()
                .to_owned()
        } else {
            words::changes_are_saved_to_current_as(&current).to_string()
        },
    ));
    let why = words::VOLASTRAS_LAYOUT_CANNOT_BE_RENAMED_OR.text();
    menu = menu
        .child(separator(t))
        .child(menu_row(
            st,
            t,
            "layout-save-as".into(),
            words::SAVE_LAYOUT_AS.text().into(),
            None,
            None,
            Some(("layout.save_as", Value::Null)),
            None,
        ))
        .child(menu_row(
            st,
            t,
            "layout-rename".into(),
            words::RENAME_LAYOUT.text().into(),
            None,
            None,
            (!cad).then(|| ("layout.rename", Value::Null)),
            Some(why),
        ))
        .child(menu_row(
            st,
            t,
            "layout-delete".into(),
            words::DELETE_LAYOUT.text().into(),
            None,
            None,
            (!cad).then(|| ("layout.delete", Value::Null)),
            Some(why),
        ))
        .child(separator(t));
    let bars = s.layout().icon_bars;
    let toggle = st.clone();
    menu = menu
        .child(
            div()
                .id("layout-icon-bars")
                .h(crate::kit::dense(30.))
                .px(crate::kit::dense(8.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(9.))
                .rounded(crate::kit::radius(6.))
                .hover(|h| h.bg(c(t.ui.bg_hover)))
                .child(div().flex_1().child(words::ICON_BARS.text()))
                .child(crate::controls::switch(
                    "layout-icon-bars-switch",
                    t,
                    bars,
                    move |_, _, cx| send(&toggle, cx, "dock.toggle_icon_bars", Value::Null),
                ))
                .on_click(command(st, "dock.toggle_icon_bars", Value::Null)),
        )
        .child(note(t, words::OFF_EACH_SIDE_DOCK_SHOWS_ITS.text().into()));
    // an island each, or one per group: each is the default
    let one = s.settings.one_island;
    let pick = st.clone();
    menu = menu.child(
        div()
            .px(crate::kit::dense(8.))
            .py(crate::kit::dense(4.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(9.))
            .child(div().flex_1().child(words::A_GROUPS_PANELS.text()))
            .child(crate::controls::segmented(
                "layout-islands",
                t,
                crate::controls::Tone::Subtle,
                vec![
                    crate::controls::Segment::new(false, words::AN_ISLAND_EACH.text()),
                    crate::controls::Segment::new(true, words::ONE_ISLAND.text()),
                ],
                Some(&one),
                move |one, _, cx| send(&pick, cx, "dock.group_islands", json!({ "one": one })),
            )),
    );
    let (x, y, w, h) = s
        .docks
        .anchors
        .borrow()
        .get("layout")
        .copied()
        .unwrap_or((1600., 8., 120., 26.));
    let menu_w = crate::kit::dense_f(312.);
    let at = point(px((x + w - menu_w).max(8.)), px(y + h + 4.));
    let layer = layer(
        st,
        "layout-menu-layer",
        ("layout.menu", json!({ "open": false })),
    )
    .child(
        anchored()
            .position(at)
            .snap_to_window_with_margin(px(8.))
            .child(menu),
    )
    .region(|| "layout/away".into());
    Some(deferred(layer).priority(10).into_any_element())
}

/// The group popover: a new group's name and icon, or a group's to edit.
pub fn group_popover(st: &Entity<AppState>, s: &AppState) -> Option<AnyElement> {
    let pop = s.docks.popover.as_ref()?;
    let t = &s.theme;
    let editing = pop.editing.is_some();
    let mut grid = div().flex().flex_wrap().gap(crate::kit::dense(4.));
    for icon in crate::docks::GROUP_ICONS {
        let on = pop.icon == icon;
        let mut b = div()
            .id(SharedString::from(format!("group-icon-{icon}")))
            .w(crate::kit::dense(40.))
            .h(crate::kit::dense(34.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(7.))
            .bg(c(t.ui.bg_base))
            .child(ic(
                icon,
                16.,
                if on { t.ui.accent } else { t.ui.text_muted },
            ))
            .on_click(command(st, "dock.group_popover", json!({ "icon": icon })));
        if on {
            b = b.border_1().border_color(c(t.ui.accent));
        }
        grid = grid.child(b.named(|| format!("group/icon/{icon}")));
    }
    let button = |id: &'static str, primary: bool, args: Value| {
        let b = div()
            .id(id)
            .flex_none()
            .h(crate::kit::dense(28.))
            .px(crate::kit::dense(12.))
            .flex()
            .items_center()
            .rounded(crate::kit::radius(7.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .on_click(command(st, "dock.group_popover", args));
        if primary {
            b.bg(c(t.ui.accent)).text_color(c(t.ui.accent_fg))
        } else {
            b.bg(c(t.ui.bg_base)).hover(|h| h.bg(c(t.ui.bg_hover)))
        }
    };
    let mut buttons = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .mt(crate::kit::dense(2.));
    if let Some(id) = pop.editing {
        buttons = buttons.child(
            div()
                .id("group-delete")
                .flex_none()
                .h(crate::kit::dense(28.))
                .px(crate::kit::dense(4.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(7.))
                .hover(|h| h.bg(c(t.ui.bg_hover)))
                .text_color(c(t.ui.error))
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(words::DELETE_GROUP.text())
                .on_click(command(st, "dock.delete_group", json!({ "id": id })))
                .named(|| "group/delete".into()),
        );
    }
    buttons = buttons
        .child(div().flex_1())
        .child(
            button("group-cancel", false, json!({ "close": true }))
                .child(cad_words::app::CANCEL.text())
                .named(|| "group/cancel".into()),
        )
        .child(
            button("group-ok", true, json!({ "ok": true }))
                .child(if editing {
                    cad_words::app::OK.text()
                } else {
                    words::CREATE.text()
                })
                .named(|| "group/ok".into()),
        );
    let label = |text: &'static str| {
        div()
            .text_size(px(12.))
            .text_color(c(t.ui.text_muted))
            .child(text)
    };
    let body = card(t, 288.)
        .p(crate::kit::dense(12.))
        .gap(crate::kit::dense(8.))
        .child(
            div()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(if editing {
                    words::EDIT_GROUP_2.text()
                } else {
                    words::NEW_GROUP_2.text()
                }),
        )
        .child(label(words::NAME.text()))
        .child(name_field(st, s, t))
        .child(label(words::ICON.text()))
        .child(grid)
        .child(
            div()
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(c(t.ui.text_muted))
                .child(div().min_w_0().child(if editing {
                    words::DELETE_GROUP_PUTS_ITS_PANELS_BACK.text().to_owned()
                } else {
                    words::it_goes_at_the_foot_of(&pop.side.id()).to_string()
                })),
        )
        .child(buttons);
    let anchors = s.docks.anchors.borrow();
    let pop_w = crate::kit::dense_f(288.);
    let at = match (pop.editing, pop.side) {
        (None, Side::Right) => anchors
            .get("plus-right")
            .map(|(x, y, _, h)| point(px(x - pop_w - 6.), px(y + h - 320.))),
        (None, _) => anchors
            .get("plus-left")
            .map(|(x, y, w, h)| point(px(x + w + 6.), px(y + h - 320.))),
        // under the pencil, or over it at the bottom
        (Some(_), Side::Bottom) => anchors
            .get("edit-bottom")
            .map(|(x, y, w, _)| point(px(x + w - pop_w), px(y - 330.))),
        (Some(_), Side::Left) => anchors
            .get("edit-left")
            .map(|(x, y, w, h)| point(px(x + w - pop_w), px(y + h + 4.))),
        (Some(_), Side::Right) => anchors
            .get("edit-right")
            .map(|(x, y, _, h)| point(px(*x), px(y + h + 4.))),
    }
    .unwrap_or_else(|| point(px(120.), px(90.)));
    drop(anchors);
    let layer = layer(
        st,
        "group-popover-layer",
        ("dock.group_popover", json!({ "close": true })),
    )
    .child(
        anchored()
            .position(at)
            .snap_to_window_with_margin(px(8.))
            .child(body),
    )
    .region(|| "group/away".into());
    Some(deferred(layer).priority(10).into_any_element())
}

/// A side's dock as its own view, so a part's panels build again only
/// when what they show changed (as the part's left pane did), not on every notify of the state.
pub struct DockPane {
    state: Entity<AppState>,
    side: Side,
    key: std::cell::Cell<u64>,
}

impl DockPane {
    pub fn new(state: Entity<AppState>, side: Side, cx: &mut gpui::Context<Self>) -> Self {
        cx.observe(&state, move |this: &mut Self, state, cx| {
            let s = state.read(cx);
            let key = Self::key_of(s, this.side);
            // a part's tabs by their key; every other panel whenever
            // anything but the view changed
            let keyed = s
                .dock_kind()
                .is_some_and(|kind| cacheable(s, kind, this.side));
            if this.key.replace(key) != key || !(keyed || s.only_view) {
                cx.notify();
            }
        })
        .detach();
        Self {
            state,
            side,
            key: std::cell::Cell::new(0),
        }
    }

    fn key_of(s: &AppState, side: Side) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        s.part_pane_key().hash(&mut h);
        side.hash(&mut h);
        s.settings.right_pane.to_bits().hash(&mut h);
        s.layout().sizes.bottom.to_bits().hash(&mut h);
        s.settings.one_island.hash(&mut h);
        h.finish()
    }

    /// The dock as the window shows it, `w` by `h` (`h` at the bottom
    /// only): its last build while nothing it shows changed (`new`'s
    /// observer), built now where it changed with no word of it.
    pub fn element(
        this: &Entity<Self>,
        s: &AppState,
        kind: Kind,
        w: f32,
        h: f32,
        cx: &App,
    ) -> AnyElement {
        let side = this.read(cx).side;
        let key = Self::key_of(s, side);
        if s.docks.drag.is_some() || this.read(cx).key.replace(key) != key {
            return dock(&this.read(cx).state, s, kind, side, w, h);
        }
        let mut style = gpui::StyleRefinement::default().w(px(w)).flex_none();
        style = if side == Side::Bottom {
            style.h(px(h))
        } else {
            style.h_full()
        };
        // what it names is kept while it is reused (`targets`)
        crate::targets::scope(this.entity_id().as_u64(), this.clone().cached(style))
    }
}

impl gpui::Render for DockPane {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let _ = window;
        let state = self.state.read(cx);
        let Some(kind) = state.dock_kind() else {
            return div().into_any_element();
        };
        let (w, h) = dock_size(state, self.side);
        div()
            .size_full()
            .flex()
            .child(dock(&self.state, state, kind, self.side, w, h))
            .capture_any_mouse_down(cx.listener(|_, _, _, cx| cx.notify()))
            .capture_any_mouse_up(cx.listener(|_, _, _, cx| cx.notify()))
            .into_any_element()
    }
}

/// A side dock's width and the bottom's height, as the layout says.
pub fn dock_size(s: &AppState, side: Side) -> (f32, f32) {
    match side {
        Side::Left => (s.left_width(), 0.),
        Side::Right => (crate::kit::dense_f(s.settings.right_pane), 0.),
        Side::Bottom => (s.docks.bottom_w.get(), s.layout().sizes.bottom),
    }
}
