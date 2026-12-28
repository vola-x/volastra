//! Reordering an Outliner by dragging a row (the Outliner works the same
//! everywhere): one way for every tree whose order the user sets, a
//! drawing's sheets, views and annotations, an assembly's components and a
//! part's bodies. A row picked up follows the pointer as its name
//! (`StyleDragGhost`) and fades where it was; carried over another row of
//! its tree, the place it would land shows as a line above or below that
//! row, or a ring round a row that takes it in (`TreeRow::drop`; the top
//! and bottom 28% before and after, `drop_zone`); let go there, the tree's
//! own command moves it, one undo step; let go anywhere else, nothing
//! moves.
//!
//! Each tree says what its rows carry and which of its commands hear where
//! a row would land and where it was let go ([`Tree`]): the drag's state is
//! the tree's own (a drawing keeps it in its editor), so every step of it
//! is a command, as the keys and menus are.

use crate::app_state::AppState;
use crate::drawing_panels::{StyleDragGhost, drop_zone};
pub use cad_drawing::outline::DropAt;
use cad_theme::Theme;
use gpui::{Entity, InteractiveElement, MouseButton, StatefulInteractiveElement};
use serde_json::{Value, json};

/// A tree whose rows drag, and the commands that hear them.
#[derive(Clone, Copy)]
pub struct Tree {
    pub name: &'static str,
    /// `{"drag", "target", "at"}` (each row's key, `at` before, into or
    /// after) while a row is carried over another; null once a drag ends
    /// off every row.
    pub over: &'static str,
    /// The carried row's key: it was let go where `over` last said.
    pub drop: &'static str,
    /// Where `over` last said a row would land: the row's key and where.
    pub now: fn(&AppState) -> Option<(Value, DropAt)>,
    /// Whether a row of it is being carried.
    pub carrying: fn(&AppState) -> bool,
    /// A row of it picked up (its key): it fades while carried.
    pub picked_up: fn(&mut AppState, &Value),
}

/// What a row picked up carries.
#[derive(Clone, Debug)]
pub struct Carried {
    pub tree: &'static str,
    pub key: Value,
    pub label: String,
}

/// `at` as the commands write it.
pub fn at_arg(at: DropAt) -> &'static str {
    match at {
        DropAt::Before => "before",
        DropAt::Into => "into",
        DropAt::After => "after",
    }
}

/// `at` as the commands read it (before where it says nothing else).
pub fn at_of(args: &Value) -> DropAt {
    match args.get("at").and_then(Value::as_str) {
        Some("into") => DropAt::Into,
        Some("after") => DropAt::After,
        _ => DropAt::Before,
    }
}

/// `el`, a row of `tree` keyed `key`, made to take that tree's rows dropped
/// on it (`takes_into`: into it, as a sheet takes a view) and, given its
/// name (`label`), to be picked up itself.
pub fn row(
    el: gpui::Stateful<gpui::Div>,
    state: &Entity<AppState>,
    t: &Theme,
    tree: Tree,
    key: Value,
    label: Option<String>,
    takes_into: bool,
) -> gpui::Stateful<gpui::Div> {
    let st = state.clone();
    let target = key.clone();
    let mut el = el.on_drag_move::<Carried>(move |ev, _, cx| {
        if !ev.bounds.contains(&ev.event.position) {
            return;
        }
        let drag = ev.drag(cx);
        if drag.tree != tree.name {
            return;
        }
        let drag = drag.key.clone();
        let y = f32::from(ev.event.position.y - ev.bounds.origin.y);
        let h = f32::from(ev.bounds.size.height).max(1.0);
        let at = drop_zone(y, h, takes_into);
        st.update(cx, |s, cx| {
            if (tree.now)(s) != Some((target.clone(), at)) {
                s.run(
                    tree.over,
                    json!({ "drag": drag, "target": target, "at": at_arg(at) }),
                );
                cx.notify();
            }
        });
    });
    let st = state.clone();
    el = el.on_drop::<Carried>(move |drag, _, cx| {
        if drag.tree != tree.name {
            return;
        }
        let key = drag.key.clone();
        st.update(cx, |s, cx| {
            s.run(tree.drop, key);
            cx.notify();
        });
    });
    // a row that cannot be moved here is not picked up
    let label = label.filter(|_| crate::kit::refused(tree.drop).is_none());
    if let Some(label) = label {
        let theme = t.clone();
        let st = state.clone();
        el = el.on_drag(
            Carried {
                tree: tree.name,
                key,
                label,
            },
            move |d, _, _, cx| {
                // the row fades while it is carried
                let key = d.key.clone();
                st.update(cx, |s, _| (tree.picked_up)(s, &key));
                gpui::AppContext::new(cx, |_| StyleDragGhost::new(d.label.clone(), &theme))
            },
        );
    }
    el
}

/// Every tree whose rows drag.
fn trees() -> [Tree; 4] {
    [
        crate::drawing_panels::DRAWING_ROWS,
        crate::assembly_panels::COMPONENT_ROWS,
        crate::assembly_panels::MATE_ROWS,
        crate::part_panels::BODY_ROWS,
    ]
}

/// The left button let go anywhere in the window, after a row's own drop
/// heard it: a row still carried (let go over the view, a panel, another
/// pane) is put down where it was, nothing moved.
pub fn release(s: &mut AppState) -> bool {
    let mut any = false;
    for tree in trees() {
        if (tree.now)(s).is_some() || (tree.carrying)(s) {
            s.run(tree.over, Value::Null);
            any = true;
        }
    }
    any
}

/// `pane`, the list a tree's rows are in: a row let go over none of them
/// forgets where it would have landed.
pub fn forget_on_up<E: InteractiveElement>(pane: E, state: &Entity<AppState>, tree: Tree) -> E {
    let st = state.clone();
    pane.on_mouse_up(MouseButton::Left, move |_, _, cx| {
        st.update(cx, |s, cx| {
            if (tree.now)(s).is_some() || (tree.carrying)(s) {
                s.run(tree.over, Value::Null);
                cx.notify();
            }
        })
    })
}
