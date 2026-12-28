//! The docks over the view while a sketch is open: the drawing tools in a slim column at the left,
//! Automode Dimension and the relations in one at the right, both centred on the view's height, as
//! creation toolbar (each tool's name and key pop out on hover); snapping at the top centre and the
//! solver's verdict at the bottom centre. What they hold is built by `columns` and `snaps`
//! (tested); this module only draws it. Every button is a registry command.
//!
//! The drawing tools are in groups ([`GROUPS`]): one button per group,
//! showing the tool used last, a mark in its corner; held down or
//! right-clicked, the group's tools open in a column beside it. Opened by
//! holding, the tool the press is let go on starts; let go on nothing, the
//! column closes.

use crate::app_state::{AppState, SketchTool};
use crate::command_bar::{TOOLS, keys_of};
use crate::kit::{OverView as _, TextFit as _, Tooltip, c, command, ic};
use crate::sketch_edit::{EditMode, Editor, relation_command_icon};
use crate::targets::Named as _;
use cad_sketch::SolveStatus;
use cad_sketch::relations::Relation;
use cad_theme::{Rgba, Theme};
use cad_words::ui::sketch_docks as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// One button of a tool column.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub command: &'static str,
    pub icon: &'static str,
    pub title: &'static str,
    /// The key under the icon; none leaves the space blank.
    pub keys: Option<String>,
    pub active: bool,
    /// Why it does not fit what is selected: dimmed,
    /// this in its pop-out, a click refused saying so.
    pub why_not: Option<String>,
    /// The tools of the group this button stands for, in their order, this
    /// one among them; empty for a tool alone.
    pub group: Vec<Cell>,
    /// That group's name, as `sketch.tool_group` takes it.
    pub group_name: Option<&'static str>,
}

/// The drawing tools by family, a line between families (lines and
/// curves, closed shapes, round things, editing), and in each family by
/// group (every tool that makes a rectangle under the rectangle). A group
/// of several is one button showing the one used last
/// (`Settings::sketch_tools`), its first until one is; the rest open
/// beside it. Trim's modes are Trim's group, Power Trim first.
pub const GROUPS: &[&[(&str, &[SketchTool])]] = &[
    &[
        ("line", &[SketchTool::Line]),
        (
            "curve",
            &[SketchTool::Spline, SketchTool::Bezier, SketchTool::Bridge],
        ),
    ],
    &[
        (
            "rectangle",
            &[SketchTool::Rectangle, SketchTool::RectangleCenter],
        ),
        ("slot", &[SketchTool::Slot]),
        ("polygon", &[SketchTool::Polygon]),
        ("text", &[SketchTool::Text]),
    ],
    &[
        ("circle", &[SketchTool::Circle, SketchTool::Ellipse]),
        (
            "arc",
            &[
                SketchTool::ArcThreePoint,
                SketchTool::ArcCenter,
                SketchTool::PartialEllipse,
            ],
        ),
        ("point", &[SketchTool::Point]),
    ],
    // editing
    &[
        (
            "trim",
            &[
                SketchTool::Trim,
                SketchTool::TrimCorner,
                SketchTool::TrimInside,
                SketchTool::TrimOutside,
            ],
        ),
        ("extend", &[SketchTool::Extend]),
        ("split", &[SketchTool::Split]),
        ("offset", &[SketchTool::Offset]),
        ("mirror", &[SketchTool::Mirror]),
        ("fillet", &[SketchTool::Fillet, SketchTool::Chamfer]),
    ],
];

/// The group of several `tool` is in, by name.
pub fn group_of(tool: SketchTool) -> Option<&'static str> {
    GROUPS
        .iter()
        .flat_map(|family| family.iter())
        .find(|(_, tools)| tools.len() > 1 && tools.contains(&tool))
        .map(|(name, _)| *name)
}

/// The group of several named `name`.
pub fn group_named(name: &str) -> Option<&'static str> {
    GROUPS
        .iter()
        .flat_map(|family| family.iter())
        .find(|(n, tools)| tools.len() > 1 && *n == name)
        .map(|(n, _)| *n)
}

/// A group's button: its tool lit if one is, else the one used last, else
/// its first; holding the group's tools when it has several.
fn face_of(
    name: &'static str,
    members: Vec<Cell>,
    last: &BTreeMap<String, String>,
) -> Option<Cell> {
    let at = members
        .iter()
        .position(|c| c.active)
        .or_else(|| {
            last.get(name)
                .and_then(|used| members.iter().position(|c| c.command == used))
        })
        .unwrap_or(0);
    let mut face = members.get(at)?.clone();
    if members.len() > 1 {
        face.group = members;
        face.group_name = Some(name);
    }
    Some(face)
}

/// The drawing tools in groups (lines, closed shapes, round things), then
/// the dimension and every relation, Symmetric too: its
/// two points and the line between them pick as any relation's do, and
/// it dims with why where the selection does not fit it.
pub fn columns(state: &AppState, e: &Editor) -> (Vec<Vec<Cell>>, Vec<Vec<Cell>>) {
    let tool = state
        .active()
        .and_then(|d| d.sketch_at_work())
        .and_then(|s| s.tool);
    columns_for(state, Some(e), tool)
}

/// The columns with `tool` lit; with no editor (a drawing whose sketch is
/// not at work) nothing is picking.
pub fn columns_for(
    state: &AppState,
    e: Option<&Editor>,
    tool: Option<SketchTool>,
) -> (Vec<Vec<Cell>>, Vec<Vec<Cell>>) {
    let draw = |t: SketchTool| {
        let icon = TOOLS
            .iter()
            .find(|(k, _, _)| *k == t)
            .map_or("line", |(_, icon, _)| *icon);
        Cell {
            command: t.command(),
            icon,
            title: t.title(),
            keys: keys_of(state, t.command()),
            active: tool == Some(t),
            why_not: None,
            group: Vec::new(),
            group_name: None,
        }
    };
    // a 3D sketch: what keeps a shape of its own in space, for now; the
    // bridge on a plane too
    let space = e.is_some_and(|e| e.space.is_some());
    let shown = |t: SketchTool| match space {
        true => matches!(
            t,
            SketchTool::Line
                | SketchTool::Spline
                | SketchTool::Bezier
                | SketchTool::Bridge
                | SketchTool::ArcThreePoint
                | SketchTool::ArcCenter
                | SketchTool::Circle
                | SketchTool::Point
                // Power Trim alone, worked out as the view sees the curves
                | SketchTool::Trim
        ),
        false => true,
    };
    let last = &state.settings.sketch_tools;
    let mut left: Vec<Vec<Cell>> = GROUPS
        .iter()
        .map(|family| {
            family
                .iter()
                .filter_map(|(name, tools)| {
                    let members = tools.iter().copied().filter(|t| shown(*t)).map(draw);
                    face_of(name, members.collect(), last)
                })
                .collect()
        })
        .collect();
    left.retain(|family: &Vec<Cell>| !family.is_empty());
    let picking = match e.map(|e| &e.mode) {
        Some(EditMode::Relation { relation, .. }) => Some(*relation),
        _ => None,
    };
    let relations = Relation::ALL
        .into_iter()
        .map(|r| Cell {
            command: r.command(),
            icon: e.map_or_else(|| relation_command_icon(r), |e| e.relation_icon(r)),
            title: e.map_or_else(|| r.title(), |e| e.relation_title(r)),
            keys: keys_of(state, r.command()),
            active: picking == Some(r),
            why_not: e
                .and_then(|e| e.why_not(r))
                .map(|w| w.render().into_owned()),
            group: Vec::new(),
            group_name: None,
        })
        .collect::<Vec<_>>();
    // On Plane, in space alone: what is selected and the
    // plane or flat face selected with it
    let mut relations = relations;
    if space {
        relations.push(Cell {
            command: "constraint.on_plane",
            icon: "rel-on-plane",
            title: words::ON_PLANE.text(),
            keys: keys_of(state, "constraint.on_plane"),
            active: false,
            why_not: None,
            group: Vec::new(),
            group_name: None,
        });
    }
    let right = vec![
        vec![Cell {
            command: "constraint.dimension",
            icon: "dimension",
            title: words::AUTOMODE_DIMENSION.text(),
            keys: keys_of(state, "constraint.dimension"),
            active: e.is_some_and(|e| matches!(e.mode, EditMode::Dimension { .. })),
            why_not: None,
            group: Vec::new(),
            group_name: None,
        }],
        relations,
    ];
    let mut right = right;
    // a 3D sketch's relations; a flow on a plane too
    let out: &[&str] = match space {
        true => &[Relation::Pierce.command(), Relation::Concentric.command()],
        false => &[],
    };
    for group in &mut right {
        group.retain(|c| !out.contains(&c.command));
    }
    // a sketch only looked at: every tool dims, saying why, none opening its
    // group
    let ro = state.read_only();
    if ro.on() {
        for cell in left.iter_mut().chain(&mut right).flatten() {
            if let Some(why) = ro.refuses(cell.command) {
                cell.why_not = Some(why.to_string());
                cell.group.clear();
                cell.group_name = None;
            }
        }
    }
    // a drawing's own tool at work never dims the sketcher's: a click
    // keeps it, then starts (they waited)
    (left, right)
}

/// The snap switches, in the order the dock shows them.
pub fn snaps(e: &Editor) -> [(&'static str, &'static str, &'static str, bool); 3] {
    [
        (
            "sketch.snap_points",
            "snap-end",
            words::POINTS.text(),
            e.snaps.points,
        ),
        (
            "sketch.snap_curves",
            "snap-on",
            words::ON_CURVES.text(),
            e.snaps.curves,
        ),
        (
            "sketch.snap_inference",
            "snap-align",
            words::INFERENCE.text(),
            e.snaps.inference,
        ),
    ]
}

/// What the solver says about the sketch, and its colour.
pub fn verdict(e: &Editor, t: &Theme) -> (&'static str, Rgba) {
    let cad = &t.cad;
    let solve = &e.model.state.solve;
    match solve.status {
        // each its own words, as the panel's
        SolveStatus::Conflicting => (words::OVER_DEFINED.text(), cad.sketch_conflicting),
        SolveStatus::Failed => (words::NO_SOLUTION_FOUND.text(), cad.sketch_conflicting),
        SolveStatus::Malformed => (words::INVALID_RELATIONS.text(), cad.sketch_conflicting),
        // a relation the others already hold is no fault: the sketch is
        // as defined as its freedom says
        _ if e.model.state.geometry.is_empty() => (words::EMPTY.text(), t.ui.text_faint),
        _ if solve.dof == 0 => (words::FULLY_DEFINED.text(), cad.sketch_fully_constrained),
        _ => (words::UNDER_DEFINED.text(), cad.sketch_under_constrained),
    }
}

pub(crate) fn pane(t: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .bg(c(t.ui.bg_surface))
        .border_1()
        .border_color(c(t.ui.border))
        .rounded(crate::kit::radius(10.))
        // flat, as the drawing's docks Clicks on a dock are not clicks in
        // the view, nor is the pointer on it on what is behind.
        .on_mouse_down(MouseButton::Left, |_, _: &mut Window, cx: &mut App| {
            cx.stop_propagation()
        })
        .over_view()
}

/// A dock button's side: toolbar's 28 px.
const BUTTON: f32 = 28.;

/// How far the side column of the docks reaches in from the view's edge:
/// what a card at the view's right keeps clear of (Show Me How's).
pub fn side_reach() -> f32 {
    12. + crate::kit::dense_f(BUTTON + 8.) + 2.
}

/// The pop-out beside a button with the tool's name, why it waits and its
/// key, centred on the button: to its right, or to its left (`right`
/// false), `gap` from it; drawn over what is beside the dock.
fn pop_out(t: &Theme, cell: &Cell, right: bool, gap: f32, priority: usize) -> AnyElement {
    let tip = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(4.))
        .px(crate::kit::dense(10.))
        .py(crate::kit::dense(7.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_surface))
        .border_1()
        .border_color(c(t.ui.border))
        .grows_to_text()
        .text_size(px(12.))
        .line_height(gpui::relative(1.3))
        .text_color(c(t.ui.text))
        .child(cell.title)
        .children(cell.why_not.clone().map(|why| {
            div()
                .ml(crate::kit::dense(6.))
                .text_color(c(t.ui.text_muted))
                .child(why)
        }))
        .children(cell.keys.clone().map(|k| {
            div()
                .ml(crate::kit::dense(4.))
                .px(crate::kit::dense(6.))
                .py(crate::kit::dense(2.))
                .rounded(crate::kit::radius(3.))
                .bg(c(t.ui.bg_hover))
                .font_family(crate::assets::MONO)
                .text_size(px(12.))
                .child(k)
        }));
    // the button's height, so the pop-out centres on it
    let pop = div()
        .absolute()
        .top_0()
        .h(px(crate::kit::dense_f(BUTTON)))
        .flex()
        .items_center()
        .child(tip);
    let pop = match right {
        true => pop.left(px(crate::kit::dense_f(BUTTON) + gap)),
        false => pop.right(px(crate::kit::dense_f(BUTTON) + gap)),
    };
    gpui::deferred(pop).priority(priority).into_any_element()
}

/// One tool's button: lit while its tool runs, lighter under the pointer,
/// its pop-out (`pop`: to the right, how far, over what; none, none) while
/// hovered, faint where it does not fit. Its click is the caller's.
fn button(
    state: &Entity<AppState>,
    hovered: Option<&gpui::SharedString>,
    t: &Theme,
    cell: &Cell,
    id: gpui::ElementId,
    name: gpui::SharedString,
    pop: Option<(bool, f32, usize)>,
) -> gpui::Stateful<gpui::Div> {
    let on = hovered == Some(&name);
    let lit = on && !cell.active;
    let color = match (cell.active, lit) {
        (true, _) => t.ui.accent_fg,
        (false, true) => t.ui.text,
        (false, false) => t.ui.text_muted,
    };
    let hover_state = state.clone();
    let mut el = div()
        .id(id)
        .relative()
        .size(px(crate::kit::dense_f(BUTTON)))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(5.))
        .child(ic(cell.icon, 15., color))
        .children(
            pop.filter(|_| on)
                .map(|(right, gap, over)| pop_out(t, cell, right, gap, over)),
        )
        .on_hover(move |on: &bool, _: &mut Window, cx: &mut App| {
            let on = *on;
            let name = name.clone();
            hover_state.update(cx, |s, cx| {
                if on {
                    s.dock_hover = Some(name);
                } else if s.dock_hover.as_ref() == Some(&name) {
                    s.dock_hover = None;
                }
                cx.notify();
            });
        });
    if cell.active {
        el = el.bg(c(t.ui.accent));
    }
    if !cell.active && cell.why_not.is_none() {
        el = el.hover(|s| s.bg(c(t.ui.bg_hover)));
    }
    if cell.why_not.is_some() {
        el = el.opacity(0.32);
    }
    el
}

/// A group's tools in a column beside its button, the
/// first level with the button: each a click
/// starting it, which closes the column, as Esc and a press outside it do.
/// Opened by a press held on the button, letting go on a tool starts it
/// too (`AppState::release_tool_hold`).
fn flyout(
    state: &Entity<AppState>,
    hovered: Option<&gpui::SharedString>,
    t: &Theme,
    at: &str,
    members: &[Cell],
) -> AnyElement {
    let d = crate::kit::dense_f;
    let close = state.clone();
    let mut col = pane(t)
        .rounded(crate::kit::radius(8.))
        .p(crate::kit::dense(4.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .shadow(crate::kit::float_shadow(t, 4., 12.))
        // a right-click on it is no orbit of the view
        .on_mouse_down(MouseButton::Right, |_, _: &mut Window, cx: &mut App| {
            cx.stop_propagation()
        })
        .on_mouse_down_out(move |_, _: &mut Window, cx: &mut App| {
            close.update(cx, |s, cx| {
                if s.close_tool_group() {
                    cx.notify();
                }
            });
        });
    for (j, cell) in members.iter().enumerate() {
        let name = gpui::SharedString::from(format!("{at}-{j}"));
        let id = gpui::ElementId::Name(format!("{at}-tool-{j}").into());
        let run = command(state, cell.command, Value::Null);
        let cmd = cell.command;
        let pick = state.clone();
        let el = button(state, hovered, t, cell, id, name, Some((true, 8., 4)))
            .on_click(
                move |ev: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    if ev.standard_click() {
                        run(ev, window, cx);
                    }
                },
            )
            // the press that held the group open, let go here: no click
            // (it went down on the group's button), this tool all the same
            .on_mouse_up(MouseButton::Left, move |_, _: &mut Window, cx: &mut App| {
                pick.update(cx, |s, cx| {
                    if s.release_tool_hold(Some(cmd)) {
                        cx.notify();
                    }
                })
            });
        col = col.child(el.named(|| format!("sketch-flyout/{cmd}")));
    }
    // beside the dock, the first tool level with the button
    let fly = div()
        .absolute()
        .top(px(-d(4.) - 1.))
        .left(px(d(BUTTON) + d(4.) + 1. + 6.))
        .child(col);
    gpui::deferred(fly).priority(3).into_any_element()
}

/// A group's button: the mark in its corner; held down
/// ([`crate::app_state::TOOL_HOLD`], `AppState::tick`) or right-clicked,
/// its tools open; a click is the tool it shows (`command`), unless the
/// press held opened them. That press let go on one of the tools starts
/// it, on anything else but this button closes them.
fn group_button(
    state: &Entity<AppState>,
    t: &Theme,
    el: gpui::Stateful<gpui::Div>,
    group: &'static str,
    command: &'static str,
    active: bool,
) -> gpui::Stateful<gpui::Div> {
    // in the button's colour when lit, faint otherwise
    let mark = match active {
        true => t.ui.accent_fg,
        false => t.ui.text_faint,
    };
    let (press, release, away, right, click) = (
        state.clone(),
        state.clone(),
        state.clone(),
        state.clone(),
        state.clone(),
    );
    let corner = div().absolute().right(px(2.)).bottom(px(2.));
    el.child(corner.child(ic("group-mark", 5., mark)))
        .on_mouse_down(MouseButton::Left, move |_, _: &mut Window, cx: &mut App| {
            press.update(cx, |s, _| {
                s.tool_held = false;
                s.tool_press = Some((group, crate::clock::now()));
            })
        })
        .on_mouse_up(MouseButton::Left, move |_, _: &mut Window, cx: &mut App| {
            release.update(cx, |s, _| s.tool_press = None)
        })
        .on_mouse_up_out(
            MouseButton::Left,
            move |_, window: &mut Window, cx: &mut App| {
                let held = away.update(cx, |s, _| {
                    if s.tool_press.is_some_and(|(g, _)| g == group) {
                        s.tool_press = None;
                    }
                    s.tool_held
                });
                // The press that held a group open, let go off this button:
                // this listener is the capture phase's, so it runs before
                // the mouse-up of the tool let go on (the bubble phase's)
                // and the click of the held group's own button. Once the
                // release has been through, if neither took it, it was let
                // go on nothing and the group closes. Every group's button
                // asks; the hold is taken once. It does not ask whether a
                // group is still open: a key may have started a tool
                // meanwhile, closing it, and the hold must not outlive the
                // press.
                if held {
                    let away = away.clone();
                    window.defer(cx, move |_, cx| {
                        away.update(cx, |s, cx| {
                            if s.release_tool_hold(None) {
                                cx.notify();
                            }
                        })
                    });
                }
            },
        )
        // no orbit of the view under it, no menu
        .on_mouse_down(
            MouseButton::Right,
            move |_, _: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                right.update(cx, |s, cx| {
                    s.run("sketch.tool_group", json!({ "group": group }));
                    cx.notify();
                })
            },
        )
        // a right-click opened the group, and is no click
        .on_click(move |ev: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            if !ev.standard_click() {
                return;
            }
            click.update(cx, |s, cx| {
                if !std::mem::take(&mut s.tool_held) {
                    s.run(command, Value::Null);
                }
                cx.notify();
            })
        })
}

/// A tool column: 28 px buttons, 15 px icons, and on hover, at once, a
/// pop-out beside the button and centred on it with the tool's name and its
/// key. A button standing for a group has a mark in its corner; held down
/// or right-clicked, its tools open beside it (`open`: the group open).
fn column(
    state: &Entity<AppState>,
    app: &AppState,
    hovered: Option<&gpui::SharedString>,
    open: Option<&str>,
    t: &Theme,
    side: &'static str,
    groups: Vec<Vec<Cell>>,
) -> impl IntoElement {
    // the right-hand column's pop-outs open to its left
    let left_side = side == "dock-draw";
    // panel is borderless on a lighter canvas; here the surface is the view's
    // own colour, so the docks' border stays
    let mut col = pane(t)
        .rounded(crate::kit::radius(8.))
        .p(crate::kit::dense(4.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.));
    let count = groups.len();
    for (g, group) in groups.into_iter().enumerate() {
        for (i, cell) in group.into_iter().enumerate() {
            let name = gpui::SharedString::from(format!("{side}-{g}-{i}"));
            let id = gpui::ElementId::from((side, g * 100 + i));
            // a group open: its tools beside it say their names, not it
            let opened = cell.group_name.is_some() && cell.group_name == open;
            let pop = (!opened).then_some((left_side, 8., 2));
            // the drawing tool Show Me How's outline is drawn with: its button, or its group's
            let ring = std::iter::once(cell.command)
                .chain(cell.group.iter().map(|c| c.command))
                .find_map(|cmd| app.guide_ringed(&crate::show_me::Target::Command(cmd)));
            let mut el = button(state, hovered, t, &cell, id, name.clone(), pop);
            el = match cell.group_name {
                None => el.on_click(command(state, cell.command, Value::Null)),
                Some(group) => {
                    let el = group_button(state, t, el, group, cell.command, cell.active);
                    el.children(opened.then(|| flyout(state, hovered, t, &name, &cell.group)))
                }
            };
            let cmd = cell.command;
            let el = el.named(|| format!("sketch-dock/{cmd}"));
            col = match ring {
                Some(ring) => col.child(crate::show_me_view::ringed(
                    el,
                    app,
                    &ring,
                    7.,
                    &format!("ring-dock-{cmd}"),
                )),
                None => col.child(el),
            };
        }
        if g + 1 < count {
            col = col.child(
                div()
                    .h(crate::kit::dense(1.))
                    .mx(crate::kit::dense(4.))
                    .my(crate::kit::dense(2.))
                    .bg(c(t.ui.bg_hover)),
            );
        }
    }
    col
}

/// How far a dock at the side of the view reaches in from that edge: its
/// 12 px margin, its column (a button and its padding) and its border. What
/// floats beside it (a tool's card, its keys) starts past this.
pub fn side_dock_room() -> f32 {
    12. + crate::kit::dense_f(BUTTON) + 2. * crate::kit::dense_f(4.) + 2.
}

/// One of the view's banners (`view_banners`), in the tab a part's own template
/// is edited in: what OK changes.
pub fn template_pill(
    state: &AppState,
    d: &crate::app_state::OpenDocument,
    t: &Theme,
) -> Option<AnyElement> {
    let of = d.template_of.as_ref()?;
    let part = state.doc(of.doc)?;
    let n = part.part_template(&of.uid).map_or(0, |t| t.uses);
    let text = crate::app_part_templates::changes(n, &d.state.label, &part.state.label);
    Some(
        pane(t)
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .px(crate::kit::dense(14.))
            .h(crate::kit::dense(36.))
            .text_size(px(12.5))
            .text_color(c(t.ui.text))
            .child(crate::kit::ic("sketch-entity", 14., t.ui.accent))
            .child(text)
            .into_any_element(),
    )
}

pub fn docks(state: &Entity<AppState>, app: &AppState, e: &Editor, t: &Theme) -> Vec<AnyElement> {
    let tool = app
        .active()
        .and_then(|d| d.sketch_at_work())
        .and_then(|s| s.tool);
    docks_for(state, app, Some(e), tool, t)
}

/// A sketch's Snap bar, one of the view's banners (`view_banners`). None where
/// it is only looked at: nothing is drawn to snap.
pub fn snap_bar(
    state: &Entity<AppState>,
    app: &AppState,
    e: &Editor,
    t: &Theme,
) -> Option<AnyElement> {
    if e.read_only {
        return None;
    }
    let mut snap = pane(t)
        .h(crate::kit::dense(40.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(2.))
        .px(crate::kit::dense(6.))
        .child(
            crate::kit::heading(t, words::SNAP.text())
                .pl(crate::kit::dense(6.))
                .pr(crate::kit::dense(8.)),
        );
    for (id, icon, label, on) in snaps(e) {
        let color = if on { t.ui.accent } else { t.ui.text_muted };
        let title = app.commands.get(id).map(|s| s.title()).unwrap_or(label);
        let theme = t.clone();
        let mut el = div()
            .id(id)
            .h(crate::kit::dense(28.))
            .px(crate::kit::dense(10.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(6.))
            .rounded(crate::kit::radius(6.))
            .text_size(px(12.))
            .text_color(c(color))
            .child(ic(icon, 14., color))
            .child(label)
            .tooltip(move |_, cx| Tooltip::view(title, None, &theme, cx))
            .on_click(command(state, id, Value::Null));
        el = if on {
            el.bg(c(t.ui.accent_bg))
        } else {
            el.hover(|s| s.bg(c(t.ui.bg_hover)))
        };
        snap = snap.child(el);
    }
    Some(snap.into_any_element())
}

/// The docks for a sketch: the drawing tools always; with its editor at
/// work, the dimension and relations, the snaps and the solver's verdict
/// too. A drawing shows these with `tool` its sketch tool.
/// The Snap bar is apart ([`snap_bar`]). Freeform's side docks step
/// aside while a tool's card is up (`OpenDocument::curves_side_docks`).
pub fn docks_for(
    state: &Entity<AppState>,
    app: &AppState,
    e: Option<&Editor>,
    tool: Option<SketchTool>,
    t: &Theme,
) -> Vec<AnyElement> {
    let (left, right) = columns_for(app, e, tool);
    let sides = !app
        .active()
        .is_some_and(|d| d.curves_docked() && !d.curves_side_docks());
    let mut out = Vec::new();
    if sides {
        out.push(
            div()
                .absolute()
                .left(px(12.))
                .top_0()
                .bottom_0()
                .flex()
                .flex_col()
                .justify_center()
                .child(column(
                    state,
                    app,
                    app.dock_hover.as_ref(),
                    app.tool_group,
                    t,
                    "dock-draw",
                    left,
                ))
                .into_any_element(),
        );
    }
    let Some(e) = e else {
        // a drawing with no sketch at work: its relations, to choose one
        // and then pick in the sketch under the pointer;
        // Automode Dimension is the drawing's own there
        let relations: Vec<Vec<Cell>> = right.into_iter().skip(1).collect();
        out.push(
            div()
                .absolute()
                .right(px(12.))
                .top_0()
                .bottom_0()
                .flex()
                .flex_col()
                .justify_center()
                .child(column(
                    state,
                    app,
                    app.dock_hover.as_ref(),
                    None,
                    t,
                    "dock-constrain",
                    relations,
                ))
                .into_any_element(),
        );
        return out;
    };
    if sides {
        out.push(
            div()
                .absolute()
                .right(px(12.))
                .top_0()
                .bottom_0()
                .flex()
                .flex_col()
                .justify_center()
                .child(column(
                    state,
                    app,
                    app.dock_hover.as_ref(),
                    None,
                    t,
                    "dock-constrain",
                    right,
                ))
                .into_any_element(),
        );
    }

    let (label, color) = verdict(e, t);
    let solve = &e.model.state.solve;
    // a solve that runs long says so in place of the verdict: nothing
    // holds the app for it
    let solving = app.sketch_solving(crate::clock::now());
    // a 3D sketch: the plane what is drawn lands on and dimensions are read on
    let normal_to = e
        .space
        .as_ref()
        .and_then(|sp| sp.lens.plane.as_ref())
        .map(crate::sketch_space::plane_shown);
    let status = pane(t)
        .h(crate::kit::dense(34.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(10.))
        .px(crate::kit::dense(14.))
        .text_size(px(12.))
        .children(normal_to.map(|label| {
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(t.ui.accent))
                .child(label)
        }))
        .child(match solving {
            true => crate::kit::spinner_or_still(
                "sketch-solving",
                12.,
                t.ui.text_muted,
                app.hold_still(),
            ),
            false => div()
                .size(crate::kit::dense(8.))
                .rounded_full()
                .bg(c(color))
                .into_any_element(),
        })
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(t.ui.text_strong))
                .child(if solving {
                    words::SOLVING.text()
                } else {
                    label
                }),
        )
        .child(
            div()
                .font_family(crate::assets::MONO)
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(
                    words::dof_max_relation_count_rel_dimension(
                        &e.dimension_count(),
                        &solve.dof.max(0),
                        &e.relation_count(),
                    )
                    .to_string(),
                ),
        );
    // What cannot hold, loud (a sketch that would not solve said so in
    // a word and a dot): the pill in the conflict's colour, how many,
    // and Delete taking the step out of it (`sketch.delete_failing`:
    // what the solver cannot read, else the newest that conflicts)
    let failing = matches!(
        solve.status,
        SolveStatus::Conflicting | SolveStatus::Malformed | SolveStatus::Failed
    ) && !solving;
    let count = solve.malformed.len().max(solve.conflicting.len());
    let bad = t.cad.sketch_conflicting;
    let status = status.when(failing, |s| {
        let theme = t.clone();
        let what = if solve.malformed.is_empty() {
            words::DELETE_THE_NEWEST_OF_WHAT_CONFLICTS.text()
        } else {
            words::DELETE_THE_RELATIONS_THAT_CANNOT_APPLY.text()
        };
        s.bg(c(bad.with_alpha(0.16)))
            .border_color(c(bad))
            .when(count > 0, |s| {
                s.child(
                    div()
                        .px(crate::kit::dense(6.))
                        .rounded(crate::kit::radius(8.))
                        .bg(c(bad))
                        .text_color(c(t.ui.bg_base))
                        .font_family(crate::assets::MONO)
                        .text_size(px(11.))
                        .child(count.to_string()),
                )
            })
            .children((!e.read_only).then(|| {
                crate::controls::small_button(
                    "sketch-delete-failing",
                    t,
                    words::DELETE.text(),
                    true,
                )
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .tooltip(move |_, cx| Tooltip::view(what, None, &theme, cx))
                .on_click({
                    // its own click, not the verdict's under it
                    let run = command(state, "sketch.delete_failing", Value::Null);
                    move |ev, w, cx| {
                        cx.stop_propagation();
                        run(ev, w, cx);
                    }
                })
            }))
    });
    // What the sketch holds to that the model no longer has, in the colour it is drawn in: the tree's "missing
    // geometry", said where the sketch is worked on.
    let missing = e.model.missing_externals().len();
    let status = status.when(missing > 0, |s| {
        s.child(div().w(px(1.)).h(px(14.)).bg(c(t.ui.border)))
            .child(ic("alert", 13., t.cad.sketch_missing))
            .child(
                div()
                    .grows_to_text()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(t.cad.sketch_missing))
                    .child(words::missing_missing_references(&missing).to_string()),
            )
    });
    // The verdict opens its details: the sketch panel in the right pane, hidden by default,
    // lists what conflicts with a one-click fix, and
    // what the model lost. Under the PDM it is the
    // pane's Sketch tab. A drawing's sketch panel floats beside its sheet
    // already.
    let status = if app.drawing().is_none() {
        let shown = app.sketch_details_shown();
        let theme = t.clone();
        let tip = match (shown, missing > 0) {
            (true, _) => words::HIDE_THE_SOLVERS_DETAILS.text(),
            (false, true) => words::SHOW_THE_SOLVERS_DETAILS_WHAT_THE.text(),
            (false, false) => words::SHOW_THE_SOLVERS_DETAILS_WHAT_CONFLICTS.text(),
        };
        // ⌘] in a sketch does what the click does
        let keys = keys_of(app, "window.toggle_properties");
        status
            .id("sketch-verdict")
            .children(crate::targets::mark(|| "sketch-verdict".into()))
            .child(ic(
                "panel-right",
                13.,
                if shown { t.ui.accent } else { t.ui.text_muted },
            ))
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .tooltip(move |_, cx| Tooltip::view(tip, keys.clone(), &theme, cx))
            .on_click(command(state, "sketch.details", Value::Null))
            .into_any_element()
    } else {
        status.into_any_element()
    };
    // Freeform's Curves hidden by the Sketches switch: nothing of theirs
    // shows, their verdict neither; nor while they hold nothing, an
    // "Empty" naming the plane the view faces
    let curves_hidden = app
        .active()
        .is_some_and(|d| d.is_free() && (!d.sketch_switch || e.model.state.geometry.is_empty()));
    if curves_hidden {
        return out;
    }
    out.push(
        div()
            .absolute()
            .bottom(px(14.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(status)
            .into_any_element(),
    );
    out
}
