//! The command bar over the viewport column: a row of underlined tabs, and
//! under it the active actions in a tray at the left (what finishes or
//! leaves what is going on, or starts a sketch), then the tab's tools in
//! groups split by dividers. Tabs are groups, not modes: entering a sketch
//! switches to the Sketch tab and nothing else moves. In a sketch the
//! drawing tools and relations float in the view instead (`sketch_docks`).
//! Every button is a registry command.
//!
//! The tools sit on a grid two cells high, large buttons (icon over label)
//! and small ones (icon only) as each tab's layout has them:
//! the layout, the grid and what fits are `bar_layout`'s; this module says
//! what each tab offers now ([`items`]) and draws it ([`tool_grid`], which
//! the drawing's bar shares). A right-click on a button opens its menu:
//! Large Button, Small Button, Reset Tab Layout.

use crate::app_state::{AppState, CommandTab, Mode, SketchTool, starts_something};
use crate::bar_layout::{self, BarTab, Column, Metrics, Size};
use crate::feature_edit::ToolKind;
use crate::feature_ops::OpKind;
use crate::kit::{TextFit as _, Tooltip, c, command, ic, key_hint};
use crate::targets::Named as _;
use cad_words::ui::command_bar as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::Value;

pub use crate::bar_layout::Item;

/// One of the active actions in the tray left of the tools: the same on
/// every tab, because it is about what is going on, not about the tab.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub command: &'static str,
    pub icon: &'static str,
    pub label: String,
    /// What triggers it besides a click, as the button shows it.
    pub keys: Option<String>,
    pub primary: bool,
    /// Why it does nothing now, said in its tooltip, the button faint (a
    /// tool's OK on a failed build).
    pub why: Option<String>,
}

fn button(command: &'static str, icon: &'static str, label: &'static str) -> Item {
    Item::Button {
        command,
        icon,
        label,
        active: false,
        primary: false,
        disabled: false,
        note: None,
        size: Size::Large,
    }
}

fn with(item: Item, f: impl FnOnce(&mut bool, &mut bool, &mut bool)) -> Item {
    let mut item = item;
    if let Item::Button {
        active,
        primary,
        disabled,
        ..
    } = &mut item
    {
        f(active, primary, disabled);
    }
    item
}

/// Why a greyed button cannot run, for its tooltip:
/// set on a disabled button that says nothing yet.
fn why(item: Item, reason: impl Into<String>) -> Item {
    let mut item = item;
    if let Item::Button {
        disabled: true,
        note,
        ..
    } = &mut item
        && note.is_none()
    {
        *note = Some(reason.into());
    }
    item
}

/// A tool shown before it works: greyed, and its tooltip says so in the
/// one wording stubs have (decision 3).
#[allow(dead_code)]
fn not_yet(item: Item) -> Item {
    why(with(item, |_, _, d| *d = true), NOT_BUILT.text())
}

/// What a greyed stub's tooltip says, everywhere (decision 3): a message,
/// its text asked for as it is drawn (`.text()`).
pub const NOT_BUILT: cad_words::Msg = cad_words::app::NOT_BUILT_YET;

/// A button whose command does not apply now greys out, saying why: one that needs a selection asks
/// for one. Before, they stayed live and a click said only that they were not available. What
/// starts something while a tool runs or a sketch is open stays live: a click keeps what is open,
/// as OK does, then starts (`AppState::start_waits`, `make_way_for`; it waited greyed). `ctx` is
/// `state.command_context()`, asked once for the bar, not once a button: it reads the selection
/// (`zoomable_selection`), every edge of a big part.
fn unavailable(
    state: &AppState,
    ctx: &cad_commands::CommandContext,
    ro: &crate::app_state::read_only::ReadOnly,
    item: Item,
) -> Item {
    use cad_commands::When;
    let Some(id) = item.command() else {
        return item;
    };
    // a version that cannot be changed here: before all else, as the
    // command is refused (`execute_inner`)
    if let Some(reason) = ro.refuses(id) {
        let reason = reason.to_string();
        let mut item = with(item, |active, primary, d| {
            (*active, *primary, *d) = (false, false, true);
        });
        if let Item::Button { note, .. } = &mut item {
            *note = Some(reason);
        }
        return item;
    }
    let mut item = item;
    if ro.on()
        && id == "sketch.edit"
        && let Item::Button { label, .. } = &mut item
    {
        *label = words::VIEW.text();
    }
    if state.start_waits(id) && state.start_would_run(id) {
        return item;
    }
    let Some(spec) = state.commands.get(id) else {
        return item;
    };
    if spec.when.holds(ctx) {
        return item;
    }
    let reason = match spec.when {
        // a sketch open: the one sentence
        _ if ctx.sketch_active => BUSY.text(),
        When::ModelSelection
        | When::AssemblySelection
        | When::AssemblySelectionOrVirtual
        | When::SketchSelection
            if ctx.selection_count == 0 =>
        {
            words::SELECT_SOMETHING_FIRST.text()
        }
        _ => words::NOT_AVAILABLE_HERE.text(),
    };
    why(with(item, |_, _, d| *d = true), reason)
}

/// The Sketch tab's less-used tools: Check Sketch and Find
/// Intersections.
fn sketch_extras() -> [Item; 2] {
    [
        button("sketch.check", "check-sketch", words::CHECK.text()),
        button(
            "sketch.find_intersections",
            "intersections",
            words::INTERSECT.text(),
        ),
    ]
}

/// A curve by its control points edited: Show Control
/// Points, Insert Control Point (lit while it runs), the degree a step up
/// or down, the curvature comb (lit while one shows).
fn curve_items(editor: Option<&crate::sketch_edit::Editor>) -> Vec<Item> {
    let inserting = editor.and_then(|e| e.tool_kind()) == Some(SketchTool::InsertControlPoint);
    let combed = editor.is_some_and(|e| !e.combs.is_empty());
    vec![
        button(
            "sketch.show_control_points",
            "control-points",
            words::CONTROL_POINTS.text(),
        ),
        with(
            button(
                "sketch.insert_control_point",
                "insert-point",
                words::INSERT_POINT.text(),
            ),
            |a, _, _| *a = inserting,
        ),
        button("sketch.raise_degree", "degree-up", words::DEGREE.text()),
        button("sketch.lower_degree", "degree-down", words::DEGREE_2.text()),
        with(
            button(
                "sketch.curvature_comb",
                "curvature-comb",
                words::COMB.text(),
            ),
            |a, _, _| *a = combed,
        ),
    ]
}

/// Move, Copy, Rotate and Scale Entities: less used,
/// so on the Sketch tab rather than in the docks; lit while one runs.
fn transforms(editor: Option<&crate::sketch_edit::Editor>) -> Vec<Item> {
    let running = editor.and_then(|e| e.tool_kind());
    [
        (
            SketchTool::Move,
            "sketch.move",
            "sketch-move",
            words::MOVE.text(),
        ),
        (
            SketchTool::Copy,
            "sketch.copy",
            "sketch-copy",
            words::COPY.text(),
        ),
        (
            SketchTool::Rotate,
            "sketch.rotate",
            "sketch-rotate",
            words::ROTATE.text(),
        ),
        (
            SketchTool::Scale,
            "sketch.scale",
            "sketch-scale",
            words::SCALE.text(),
        ),
        (
            SketchTool::LinearPattern,
            "sketch.linear_pattern",
            "sketch-linear-pattern",
            words::LINEAR_PATTERN.text(),
        ),
        (
            SketchTool::CircularPattern,
            "sketch.circular_pattern",
            "sketch-circular-pattern",
            words::CIRCULAR_PATTERN.text(),
        ),
    ]
    .into_iter()
    .map(|(tool, id, icon, label)| {
        with(button(id, icon, label), |a, _, _| {
            *a = running == Some(tool)
        })
    })
    .collect()
}

pub(crate) const TOOLS: [(SketchTool, &str, cad_words::Msg); 32] = [
    (SketchTool::Line, "line", words::LINE),
    (SketchTool::Rectangle, "rect", words::RECTANGLE),
    (SketchTool::RectangleCenter, "rect-center", words::CTR_RECT),
    (SketchTool::Circle, "circle", words::CIRCLE),
    (SketchTool::ArcThreePoint, "arc3", words::_3_PT_ARC),
    (SketchTool::ArcCenter, "arc-center", words::CTR_ARC),
    (SketchTool::Slot, "slot", words::SLOT),
    (SketchTool::Polygon, "polygon", words::POLYGON),
    (SketchTool::Text, "sketch-text", words::TEXT),
    (SketchTool::Spline, "spline", words::SPLINE),
    (SketchTool::Bezier, "bezier", words::CURVE_CONTROL_POINT),
    (SketchTool::Bridge, "sketch-bridge", words::BRIDGE),
    (SketchTool::Point, "sketch-point", words::POINT),
    (SketchTool::Trim, "trim", words::TRIM),
    (SketchTool::TrimCorner, "trim-corner", words::CORNER),
    (SketchTool::TrimInside, "trim-inside", words::TRIM_INSIDE),
    (SketchTool::TrimOutside, "trim-outside", words::TRIM_OUTSIDE),
    (SketchTool::Extend, "extend", words::EXTEND),
    (SketchTool::Fillet, "sketch-fillet", words::FILLET),
    (SketchTool::Chamfer, "sketch-chamfer", words::CHAMFER),
    (SketchTool::Offset, "offset", words::OFFSET),
    (SketchTool::Mirror, "sketch-mirror", words::MIRROR),
    (SketchTool::Move, "sketch-move", words::MOVE),
    (SketchTool::Copy, "sketch-copy", words::COPY),
    (SketchTool::Rotate, "sketch-rotate", words::ROTATE),
    (SketchTool::Scale, "sketch-scale", words::SCALE),
    (
        SketchTool::LinearPattern,
        "sketch-linear-pattern",
        words::LINEAR_PATTERN,
    ),
    (
        SketchTool::CircularPattern,
        "sketch-circular-pattern",
        words::CIRCULAR_PATTERN,
    ),
    (
        SketchTool::InsertControlPoint,
        "insert-point",
        words::INSERT_POINT,
    ),
    (SketchTool::Ellipse, "ellipse", words::ELLIPSE),
    (
        SketchTool::PartialEllipse,
        "partial-ellipse",
        words::PARTIAL_ELLIPSE,
    ),
    (SketchTool::Split, "split", words::SPLIT),
];

/// A command's key where keys go now, as a Mac user reads it
/// (`AppState::key_label`: the keymap's).
pub(crate) fn keys_of(state: &AppState, id: &str) -> Option<String> {
    state.key_label(id)
}

/// What OK's button shows besides its word: Enter and a right-click in
/// the view both keep what a tool made (decision 2).
pub const OK_KEYS: cad_words::Msg = words::RMB;

/// [`OK_KEYS`] for a command whose key the keymap says (a tool's OK): its key, then RMB, which is always OK in the view;
/// only RMB once its key is unbound.
pub(crate) fn ok_keys(state: &AppState, id: &str) -> String {
    match keys_of(state, id) {
        Some(k) => words::k_rmb(&k).to_string(),
        None => words::RMB_2.text().into(),
    }
}

/// The same in a sentence, where a panel says how a tool finishes: OK's
/// and Cancel's keys the keymap's where keys go now.
pub(crate) fn finish_words(state: &AppState, ok: &str, cancel: &str) -> String {
    let ok = match keys_of(state, ok) {
        Some(k) => words::ok_k_or_right_click(&k).to_string(),
        None => words::OK_BY_RIGHT_CLICK.text().into(),
    };
    match keys_of(state, cancel) {
        Some(k) => words::ok_cancel_k(&k, &ok).to_string(),
        None => ok,
    }
}

/// Why a tool waits while another runs (`FINISH_FIRST`, in a button's
/// tooltip).
const BUSY: cad_words::Msg = crate::app_state::FINISH_FIRST;

/// Why Drawing and Export wait in an empty part.
const NO_BODY: cad_words::Msg = words::MAKE_A_BODY_FIRST;

/// The tray while a tool runs, one for parts, assemblies and drawings
/// (decision 2): [OK ↵ RMB] running `ok`, [Cancel Esc]
/// running `cancel`, each key the keymap's where keys go now. The tool's name is the panel's title, not here.
pub fn finish_actions(state: &AppState, ok: &'static str, cancel: &'static str) -> Vec<Action> {
    finish_actions_with(ok, cancel, ok_keys(state, ok), keys_of(state, cancel))
}

/// [`finish_actions`] with the keys given: a drawing's, whose tools and
/// hosted sketches take Enter and Esc before its keymap does.
pub fn finish_actions_with(
    ok: &'static str,
    cancel: &'static str,
    ok_keys: String,
    cancel_keys: Option<String>,
) -> Vec<Action> {
    vec![
        Action {
            command: ok,
            icon: "check",
            label: cad_words::app::OK.text().into(),
            keys: Some(ok_keys),
            primary: true,
            why: None,
        },
        Action {
            command: cancel,
            icon: "x",
            label: cad_words::app::CANCEL.text().into(),
            keys: cancel_keys,
            primary: false,
            why: None,
        },
    ]
}

pub fn actions(state: &AppState) -> Vec<Action> {
    let Some(d) = state.active() else {
        return Vec::new();
    };
    let action = |command, icon, label: &str, keys: Option<String>, primary| Action {
        command,
        icon,
        label: label.to_owned(),
        keys,
        primary,
        why: None,
    };
    // what is open only to look at: it closes, nothing to keep or cancel
    if d.viewing() {
        let (command, label) = if d.session().is_some() {
            ("sketch.exit", words::EXIT_SKETCH.text())
        } else if d.feature_tool.is_some() {
            ("feature.cancel", words::CLOSE.text())
        } else if d.assembly.as_ref().is_some_and(|v| v.mate.is_some()) {
            ("mate.cancel", words::CLOSE.text())
        } else {
            ("pattern.cancel", words::CLOSE.text())
        };
        return vec![action(command, "x", label, keys_of(state, command), true)];
    }
    // the Section tool, a part's or an assembly's: OK
    // faint while it has nothing to cut at, why in its tooltip
    if d.section_tool_open() && d.feature_tool.is_none() && matches!(d.mode, Mode::Model) {
        // its Enter is its own while it runs, not the keymap's
        let mut acts = finish_actions_with(
            "evaluate.section_accept",
            "evaluate.section_cancel",
            OK_KEYS.text().into(),
            keys_of(state, "selection.clear"),
        );
        acts[0].why = state.section_ok_waits().map(|w| w.text().to_owned());
        return acts;
    }
    // an assembly: the Mate tool's OK and Close, else what
    // starts things
    if let Some(v) = &d.assembly {
        // the same tray as a part's tool (decision 2): OK, Cancel; OK faint
        // while the tool waits, why in its tooltip, as its panel's
        if let Some(tool) = &v.mate {
            let mut acts = finish_actions(state, "mate.accept", "mate.cancel");
            acts[0].why = tool.ok_waits().map(|w| w.render().into_owned());
            return acts;
        }
        // its keys are its own while it runs, not the keymap's
        if let Some(tool) = &v.pattern {
            let mut acts = finish_actions_with(
                "pattern.accept",
                "pattern.cancel",
                OK_KEYS.text().into(),
                keys_of(state, "selection.clear"),
            );
            acts[0].why = tool.ok_waits().map(|w| w.render().into_owned());
            return acts;
        }
        if let Some((ok, cancel, waits)) = assembly_tool(state, v) {
            let mut acts = finish_actions_with(
                ok,
                cancel,
                OK_KEYS.text().into(),
                keys_of(state, "selection.clear"),
            );
            acts[0].why = waits;
            return acts;
        }
        return vec![start_action(state, d)];
    }
    // an algorithmic part has no sketch to make: its Script tab's Run Script
    // is what starts things
    if d.state.algo.is_some() {
        return vec![];
    }
    // Reference Image finishes as every tool does: OK faint
    // while it waits for its plane or picture, why in its tooltip
    if let Some(t) = &d.ref_image_tool {
        let mut acts = finish_actions(state, "ref_image.accept", "ref_image.cancel");
        acts[0].why = t.ok_waits().map(|w| w.text().to_owned());
        return acts;
    }
    if let Some(t) = &d.feature_tool {
        // A right-click keeps the feature anywhere in the view; Enter does too. The panel's title names the tool;
        // the tray is the same for every tool, in parts, assemblies and
        // drawings (decision 2). OK faint on a failed
        // build and while it waits for its input, why in its tooltip.
        let mut acts = finish_actions(state, "feature.accept", "feature.cancel");
        acts[0].why = t.ok_waits().map(|w| w.to_string());
        return acts;
    }
    // one a part keeps, being edited: OK changes its copies
    if d.session().is_some() && d.template_of.is_some() {
        return vec![
            action(
                "part_template.ok",
                "check",
                cad_words::app::OK.text(),
                None,
                true,
            ),
            action(
                "part_template.discard",
                "x",
                words::DISCARD.text(),
                None,
                false,
            ),
        ];
    }
    // a template's sketch stays open while its tab is
    if d.session().is_some() && d.state.template {
        return vec![];
    }
    if d.session().is_some() {
        // the sketch finishes by this button, Exit Sketch having no key
        // and a right-click with nothing armed opening a
        // menu whose first row it is, and Discard by its key; each hint from the keymap
        return vec![
            action(
                "sketch.exit",
                "check",
                words::EXIT_SKETCH.text(),
                keys_of(state, "sketch.exit"),
                true,
            ),
            action(
                "sketch.discard",
                "x",
                words::DISCARD.text(),
                keys_of(state, "sketch.discard"),
                false,
            ),
        ];
    }
    if matches!(d.mode, Mode::Picking { .. }) {
        return vec![action(
            "selection.clear",
            "x",
            cad_words::app::CANCEL.text(),
            Some(words::ESC.text().into()),
            false,
        )];
    }
    // Freeform has no sketch to make: its curves are drawn in
    // the model, and what is armed there finishes as every tool does, with
    // nothing to exit: OK is what ↵ and a right-click do (the gesture ends,
    // else what is armed is put down), Cancel what Esc does. The Curves' editor takes ↵ and Esc before the
    // keymap, as a drawing's sketch does.
    if d.is_free() {
        let armed = d
            .editor
            .as_ref()
            .filter(|_| d.curves_live())
            .is_some_and(crate::sketch_edit::Editor::armed);
        return if armed {
            finish_actions_with(
                "sketch.tool_ok",
                "selection.clear",
                OK_KEYS.text().into(),
                keys_of(state, "selection.clear"),
            )
        } else {
            vec![]
        };
    }
    vec![start_action(state, d)]
}

/// The OK and Cancel of an assembly's other tools while one is open, and what
/// its OK waits for, as its panel has them.
fn assembly_tool(
    state: &AppState,
    v: &crate::assembly_edit::AssemblyView,
) -> Option<(&'static str, &'static str, Option<String>)> {
    if v.grab.is_some() {
        return Some(("assembly.grab_accept", "assembly.grab_cancel", None));
    }
    if let Some(p) = &v.placing {
        let waits =
            (!p.ready()).then(|| cad_words::ui::assembly_panels::THE_COPIES_ARE_ON_THEIR_WAY);
        return Some((
            "assembly.place_accept",
            "assembly.place_cancel",
            waits.map(|w| w.text().to_owned()),
        ));
    }
    if let Some(sp) = &v.splitting {
        let waits = sp.ticked.is_empty().then(|| {
            cad_words::ui::assembly_panels::TICK_A_BODY_TO_KEEP
                .text()
                .to_owned()
        });
        return Some(("assembly.split_accept", "assembly.split_cancel", waits));
    }
    if v.transform.is_some() {
        return Some((
            "assembly.transform_accept",
            "assembly.transform_cancel",
            None,
        ));
    }
    if let Some(t) = &v.sub {
        let waits = t.waits().map(|w| w.render().into_owned());
        return Some(("assembly.sub_accept", "assembly.sub_cancel", waits));
    }
    let t = state.explode_tool()?;
    let waits = t.waits().map(|w| w.text().to_owned());
    Some(("assembly.explode_accept", "assembly.explode_cancel", waits))
}

/// What the tray starts things with, nothing running: an assembly's Insert
/// Components, a part's New Sketch.
fn start_action(state: &AppState, d: &crate::app_state::OpenDocument) -> Action {
    let (command, icon, label) = if d.assembly.is_some() {
        (
            "assembly.insert",
            "insert-component",
            words::INSERT_COMPONENTS,
        )
    } else {
        ("sketch.new", "sketch", words::NEW_SKETCH)
    };
    Action {
        command,
        icon,
        label: label.text().to_owned(),
        keys: keys_of(state, command),
        primary: true,
        why: None,
    }
}

/// The showing tab's tools, lit or greyed as the moment has them, in its
/// layout's order and sizes (`bar_layout`).
pub fn items(state: &AppState) -> Vec<Item> {
    flatten(grouped(state))
}

/// A group of the bar as it is drawn: its heading and buttons.
#[derive(Clone, Debug, PartialEq)]
pub struct BarGroup {
    pub heading: Option<String>,
    pub items: Vec<Item>,
}

/// The groups' buttons with a divider between groups.
pub fn flatten(groups: Vec<BarGroup>) -> Vec<Item> {
    let mut out = Vec::new();
    for g in groups {
        if g.items.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(Item::Separator);
        }
        out.extend(g.items);
    }
    out
}

/// The tab showing, in its groups: what applies now on Volastra's tabs,
/// every button on the user's own (one that cannot run now greyed, saying
/// why), and every button of the tab while customising, one group for
/// each of the arrangement's.
pub fn grouped(state: &AppState) -> Vec<BarGroup> {
    let Some(tab) = state.bar_tab() else {
        return Vec::new();
    };
    if state.customising_bar() {
        let cat = catalogue(state);
        return state
            .shown_layout()
            .unwrap_or_default()
            .groups
            .iter()
            .map(|g| BarGroup {
                heading: g.heading.clone(),
                items: g
                    .buttons
                    .iter()
                    .map(|b| item_for(state, &cat, &b.command, b.size))
                    .collect(),
            })
            .collect();
    }
    if matches!(tab, BarTab::Own(_)) {
        let cat = catalogue(state);
        return state
            .tab_layout(tab)
            .groups
            .iter()
            .map(|g| BarGroup {
                heading: g.heading.clone(),
                items: g
                    .buttons
                    .iter()
                    .filter(|b| known(state, &cat, &b.command))
                    .map(|b| item_for(state, &cat, &b.command, b.size))
                    .collect(),
            })
            .filter(|g| !g.items.is_empty())
            .collect();
    }
    let all = offered_all(state, tab);
    let mut offered: Vec<Item> = all
        .iter()
        .filter(|(_, applies)| *applies)
        .map(|(i, _)| i.clone())
        .collect();
    let l = state.tab_layout(tab);
    // a button brought from another tab: as that tab offers it, where it
    // applies now; the tab's own that do not apply now stay out
    let mut cat: Option<Vec<(Item, bool)>> = None;
    for c in l.commands() {
        if all.iter().any(|(i, _)| i.command().map(slot) == Some(c)) {
            continue;
        }
        let cat = cat.get_or_insert_with(|| catalogue(state));
        if let Some((i, true)) = cat.iter().find(|(i, _)| i.command().map(slot) == Some(c)) {
            offered.push(i.clone());
        }
    }
    arrange_groups(&l, offered)
}

/// What a tab offers (separators dropped) in its arrangement's groups and
/// sizes; a button the arrangement does not know (new in a release) at
/// the end in a group of its own, large, unless the user took it off.
pub fn arrange_groups(l: &crate::bar_custom::TabLayout, offered: Vec<Item>) -> Vec<BarGroup> {
    let mut pool: Vec<Option<Item>> = offered
        .into_iter()
        .filter(|i| *i != Item::Separator)
        .map(Some)
        .collect();
    let mut out = Vec::new();
    for g in &l.groups {
        let mut items = Vec::new();
        for b in &g.buttons {
            let found = pool
                .iter_mut()
                .find(|i| i.as_ref().and_then(Item::command).map(slot) == Some(b.command.as_str()));
            if let Some(mut item) = found.and_then(Option::take) {
                if let Item::Button { size, .. } = &mut item {
                    *size = b.size;
                }
                items.push(item);
            }
        }
        if !items.is_empty() {
            out.push(BarGroup {
                heading: g.heading.clone(),
                items,
            });
        }
    }
    let strays: Vec<Item> = pool
        .into_iter()
        .flatten()
        .filter(|i| i.command().is_none_or(|c| !l.removed.contains(slot(c))))
        .map(|mut i| {
            if let Item::Button { size, .. } = &mut i {
                *size = Size::Large;
            }
            i
        })
        .collect();
    if !strays.is_empty() {
        out.push(BarGroup {
            heading: None,
            items: strays,
        });
    }
    out
}

/// The layout's name for a button whose command changes with the state.
fn slot(command: &str) -> &str {
    match command {
        "assembly.exit_isolate" => "assembly.isolate",
        c => c,
    }
}

/// Every button the row's tabs have, lit or greyed as now, each with
/// whether it applies now; a command on two tabs once.
pub(crate) fn catalogue(state: &AppState) -> Vec<(Item, bool)> {
    let Some(row) = state.bar_row() else {
        return Vec::new();
    };
    let mut out: Vec<(Item, bool)> = Vec::new();
    for tab in state.row_available(row) {
        for (i, applies) in offered_all(state, tab) {
            let Some(c) = i.command() else {
                continue;
            };
            match out.iter_mut().find(|(o, _)| o.command() == Some(c)) {
                // the one that applies now speaks for it
                Some(o) if applies && !o.1 => *o = (i, applies),
                Some(_) => {}
                None => out.push((i, applies)),
            }
        }
    }
    out
}

/// Whether the bar can draw `command`: a tab has it, or the registry.
fn known(state: &AppState, cat: &[(Item, bool)], command: &str) -> bool {
    cat.iter()
        .any(|(i, _)| i.command().map(slot) == Some(command))
        || state.commands.get(command).is_some()
}

/// `command`'s button as the bar draws it at `size`: as a tab offers it,
/// greyed and saying why when it does not apply now; one no tab offers
/// now, by its title, greyed.
pub(crate) fn item_for(state: &AppState, cat: &[(Item, bool)], command: &str, size: Size) -> Item {
    let found = cat
        .iter()
        .find(|(i, _)| i.command().map(slot) == Some(command))
        .cloned();
    let mut item = match found {
        Some((i, true)) => i,
        Some((i, false)) => {
            let reason = if state.active().is_some_and(|d| d.session().is_some()) {
                BUSY.text()
            } else if crate::bar_layout::default_layout(BarTab::Sketch)
                .iter()
                .any(|e| matches!(e, crate::bar_layout::Entry::Button { command: c, .. } if *c == command))
            {
                OPEN_SKETCH.text()
            } else {
                words::NOT_AVAILABLE_HERE.text()
            };
            why(with(i, |_, _, d| *d = true), reason)
        }
        None => {
            let spec = state.commands.get(command);
            let (id, title) = spec.map_or(("", "?"), |s| (s.id.0, s.title()));
            why(
                with(button(id, "more", title), |_, _, d| *d = true),
                words::NOT_AVAILABLE_HERE.text(),
            )
        }
    };
    if let Item::Button { size: s, .. } = &mut item {
        *s = size;
    }
    item
}

/// Why a sketch's tool waits outside one.
const OPEN_SKETCH: cad_words::Msg = words::OPEN_A_SKETCH_FIRST;

/// Every button `tab` has, lit or greyed as now, each with whether it
/// applies now: the Sketch tab's tools in a sketch apply only in one, and
/// its tools outside one only outside. Volastra's tabs show what applies;
/// customising and the user's own tabs show them all.
pub(crate) fn offered_all(state: &AppState, tab: BarTab) -> Vec<(Item, bool)> {
    let raw: Vec<(Item, bool)> = if let Some(dt) = crate::app_bar_custom::drawing_tab_of(tab) {
        if state.drawing().is_none() {
            return Vec::new();
        }
        let ctx = state.command_context();
        let ro = state.read_only();
        crate::drawing_panels::bar_offered_on(state, dt)
            .into_iter()
            .map(|i| (unavailable(state, &ctx, &ro, i), true))
            .collect()
    } else if let Some(ct) = crate::app_bar_custom::command_tab_of(tab) {
        let Some(d) = state.active() else {
            return Vec::new();
        };
        let mut v: Vec<(Item, bool)> = offered_on(state, ct)
            .into_iter()
            .map(|i| (i, true))
            .collect();
        if ct == CommandTab::Sketch && d.assembly.is_none() {
            let others = if d.session().is_some() {
                sketch_out(d)
            } else {
                sketch_in(d, None)
            };
            for i in others {
                if i.command()
                    .is_some_and(|c| !v.iter().any(|(o, _)| o.command() == Some(c)))
                {
                    v.push((i, false));
                }
            }
        }
        let free = d.is_free();
        let ctx = state.command_context();
        let ro = state.read_only();
        v.into_iter()
            // a tool the engine does not build is left out,
            // and in Freeform one that works on a timeline
            .filter(|(i, _)| {
                i.command()
                    .is_none_or(|c| state.engine_builds(c) && state.fits_tab(c))
            })
            .filter(|(i, _)| {
                i.command()
                    .is_none_or(|c| !(free && crate::menus::features_only(c)))
            })
            .map(|(i, a)| (unavailable(state, &ctx, &ro, i), a))
            .collect()
    } else {
        Vec::new()
    };
    raw.into_iter()
        .filter(|(i, _)| *i != Item::Separator)
        .collect()
}

/// The View tab in an extension's tab, after its own tabs: the part's View tab, its layout and
/// sizes, with the tools that move that tab's own view (`view.*` in
/// `extension_state`); planes, the grid and Normal To are a part's.
pub(crate) fn ext_view_items(state: &AppState, t: &crate::extension_state::ExtTab) -> Vec<Item> {
    let offered = vec![
        button("view.fit", "fit", words::ZOOM_TO_FIT.text()),
        button("view.isometric", "view-iso", words::ISO.text()),
        button("view.front", "view-front", words::FRONT.text()),
        button("view.top", "view-top", words::TOP.text()),
        button("view.right", "view-right", words::RIGHT.text()),
        with(
            button("view.toggle_edges", "edges", words::EDGES.text()),
            |a, _, _| *a = !t.scene.hide_edges,
        ),
        with(
            button(
                "view.toggle_perspective",
                "perspective",
                words::PERSP.text(),
            ),
            |a, _, _| {
                *a = matches!(
                    t.camera.projection,
                    cad_render::Projection::Perspective { .. }
                )
            },
        ),
        with(
            button("view.toggle_shadows", "shadows", words::SHADOWS.text()),
            |a, _, _| *a = t.scene.shadows,
        ),
        with(
            button("view.toggle_occlusion", "occlusion", words::AO.text()),
            |a, _, _| *a = t.scene.occlusion,
        ),
    ];
    flatten(arrange_groups(&state.tab_layout(BarTab::View), offered))
}

/// What `tab` of the part showing offers now; `grouped` lays it out.
fn offered_on(state: &AppState, tab: CommandTab) -> Vec<Item> {
    let Some(d) = state.active() else {
        return Vec::new();
    };
    let session = d.session();
    let in_sketch = session.is_some();
    let editor = state.sketch_editor();
    // an algorithmic part's own tab
    if tab == CommandTab::Script {
        let running = d.script.running.is_some();
        let algo = d.state.algo.as_ref();
        let here = algo.and_then(|a| a.here);
        let built = algo.is_some_and(|a| a.run == cad_core::algo::Run::Built);
        return vec![
            why(
                with(
                    button("algo.run", "play", words::RUN_SCRIPT.text()),
                    |_, p, dis| {
                        *p = d.script.edited();
                        *dis = running;
                    },
                ),
                words::THE_SCRIPT_IS_RUNNING_WAIT_FOR.text(),
            ),
            why(
                with(
                    button("algo.stop", "stop", words::STOP.text()),
                    |_, _, dis| {
                        *dis = !running;
                    },
                ),
                words::STOPS_THE_SCRIPT_WHILE_IT_RUNS.text(),
            ),
            Item::Separator,
            // the part up to the cursor's line
            why(
                with(
                    button("algo.build_to_here", "history", words::BUILD_TO_HERE.text()),
                    |active, _, dis| {
                        *active = here.is_some();
                        *dis = running || !built || d.script.typed.is_some();
                    },
                ),
                words::RUN_SCRIPT_FIRST_BUILD_TO_HERE.text(),
            ),
            why(
                with(
                    button("algo.build_all", "redo", words::BUILD_ALL.text()),
                    |_, _, dis| {
                        *dis = running || here.is_none();
                    },
                ),
                words::THE_WHOLE_PART_IS_BUILT.text(),
            ),
            Item::Separator,
            why(
                with(
                    button("algo.reload_file", "rebuild", words::RELOAD.text()),
                    |_, _, dis| {
                        *dis = running || d.state.path.is_none();
                    },
                ),
                words::SAVE_THE_PART_FIRST_ITS_FILE.text(),
            ),
        ];
    }
    if let Some(v) = &d.assembly
        && tab != CommandTab::View
    {
        return match tab {
            CommandTab::Evaluate => vec![
                // its components' faces, edges and vertices, each where its
                // component is
                why(
                    with(
                        button("evaluate.measure", "measure", words::MEASURE.text()),
                        |on, _, dis| {
                            *on = d.evaluate.panel == Some(crate::evaluate::EvalPanel::Measure);
                            *dis = v.mate.is_some() || v.pattern.is_some() || v.placing.is_some();
                        },
                    ),
                    BUSY.text(),
                ),
                // the whole's and each component's
                why(
                    with(
                        button("evaluate.mass_properties", "mass", words::MASS_PROPS.text()),
                        |on, _, dis| {
                            *on = d.evaluate.panel == Some(crate::evaluate::EvalPanel::Mass);
                            *dis = v.mate.is_some() || v.pattern.is_some() || v.placing.is_some();
                        },
                    ),
                    BUSY.text(),
                ),
                Item::Separator,
                // as a part's
                why(
                    with(
                        button(
                            "evaluate.section_view",
                            "section-view",
                            words::SECTION.text(),
                        ),
                        // lit while its tool runs, as every tool's
                        |on, _, dis| {
                            *on = d.section_tool_open();
                            *dis = v.mate.is_some() || v.pattern.is_some() || v.placing.is_some();
                        },
                    ),
                    BUSY.text(),
                ),
                // what shows, never waiting
                with(
                    button("evaluate.wireframe", "wireframe", words::WIREFRAME.text()),
                    |on, _, _| {
                        *on = d.evaluate.wireframe;
                    },
                ),
                why(
                    with(
                        button(
                            "evaluate.interference",
                            "interference",
                            words::INTERFERENCE.text(),
                        ),
                        |on, _, dis| {
                            *on =
                                d.evaluate.panel == Some(crate::evaluate::EvalPanel::Interference);
                            *dis = v.mate.is_some() || v.pattern.is_some() || v.placing.is_some();
                        },
                    ),
                    BUSY.text(),
                ),
                Item::Separator,
                // each part's triangles at each level
                with(
                    button(
                        "evaluate.part_performance",
                        "performance",
                        words::PERFORMANCE.text(),
                    ),
                    |on, _, _| {
                        *on = d.evaluate.panel == Some(crate::evaluate::EvalPanel::Performance);
                    },
                ),
            ],
            _ => assembly_items(state, d, v),
        };
    }
    // in Freeform a hidden tab shows Solids (`AppState::bar_tab`)
    let tab = match tab {
        CommandTab::SheetMetal | CommandTab::Sketch if d.is_free() => CommandTab::Solids,
        tab => tab,
    };
    match tab {
        // a part shown after an assembly or an algorithmic part: its first
        // tab
        CommandTab::Solids | CommandTab::Assembly | CommandTab::Script => {
            // While a feature tool runs the others wait: its own button
            // lights, Extruded Cut for an extrude that cuts, as its panel
            // names it Cut-Extrude.
            let running = d
                .feature_tool
                .as_ref()
                .map(|t| (t.kind, t.cuts_by_extrude()));
            let solid = |id: &'static str, icon, label, kind: Option<ToolKind>| {
                let lit = running
                    .is_some_and(|(k, cuts)| Some(k) == kind && cuts == (id == "feature.cut"));
                // a start stays live: a click keeps the running tool, then
                // starts; Rebuild waits
                why(
                    with(button(id, icon, label), |a, _, dis| {
                        *a = lit;
                        *dis = running.is_some() && !lit && !starts_something(id);
                    }),
                    BUSY.text(),
                )
            };
            vec![
                solid(
                    "feature.extrude",
                    "boss",
                    words::EXTRUDE.text(),
                    Some(ToolKind::Extrude),
                ),
                // Extruded Cut: the body Cut is the other one
                solid(
                    "feature.cut",
                    "cut",
                    words::EXTRUDED_CUT.text(),
                    Some(ToolKind::Extrude),
                ),
                solid(
                    "feature.revolve",
                    "revolve",
                    words::REVOLVE.text(),
                    Some(ToolKind::Op(OpKind::Revolve)),
                ),
                solid(
                    "feature.sweep",
                    "sweep",
                    words::SWEEP.text(),
                    Some(ToolKind::Op(OpKind::Sweep)),
                ),
                Item::Separator,
                solid(
                    "feature.fillet",
                    "fillet",
                    words::FILLET.text(),
                    Some(ToolKind::Fillet),
                ),
                solid(
                    "feature.shell",
                    "shell",
                    words::SHELL.text(),
                    Some(ToolKind::Op(OpKind::Shell)),
                ),
                solid(
                    "feature.draft",
                    "draft",
                    words::DRAFT.text(),
                    Some(ToolKind::Op(OpKind::Draft)),
                ),
                solid(
                    "feature.hole",
                    "hole",
                    words::HOLE.text(),
                    Some(ToolKind::Op(OpKind::Hole)),
                ),
                Item::Separator,
                solid(
                    "feature.linear_pattern",
                    "linear-pattern",
                    words::LINEAR.text(),
                    Some(ToolKind::Op(OpKind::LinearPattern)),
                ),
                solid(
                    "feature.circular_pattern",
                    "circular-pattern",
                    words::CIRCULAR.text(),
                    Some(ToolKind::Op(OpKind::CircularPattern)),
                ),
                solid(
                    "feature.mirror",
                    "mirror",
                    words::MIRROR.text(),
                    Some(ToolKind::Op(OpKind::Mirror)),
                ),
                solid(
                    "feature.loft",
                    "loft",
                    words::LOFT.text(),
                    Some(ToolKind::Loft),
                ),
                Item::Separator,
                solid(
                    "feature.combine",
                    "combine",
                    words::COMBINE.text(),
                    Some(ToolKind::Op(OpKind::Combine)),
                ),
                // not `feature.cut`, Extruded Cut's
                solid(
                    "feature.cut_bodies",
                    "cut-bodies",
                    words::CUT.text(),
                    Some(ToolKind::Op(OpKind::Cut)),
                ),
                solid(
                    "feature.move_bodies",
                    "move-bodies",
                    words::MOVE.text(),
                    Some(ToolKind::Op(OpKind::MoveBodies)),
                ),
                solid(
                    "feature.scale",
                    "scale-bodies",
                    words::SCALE.text(),
                    Some(ToolKind::Op(OpKind::Scale)),
                ),
                Item::Separator,
                solid(
                    "feature.plane",
                    "plane",
                    words::PLANE.text(),
                    Some(ToolKind::Plane),
                ),
                solid(
                    "feature.axis",
                    "axis",
                    words::AXIS.text(),
                    Some(ToolKind::Op(OpKind::Axis)),
                ),
                solid(
                    "feature.point",
                    "point",
                    words::POINT.text(),
                    Some(ToolKind::Op(OpKind::Point)),
                ),
                // a picture laid on a plane: lit while it runs
                with(
                    solid(
                        "ref_image.new",
                        "reference-image",
                        words::REFERENCE_IMAGE.text(),
                        None,
                    ),
                    |a, _, _| *a = d.ref_image_tool.is_some(),
                ),
                Item::Separator,
                solid("edit.rebuild", "rebuild", words::REBUILD.text(), None),
                Item::Separator,
                {
                    // a body hidden in the Outliner still draws
                    let empty = state.kernel_solids && !d.has_solid() && d.bodies().is_empty();
                    // live while a tool runs: it is kept first
                    let item = with(
                        button("drawing.new_from_part", "d-drawing", words::DRAWING.text()),
                        |_, _, dis| *dis = empty,
                    );
                    why(item, NO_BODY.text())
                },
                // STEP, STL, 3MF
                {
                    let item = with(
                        button("file.export_part", "d-export-i", words::EXPORT.text()),
                        |a, _, dis| {
                            *a = state.files.export.is_some();
                            *dis = d.bodies().is_empty();
                        },
                    );
                    why(item, NO_BODY.text())
                },
                // a STEP file's bodies
                solid(
                    "feature.import",
                    "import-bodies",
                    words::IMPORT.text(),
                    Some(ToolKind::Op(OpKind::Import)),
                ),
            ]
        }
        // Sheet metal's tools: folded or flat is a view
        CommandTab::SheetMetal => {
            let running = d.feature_tool.as_ref().map(|t| t.kind);
            let tool = |id, icon, label, kind: ToolKind| {
                with(button(id, icon, label), move |a, _, _| {
                    *a = running == Some(kind);
                })
            };
            vec![
                tool(
                    "feature.base_flange",
                    "base-flange",
                    words::BASE_FLANGE.text(),
                    ToolKind::Op(OpKind::BaseFlange),
                ),
                why(
                    with(
                        button(
                            "feature.edge_flange",
                            "edge-flange",
                            words::EDGE_FLANGE.text(),
                        ),
                        |a, _, dis| {
                            *a = running == Some(ToolKind::Op(OpKind::EdgeFlange));
                            *dis = !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
                why(
                    with(
                        button("feature.hem", "hem", words::HEM.text()),
                        |a, _, dis| {
                            *a = running == Some(ToolKind::Op(OpKind::Hem));
                            *dis = !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
                why(
                    with(
                        button(
                            "feature.sketched_bend",
                            "sketched-bend",
                            words::SKETCHED_BEND.text(),
                        ),
                        |a, _, dis| {
                            *a = running == Some(ToolKind::Op(OpKind::SketchedBend));
                            *dis = !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
                why(
                    with(
                        button("feature.jog", "jog", words::JOG.text()),
                        |a, _, dis| {
                            *a = running == Some(ToolKind::Op(OpKind::Jog));
                            *dis = !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
                why(
                    with(
                        button("feature.tab", "sheet-tab", words::TAB.text()),
                        |a, _, dis| {
                            *a = running == Some(ToolKind::Op(OpKind::Tab));
                            *dis = !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
                why(
                    with(
                        button(
                            "feature.closed_corner",
                            "closed-corner",
                            words::CLOSED_CORNER.text(),
                        ),
                        |a, _, dis| {
                            *a = running == Some(ToolKind::Op(OpKind::ClosedCorner));
                            *dis = !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
                why(
                    with(
                        button("feature.normal_cut", "normal-cut", words::NORMAL_CUT.text()),
                        |a, _, dis| {
                            *a = running == Some(ToolKind::Op(OpKind::NormalCut));
                            *dis = !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
                why(
                    with(
                        button(
                            "feature.break_corner",
                            "break-corner",
                            words::BREAK_CORNER.text(),
                        ),
                        |a, _, dis| {
                            *a = running == Some(ToolKind::Op(OpKind::BreakCorner));
                            *dis = !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
                why(
                    with(
                        button(
                            "feature.corner_relief",
                            "corner-relief",
                            words::CORNER_RELIEF.text(),
                        ),
                        |a, _, dis| {
                            *a = running == Some(ToolKind::Op(OpKind::CornerRelief));
                            *dis = !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
                why(
                    with(
                        button("feature.bend_notch", "bend-notch", words::BEND_NOTCH.text()),
                        |a, _, dis| {
                            *a = running == Some(ToolKind::Op(OpKind::BendNotch));
                            *dis = !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
                Item::Separator,
                why(
                    with(
                        button(
                            "view.toggle_flat_pattern",
                            "flat-pattern",
                            words::FLAT_PATTERN.text(),
                        ),
                        |a, _, dis| {
                            *a = d.flat;
                            *dis = !d.flat && !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
                why(
                    with(
                        button("evaluate.bends", "bend-data", words::BEND_DATA.text()),
                        |a, _, dis| {
                            *a = d.evaluate.panel == Some(crate::evaluate::EvalPanel::Bends);
                            *dis = !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
                why(
                    with(
                        button(
                            "evaluate.sheet_checks",
                            "sheet-checks",
                            words::SHEET_CHECKS.text(),
                        ),
                        |a, _, dis| {
                            *a = d.evaluate.panel == Some(crate::evaluate::EvalPanel::SheetChecks);
                            *dis = !d.has_sheet();
                        },
                    ),
                    words::MAKE_A_SHEET_METAL_BODY_FIRST.text(),
                ),
            ]
        }
        // Surfaces, and the tools that join them back into solids: one Extrude and one Loft make either.
        CommandTab::Surfaces => {
            let running = d.feature_tool.as_ref().map(|t| (t.kind, t.surface));
            let tool = |id, icon, label, kind: Option<(ToolKind, bool)>| {
                let item = with(button(id, icon, label), |a, _, dis| {
                    *a = running.is_some()
                        && kind.is_some_and(|(k, surface)| {
                            running.is_some_and(|(rk, rs)| {
                                rk == k && (rs == surface || !k.has_surface())
                            })
                        });
                    *dis = running.is_some() && !*a && !starts_something(id);
                });
                why(item, BUSY.text())
            };
            vec![
                tool(
                    "feature.surface_extrude",
                    "surface",
                    words::EXTRUDE.text(),
                    Some((ToolKind::Extrude, true)),
                ),
                tool(
                    "feature.surface_revolve",
                    "surface-revolve",
                    words::REVOLVE.text(),
                    Some((ToolKind::Op(OpKind::Revolve), true)),
                ),
                tool(
                    "feature.surface_sweep",
                    "surface-sweep",
                    words::SWEEP.text(),
                    Some((ToolKind::Op(OpKind::Sweep), true)),
                ),
                // the Surfaces tab's Loft makes a surface: in its colour
                tool(
                    "feature.loft",
                    "surface-loft",
                    words::LOFT.text(),
                    Some((ToolKind::Loft, true)),
                ),
                Item::Separator,
                tool(
                    "feature.boundary",
                    "boundary",
                    words::BOUNDARY.text(),
                    Some((ToolKind::Boundary, false)),
                ),
                tool(
                    "feature.velar",
                    "velar",
                    words::VELAR.text(),
                    Some((ToolKind::Velar, false)),
                ),
                Item::Separator,
                tool(
                    "feature.knit",
                    "knit",
                    words::KNIT.text(),
                    Some((ToolKind::Knit, false)),
                ),
                // surfaces and solids cut, pieces deleted
                tool(
                    "feature.cut_bodies",
                    "cut-bodies",
                    words::CUT.text(),
                    Some((ToolKind::Op(OpKind::Cut), false)),
                ),
                // surfaces scaled as solids are
                tool(
                    "feature.scale",
                    "scale-bodies",
                    words::SCALE.text(),
                    Some((ToolKind::Op(OpKind::Scale), false)),
                ),
                Item::Separator,
                // the surface tools after Cut
                tool(
                    "feature.thicken",
                    "thicken",
                    words::THICKEN.text(),
                    Some((ToolKind::Op(OpKind::Thicken), false)),
                ),
                tool(
                    "feature.offset_surface",
                    "offset-surface",
                    words::OFFSET.text(),
                    Some((ToolKind::Op(OpKind::OffsetSurface), false)),
                ),
                tool(
                    "feature.extend_surface",
                    "extend-surface",
                    words::EXTEND.text(),
                    Some((ToolKind::Op(OpKind::ExtendSurface), false)),
                ),
                tool(
                    "feature.delete_face",
                    "delete-face",
                    words::DELETE_FACE.text(),
                    Some((ToolKind::Op(OpKind::DeleteFace), false)),
                ),
                // a cut's edges, its cut put back
                tool(
                    "feature.repair_surface",
                    "repair-surface",
                    words::REPAIR_SURFACE.text(),
                    Some((ToolKind::Op(OpKind::RepairSurface), false)),
                ),
                // faces split by a sketch, the body one
                tool(
                    "feature.split_surface",
                    "split-surface",
                    words::SPLIT_SURFACE.text(),
                    Some((ToolKind::Op(OpKind::SplitSurface), false)),
                ),
                Item::Separator,
                tool(
                    "feature.plane",
                    "plane",
                    words::PLANE.text(),
                    Some((ToolKind::Plane, false)),
                ),
                // a curve where two sketches cross
                tool(
                    "feature.projected_curve",
                    "projected-curve",
                    words::PROJECTED_CURVE.text(),
                    Some((ToolKind::Op(OpKind::ProjectedCurve), false)),
                ),
                // a sketch on no plane
                tool("sketch.new_3d", "sketch-3d", words::_3D_SKETCH.text(), None),
            ]
        }
        CommandTab::View => {
            let can_normal = in_sketch || d.normal_frame().is_some();
            let mut items = vec![
                button("view.fit", "fit", words::ZOOM_TO_FIT.text()),
                Item::Separator,
                button("view.isometric", "view-iso", words::ISO.text()),
                button("view.front", "view-front", words::FRONT.text()),
                button("view.top", "view-top", words::TOP.text()),
                button("view.right", "view-right", words::RIGHT.text()),
                why(
                    with(
                        button("view.normal_to", "normal", words::NORMAL_TO.text()),
                        |_, _, dis| *dis = !can_normal,
                    ),
                    words::SELECT_A_FLAT_FACE_OR_A.text(),
                ),
                Item::Separator,
                // every plane, sketch, axis, point and curve
                with(
                    button(
                        "view.toggle_references",
                        "references",
                        words::REFERENCES.text(),
                    ),
                    |a, _, _| *a = d.references,
                ),
                with(
                    button("view.toggle_planes", "plane", words::PLANES.text()),
                    |a, _, _| *a = d.planes,
                ),
                with(
                    button("view.toggle_edges", "edges", words::EDGES.text()),
                    |a, _, _| *a = d.edges,
                ),
            ];
            // Freeform's alone
            if d.is_free() {
                items.push(with(
                    button("view.toggle_sketches", "sketch", words::SKETCHES.text()),
                    |a, _, _| *a = d.sketch_switch,
                ));
            }
            items.extend([
                with(
                    button(
                        "view.toggle_perspective",
                        "perspective",
                        words::PERSP.text(),
                    ),
                    |a, _, _| {
                        *a = matches!(
                            d.camera.projection,
                            cad_render::Projection::Perspective { .. }
                        )
                    },
                ),
                with(
                    button("view.toggle_shadows", "shadows", words::SHADOWS.text()),
                    |a, _, _| *a = d.shadows,
                ),
                with(
                    button("view.toggle_occlusion", "occlusion", words::AO.text()),
                    |a, _, _| *a = d.occlusion,
                ),
                // the grid is the sketch's: its Sketch tab has it
            ]);
            items
        }
        // Looking at the part without changing it (Evaluate tab).
        CommandTab::Evaluate => {
            use crate::evaluate::EvalPanel;
            let (running, panel) = (d.feature_tool.is_some(), d.evaluate.panel);
            let tool = |id, icon, label, on: bool| {
                let item = with(button(id, icon, label), |a, _, dis| {
                    *a = on;
                    *dis = (running || in_sketch) && !starts_something(id);
                });
                why(item, BUSY.text())
            };
            vec![
                tool(
                    "evaluate.measure",
                    "measure",
                    words::MEASURE.text(),
                    panel == Some(EvalPanel::Measure),
                ),
                tool(
                    "evaluate.mass_properties",
                    "mass",
                    words::MASS_PROPS.text(),
                    panel == Some(EvalPanel::Mass),
                ),
                Item::Separator,
                // lit while its tool runs, as every tool's
                tool(
                    "evaluate.section_view",
                    "section-view",
                    words::SECTION.text(),
                    d.section_tool_open(),
                ),
                // what shows: never waits, a tool or a sketch open
                with(
                    button("evaluate.wireframe", "wireframe", words::WIREFRAME.text()),
                    |on, _, _| {
                        *on = d.evaluate.wireframe;
                    },
                ),
                tool(
                    "evaluate.draft_analysis",
                    "draft-analysis",
                    words::DRAFT.text(),
                    d.evaluate.draft.is_some(),
                ),
                tool(
                    "evaluate.interference",
                    "interference",
                    words::INTERFERENCE.text(),
                    panel == Some(EvalPanel::Interference),
                ),
                Item::Separator,
                tool(
                    "evaluate.part_performance",
                    "performance",
                    words::PERFORMANCE.text(),
                    panel == Some(EvalPanel::Performance),
                ),
            ]
            .into_iter()
            // what extensions open on the part: a study reads it
            .chain(
                (!state.extensions.openers.is_empty())
                    .then_some(Item::Separator)
                    .into_iter()
                    .chain(
                        state
                            .extensions
                            .openers
                            .iter()
                            .map(|(id, icon, label)| tool(id, icon, label, false)),
                    ),
            )
            .collect()
        }
        // Drawing tools and relations are in the view's docks; the bar
        // keeps what applies to the whole sketch.
        // what a 3D sketch has of the rest: the rest needs a plane to stay on
        CommandTab::Sketch if in_sketch && editor.is_some_and(|e| e.space.is_some()) => {
            let construction = editor.is_some_and(|e| e.construction);
            let projecting = editor.is_some_and(|e| e.projecting());
            let combed = editor.is_some_and(|e| !e.combs.is_empty());
            let inserting =
                editor.and_then(|e| e.tool_kind()) == Some(SketchTool::InsertControlPoint);
            vec![
                with(
                    button(
                        "sketch.construction",
                        "construction",
                        words::CONSTRUCT.text(),
                    ),
                    |a, _, _| *a = construction,
                ),
                // the model's edges brought in where they are
                with(
                    button("sketch.project", "project", words::PROJECT.text()),
                    |a, _, _| *a = projecting,
                ),
                Item::Separator,
                button(
                    "sketch.show_control_points",
                    "control-points",
                    words::CONTROL_POINTS.text(),
                ),
                // the knot put in where the curve is in space
                with(
                    button(
                        "sketch.insert_control_point",
                        "insert-point",
                        words::INSERT_POINT.text(),
                    ),
                    |a, _, _| *a = inserting,
                ),
                // the curve's degree changed where it is
                button("sketch.raise_degree", "degree-up", words::DEGREE.text()),
                button("sketch.lower_degree", "degree-down", words::DEGREE_2.text()),
                with(
                    button(
                        "sketch.curvature_comb",
                        "curvature-comb",
                        words::COMB.text(),
                    ),
                    |a, _, _| *a = combed,
                ),
                Item::Separator,
                button("view.normal_to", "normal", words::NORMAL_TO.text()),
            ]
        }
        CommandTab::Sketch if in_sketch => sketch_in(d, editor),
        // Drawing tools live in the sketch's docks (a key still starts a
        // sketch with one); the tab keeps what is used less often.
        CommandTab::Sketch => sketch_out(d),
    }
}

/// The Sketch tab outside a sketch.
fn sketch_out(d: &crate::app_state::OpenDocument) -> Vec<Item> {
    [
        // a sketch on no plane starts here too: nothing to pick first
        button("sketch.new_3d", "sketch-3d", words::_3D_SKETCH.text()),
        why(
            with(
                button("sketch.edit", "edit-sketch", words::EDIT.text()),
                |_, _, dis| *dis = d.selected_sketch().is_none(),
            ),
            words::SELECT_A_SKETCH_FIRST.text(),
        ),
        Item::Separator,
    ]
    .into_iter()
    .chain(sketch_extras())
    .collect()
}

/// The Sketch tab in a sketch on a plane: what applies to the whole
/// sketch, the drawing tools and relations being in the view's docks.
fn sketch_in(
    d: &crate::app_state::OpenDocument,
    editor: Option<&crate::sketch_edit::Editor>,
) -> Vec<Item> {
    let construction = editor.is_some_and(|e| e.construction);
    let projecting = editor.is_some_and(|e| e.projecting());
    let intersecting = editor.is_some_and(|e| e.intersecting());
    vec![
        with(
            button(
                "sketch.construction",
                "construction",
                words::CONSTRUCT.text(),
            ),
            |a, _, _| *a = construction,
        ),
        with(
            button("sketch.project", "project", words::PROJECT.text()),
            |a, _, _| *a = projecting,
        ),
        with(
            button(
                "sketch.intersection_curve",
                "intersection-curve",
                words::INTERSECTION.text(),
            ),
            |a, _, _| *a = intersecting,
        ),
        Item::Separator,
    ]
    .into_iter()
    .chain(transforms(editor))
    .chain([Item::Separator])
    .chain(curve_items(editor))
    .chain([Item::Separator])
    .chain(sketch_extras())
    .chain([
        Item::Separator,
        // a template put down, lit while it runs
        with(
            button(
                "sketch.insert_entity",
                "sketch-entity",
                words::INSERT_ENTITY.text(),
            ),
            |a, _, _| *a = editor.and_then(|e| e.tool_kind()) == Some(SketchTool::InsertEntity),
        ),
        Item::Separator,
        button("view.normal_to", "normal", words::NORMAL_TO.text()),
        with(
            button("view.toggle_grid", "grid", words::GRID.text()),
            |a, _, _| *a = d.grid,
        ),
    ])
    .collect()
}

/// Why an assembly's tool waits for a pick.
const PICK_COMPONENT: cad_words::Msg = words::SELECT_A_COMPONENT_FIRST;

/// The Assembly tab: Assembly toolbar.
fn assembly_items(
    state: &AppState,
    d: &crate::app_state::OpenDocument,
    v: &crate::assembly_edit::AssemblyView,
) -> Vec<Item> {
    use crate::assembly_edit::Motion;
    use cad_words::ui::{exploded as exploded_words, sub_assembly as sub_words};
    let comps = crate::assembly_state::selected_components(d);
    let sub = v.sub.as_ref().map(|t| t.which);
    let none = comps.is_empty();
    let mating = v.mate.is_some();
    // a mate previewed: what changes the assembly waits for its OK or
    // Cancel
    let previewing = v.mate.as_ref().is_some_and(|t| t.session || t.busy);
    let a = d.state.assembly.as_ref();
    let any_fixed = a.is_some_and(|a| {
        comps
            .iter()
            .any(|c| a.component(c).is_some_and(|c| c.fixed))
    });
    // Hide and Isolate take a pattern selected too, as its copies
    let nothing_to_show = crate::assembly_state::selected_to_show(d).is_empty();
    let any_floating = a.is_some_and(|a| {
        comps
            .iter()
            .any(|c| a.component(c).is_some_and(|c| !c.fixed))
    });
    vec![
        with(
            button("assembly.insert", "insert-component", words::INSERT.text()),
            |on, _, _| *on = v.inserting,
        ),
        with(
            button("assembly.mate", "mate", words::MATE.text()),
            |on, _, _| *on = mating,
        ),
        with(
            button(
                "assembly.linear_pattern",
                "component-linear-pattern",
                words::LINEAR_PATTERN.text(),
            ),
            |on, _, _| *on = v.pattern.as_ref().is_some_and(|t| !t.circular),
        ),
        with(
            button(
                "assembly.circular_pattern",
                "component-circular-pattern",
                words::CIRCULAR_PATTERN.text(),
            ),
            |on, _, _| *on = v.pattern.as_ref().is_some_and(|t| t.circular),
        ),
        Item::Separator,
        with(
            button(
                "assembly.move_component",
                "component-move",
                words::MOVE.text(),
            ),
            |on, _, _| *on = v.motion == Motion::Move,
        ),
        with(
            button(
                "assembly.rotate_component",
                "component-rotate",
                words::ROTATE.text(),
            ),
            |on, _, _| *on = v.motion == Motion::Rotate,
        ),
        Item::Separator,
        why(
            with(
                button("assembly.fix", "fix", words::FIX.text()),
                |_, _, dis| *dis = previewing || none || !any_floating,
            ),
            if previewing {
                BUSY.text()
            } else if none {
                PICK_COMPONENT.text()
            } else {
                words::ALREADY_FIXED.text()
            },
        ),
        why(
            with(
                button("assembly.float", "float", words::FLOAT.text()),
                |_, _, dis| *dis = previewing || none || !any_fixed,
            ),
            if previewing {
                BUSY.text()
            } else if none {
                PICK_COMPONENT.text()
            } else {
                words::ALREADY_FLOATING.text()
            },
        ),
        Item::Separator,
        why(
            with(
                button("assembly.hide", "hide", words::HIDE_SHOW.text()),
                |_, _, dis| *dis = nothing_to_show && v.inner_picks.is_empty(),
            ),
            PICK_COMPONENT.text(),
        ),
        why(
            // with nothing selected while isolated, one level out
            with(
                button("assembly.isolate", "isolate", words::ISOLATE.text()),
                |on, _, dis| {
                    *on = !v.isolated.is_empty();
                    *dis = nothing_to_show && v.isolated.is_empty();
                },
            ),
            PICK_COMPONENT.text(),
        ),
        why(
            with(
                button("assembly.open_part", "edit", words::OPEN_PART.text()),
                |_, _, dis| *dis = comps.len() != 1 && v.inner_picks.len() != 1,
            ),
            words::SELECT_ONE_COMPONENT.text(),
        ),
        button(
            "assembly.new_part",
            "start-part",
            cad_words::ui::virtual_docs::NEW_PART.text(),
        ),
        // Open with nothing selected, they wait for picks
        with(
            button(
                "assembly.make_sub_assembly",
                "make-sub-assembly",
                sub_words::MAKE_SUB_ASSEMBLY.text(),
            ),
            |on, _, _| *on = sub == Some(crate::sub_assembly::Which::Make),
        ),
        with(
            button(
                "assembly.dissolve_sub_assembly",
                "dissolve-sub-assembly",
                sub_words::DISSOLVE_SUB_ASSEMBLY.text(),
            ),
            |on, _, _| *on = sub == Some(crate::sub_assembly::Which::Dissolve),
        ),
        Item::Separator,
        with(
            button(
                "assembly.exploded_view",
                "exploded-view",
                exploded_words::EXPLODED_VIEW.text(),
            ),
            |on, _, _| *on = v.explode.tool.is_some(),
        ),
        why(
            with(
                button(
                    "assembly.auto_explode",
                    "auto-explode",
                    exploded_words::AUTO_EXPLODE.text(),
                ),
                |_, _, dis| *dis = a.is_none_or(|a| a.components.len() < 2),
            ),
            exploded_words::NOTHING_TO_EXPLODE.text(),
        ),
        why(
            with(
                button(
                    "assembly.collapse",
                    "collapse-view",
                    exploded_words::COLLAPSE.text(),
                ),
                |_, _, dis| *dis = crate::exploded::shown(d).is_none(),
            ),
            exploded_words::ASSEMBLED_ALREADY.text(),
        ),
        Item::Separator,
        button("drawing.new_from_part", "d-drawing", words::DRAWING.text()),
        // STEP of the components where they are placed
        why(
            with(
                button("file.export_assembly", "d-export-i", words::EXPORT.text()),
                |on, _, dis| {
                    *on = state.files.export.is_some();
                    *dis = a.is_none_or(|a| a.components.is_empty());
                },
            ),
            words::INSERT_A_COMPONENT_FIRST.text(),
        ),
    ]
}

fn tabs(state_entity: &Entity<AppState>, state: &AppState) -> impl IntoElement {
    let t = &state.theme;
    let row = div()
        .h(crate::kit::dense(34.))
        .flex_none()
        .flex()
        .px(crate::kit::dense(6.))
        .border_b_1()
        .border_color(c(t.ui.border));
    // every row's tabs in the user's order, their own among them, and
    // while customising what changes them
    let row = crate::bar_custom_views::tab_row(state_entity, state, row);
    with_commit(state_entity, state, row)
}

/// The PDM: Commit at the tab row's end, while a branch is locked
/// here.
fn with_commit(state_entity: &Entity<AppState>, state: &AppState, row: gpui::Div) -> gpui::Div {
    match crate::pdm_doc_views::commit_button(state_entity, state) {
        Some(b) => row.child(div().flex_1()).child(
            div()
                .flex()
                .items_center()
                .pr(crate::kit::dense(4.))
                .child(b),
        ),
        None => row,
    }
}

/// What the tray holds at the tab's other moments, nothing running and a tool
/// running: it is as wide as the widest of them, so a tool that starts or ends
/// never moves the buttons beside it from under the pointer.
/// None in a sketch, whose own two stay as long as it is open.
fn tray_others(state: &AppState, acts: &[Action]) -> Vec<Vec<Action>> {
    let Some(first) = acts.first() else {
        return vec![];
    };
    // with their keys, which are no command's while nothing runs
    let finish = || {
        finish_actions_with(
            "feature.accept",
            "feature.cancel",
            OK_KEYS.text().into(),
            Some(words::ESC.text().into()),
        )
    };
    if state.drawing().is_some() {
        return vec![finish(), crate::drawing_panels::bar_start(state)];
    }
    let sketch = |c: &str| c.starts_with("sketch.") && c != "sketch.new";
    match state.active() {
        Some(d) if !d.viewing() && !d.is_free() && !sketch(first.command) => {
            vec![finish(), vec![start_action(state, d)]]
        }
        _ => vec![],
    }
}

/// An action as the tray draws it, before what makes it a button.
fn action_face(a: &Action, t: &cad_theme::Theme) -> gpui::Div {
    let (fg, faint) = if a.primary {
        (t.ui.accent_fg, t.ui.accent_fg)
    } else {
        (t.ui.text, t.ui.text_faint)
    };
    let face = div()
        .h(crate::kit::dense(34.))
        .px(crate::kit::dense(11.))
        .flex()
        .items_center()
        .justify_center()
        .gap(crate::kit::dense(7.))
        .rounded(crate::kit::radius(7.))
        .text_size(px(12.5))
        .text_color(c(fg))
        .child(ic(a.icon, 14., fg))
        .child(a.label.clone())
        .children((a.keys.clone()).map(|k| div().opacity(0.75).child(key_hint(k, faint, 10.5))));
    if a.primary {
        face.font_weight(FontWeight::SEMIBOLD)
    } else {
        face
    }
}

/// The tray's row, its buttons to go in.
fn tray_row() -> gpui::Div {
    div()
        .flex()
        .gap(crate::kit::dense(4.))
        .p(crate::kit::dense(3.))
}

fn tray(
    state_entity: &Entity<AppState>,
    state: &AppState,
    acts: Vec<Action>,
    others: &[Vec<Action>],
) -> impl IntoElement {
    let t = &state.theme;
    // the others laid out under it with no height: the column is as wide as
    // the widest, by the text as it is drawn, in any language
    let others = others.iter().map(|acts| {
        div()
            .h_0()
            .overflow_hidden()
            .invisible()
            .child(tray_row().children(acts.iter().map(|a| action_face(a, t).flex_none())))
    });
    let others: Vec<_> = others.collect();
    let alone = acts.len() == 1;
    let mut tray = tray_row()
        .rounded(crate::kit::radius(9.))
        .bg(c(t.ui.bg_base));
    for (i, a) in acts.into_iter().enumerate() {
        let tip = a.why.clone().map(|why| {
            let (label, keys, theme) = (a.label.clone(), a.keys.clone(), t.clone());
            move |_: &mut gpui::Window, cx: &mut gpui::App| {
                Tooltip::why(label.clone(), keys.clone(), Some(why.clone()), &theme, cx)
            }
        });
        let waits = tip.is_some();
        let name = a.command;
        let mut el = action_face(&a, t)
            .id(("action", i))
            // one alone fills the tray
            .when(alone, |el| el.w_full())
            .on_click(command(state_entity, a.command, Value::Null));
        el = if a.primary {
            el.bg(c(t.ui.accent)).hover(|s| s.opacity(0.92))
        } else {
            el.hover(|s| s.bg(c(t.ui.bg_hover)))
        };
        // it does nothing now: faint, and why in its tooltip; a click
        // still asks, and the panel says why
        if let Some(tip) = tip {
            el = el.tooltip(tip);
        }
        if waits {
            el = el.opacity(0.45);
        }
        let el = el.named(|| format!("tray/{name}"));
        // the guide's OK, or Cancel as the way back; any
        // other action as the command it runs (New Sketch, Exit Sketch:
        // an outline's sketch)
        let target = match name {
            "feature.accept" | "ref_image.accept" => crate::show_me::Target::Ok,
            "feature.cancel" | "ref_image.cancel" => crate::show_me::Target::Cancel,
            _ => crate::show_me::Target::Command(name),
        };
        let el = match state.guide_ringed(&target) {
            Some(ring) => {
                crate::show_me_view::ringed(el, state, &ring, 7., &format!("ring-tray-{name}"))
                    .into_any_element()
            }
            None => el.into_any_element(),
        };
        tray = tray.child(div().when(alone, |b| b.flex_1()).child(el));
    }
    div()
        .flex_none()
        .flex()
        .flex_col()
        .child(tray)
        .children(others)
}

/// Which of what the tray holds at one moment or another is the widest.
fn widest<'a>(acts: &'a [Action], others: &'a [Vec<Action>]) -> &'a [Action] {
    (others.iter().map(Vec::as_slice))
        .chain([acts])
        .max_by(|a, b| tray_width(a).total_cmp(&tray_width(b)))
        .unwrap_or(acts)
}

/// The tray's width, from its actions' labels and keys, the divider
/// after it included.
pub(crate) fn tray_width(acts: &[Action]) -> f32 {
    let k = crate::kit::density_factor();
    acts.iter()
        .map(|a| {
            33.0 * k
                + a.label.len() as f32 * 7.0
                + a.keys
                    .as_ref()
                    .map_or(0.0, |keys| 14.0 + keys.chars().count() as f32 * 6.5)
        })
        .sum::<f32>()
        + 6.0 * k
        + 13.0 * k
}

/// How many of `items` fit in `room` after the tray (`bar_layout::fitting`,
/// at the density set): the rest go under More. `acts` the widest the tray is
/// there ([`widest`]).
pub fn fitting(items: &[Item], acts: &[Action], room: f32) -> usize {
    bar_layout::fitting(items, tray_width(acts), room, &Metrics::current())
}

/// A divider between groups (`Metrics::divider` wide, margins included).
pub(crate) fn divider(t: &cad_theme::Theme) -> gpui::Div {
    div()
        .w(crate::kit::dense(1.))
        .h(crate::kit::dense(28.))
        .flex_none()
        .mx(crate::kit::dense(6.))
        .bg(c(t.ui.border))
}

/// A tab's tools on the grid (`bar_layout::columns`): large buttons,
/// columns of one or two small ones, dividers. Shared by a part's bar and
/// a drawing's; `id` keeps their element ids apart.
pub(crate) fn tool_grid(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: BarTab,
    items: Vec<Item>,
    id: &'static str,
) -> Vec<AnyElement> {
    let t = &state.theme;
    let m = Metrics::current();
    let cols = bar_layout::columns(&items, &m);
    let mut items: Vec<Option<Item>> = items.into_iter().map(Some).collect();
    let mut take = |i: usize| items.get_mut(i).and_then(Option::take);
    let mut out = Vec::with_capacity(cols.len());
    for col in cols {
        match col {
            Column::Divider => out.push(divider(t).into_any_element()),
            Column::Large { item, span } => {
                if let Some(it) = take(item) {
                    out.push(tool_button(
                        state_entity,
                        state,
                        tab,
                        it,
                        (id, item),
                        Some(span),
                    ));
                }
            }
            Column::Small(stack) => {
                let buttons: Vec<AnyElement> = stack
                    .into_iter()
                    .filter_map(|i| {
                        take(i).map(|it| tool_button(state_entity, state, tab, it, (id, i), None))
                    })
                    .collect();
                out.push(
                    div()
                        .flex_none()
                        .w(px(m.cell_w))
                        .h(px(m.height_of(2)))
                        .flex()
                        .flex_col()
                        .gap(px(m.gap))
                        .children(buttons)
                        .into_any_element(),
                );
            }
        }
    }
    out
}

/// One tool: large (`span` columns, icon over label) or small (one cell,
/// icon only, its name and key in the tooltip). Both light while their
/// tool runs, grey out when it cannot, darken while pressed; a
/// right-click opens the size menu; while the bar waits for a pick
/// (`AppState::bar_pick`) a click picks the button instead of running it.
fn tool_button(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: BarTab,
    item: Item,
    id: (&'static str, usize),
    span: Option<usize>,
) -> AnyElement {
    let Item::Button {
        command: cmd,
        icon,
        label,
        active,
        primary,
        disabled,
        note,
        ..
    } = item
    else {
        return div().into_any_element();
    };
    let t = &state.theme;
    let m = Metrics::current();
    let color = if disabled {
        t.ui.text_faint
    } else if active || primary {
        t.ui.accent
    } else {
        t.ui.text
    };
    let title = state
        .commands
        .get(cmd)
        .map(|s| s.title())
        .unwrap_or(label)
        .to_owned();
    // a greyed button says why
    let reason = note.filter(|_| disabled);
    let keys = keys_of(state, cmd);
    let theme = t.clone();
    let el = div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .text_color(c(color));
    let el = match span {
        Some(span) => el
            .w(px(m.width_of(span)))
            .h(px(m.height_of(2)))
            .flex_col()
            .gap(crate::kit::dense(3.))
            .rounded(crate::kit::radius(7.))
            .child(ic(icon, 20., color))
            .child(
                div()
                    .text_size(px(bar_layout::LABEL_SIZE))
                    .line_height(px(12.))
                    .grows_to_text()
                    .child(label),
            ),
        None => el
            .w(px(m.cell_w))
            .h(px(m.cell_h))
            .rounded(crate::kit::radius(5.))
            .child(ic(icon, 16., color)),
    };
    let mut el = el.tooltip(move |_, cx| {
        Tooltip::why(title.clone(), keys.clone(), reason.clone(), &theme, cx)
    });
    let picking = state.bar_pick.is_some();
    if disabled && !picking {
        el = el.opacity(0.55);
    } else {
        let st = state_entity.clone();
        el = el
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.bar_click(tab, cmd);
                    cx.notify();
                })
            })
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .active(|s| s.bg(c(t.ui.bg_selected)));
        if disabled {
            el = el.opacity(0.55);
        }
    }
    if active {
        el = el.bg(c(t.ui.accent_bg));
    } else if state.bar_menu_button() == Some((tab, cmd)) {
        // the button its open menu is for
        el = el.bg(c(t.ui.bg_hover));
    }
    if picking {
        // each button says it can be picked
        el = el.border_1().border_color(c(t.ui.border_focus));
    }
    let menu = state_entity.clone();
    let el = el
        .on_mouse_down(gpui::MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            menu.update(cx, |s, cx| {
                s.open_bar_menu(tab, cmd, at);
                cx.notify();
            })
        })
        // the bar's own `bar/<command>`, elsewhere its grid's (harness)
        .named(|| match id.0 {
            "cmd" => format!("bar/{cmd}"),
            grid => format!("{grid}/{cmd}"),
        });
    // the guide's next click: a small button has no label,
    // so the ring says its name under it
    match state.guide_ringed(&crate::show_me::Target::Command(cmd)) {
        Some(mut ring) => {
            if span.is_none() {
                let name = state.commands.get(cmd).map_or(label, |s| s.title());
                ring.words = Some((name.to_owned(), crate::show_me::Side::Below));
            }
            let radius = if span.is_some() { 7. } else { 5. };
            crate::show_me_view::ringed(el, state, &ring, radius, &format!("ring-{cmd}"))
                .into_any_element()
        }
        None => el.into_any_element(),
    }
}

/// The bar's tab the guide's tool is on, and the ring for it, where the
/// tab showing does not offer it.
pub(crate) fn guide_tab(state: &AppState) -> Option<(BarTab, crate::show_me::Ring)> {
    let (crate::show_me::Target::Command(cmd), ring) = state.guide_target()? else {
        return None;
    };
    // in a sketch its tools are in its docks; the tray's actions show on
    // every tab
    if cmd.starts_with("sketch.") && state.active().is_some_and(|d| d.session().is_some()) {
        return None;
    }
    if actions(state).iter().any(|a| a.command == cmd) {
        return None;
    }
    let offers = |tab: BarTab| {
        offered_all(state, tab)
            .iter()
            .any(|(i, shown)| *shown && i.command() == Some(cmd))
    };
    if state.bar_tab().is_some_and(offers) {
        return None;
    }
    let tab = state.bar_row_tabs().into_iter().find(|tab| offers(*tab))?;
    Some((tab, ring))
}

/// Whether More's list is open: a part's pane keeps it, a drawing's
/// drop-down (one at a time, as its other lists).
fn more_open(state: &AppState) -> bool {
    match state.drawing() {
        Some(e) => e.dropdown.as_deref() == Some("cmd-more"),
        None => state.active().is_some_and(|d| d.pane.more_open),
    }
}

/// Opens or closes More's list (`None` toggles it).
pub(crate) fn set_more_open(s: &mut AppState, to: Option<bool>) {
    let open = to.unwrap_or(!more_open(s));
    if let Some(e) = s.drawing_mut() {
        e.dropdown_keyed = false;
        if open {
            e.dropdown = Some("cmd-more".into());
        } else if e.dropdown.as_deref() == Some("cmd-more") {
            e.dropdown = None;
        }
    } else if let Some(d) = s.active_mut() {
        d.pane.more_open = open;
    }
}

/// More: the tools that did not fit, in a list under it.
fn more_button(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: BarTab,
    more: Vec<Item>,
) -> gpui::AnyElement {
    let t = &state.theme;
    let open = more_open(state);
    // the guide's tool is under More: More first, then its
    // row
    let guided = |cmd: &'static str| state.guide_ringed(&crate::show_me::Target::Command(cmd));
    let more_ring = more
        .iter()
        .filter_map(Item::command)
        .find_map(guided)
        .filter(|_| !open);
    // a command: `{"open": bool}`, or the other way
    let set_open = |st: &Entity<AppState>, cx: &mut App, to: Option<bool>| {
        st.update(cx, |s, cx| {
            let args = match to {
                Some(open) => serde_json::json!({ "open": open }),
                None => Value::Null,
            };
            s.run("command_bar.more", args);
            cx.notify();
        })
    };
    let st = state_entity.clone();
    let mut btn = div()
        .id("cmd-more")
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(crate::kit::dense(3.))
        .min_w(crate::kit::dense(50.))
        .h(crate::kit::dense(48.))
        .px(crate::kit::dense(5.))
        .flex_none()
        .rounded(crate::kit::radius(7.))
        .text_color(c(t.ui.text))
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic("chevron-down", 16., t.ui.text_muted))
        .child(
            div()
                .text_size(px(10.5))
                .line_height(px(12.))
                .grows_to_text()
                .child(words::count_more(&more.len()).to_string()),
        )
        .on_click(move |_, _, cx| set_open(&st, cx, None));
    if open {
        btn = btn.bg(c(t.ui.bg_hover));
    }
    let btn = btn.named(|| "bar/more".into());
    let mut wrap = div().relative().flex_none().child(match more_ring {
        Some(ring) => {
            crate::show_me_view::ringed(btn, state, &ring, 7., "ring-more").into_any_element()
        }
        None => btn.into_any_element(),
    });
    if open {
        // a click anywhere but the list closes it
        let away = state_entity.clone();
        let backdrop = gpui::anchored()
            .position(gpui::point(px(0.), px(0.)))
            .child(
                div()
                    .id("cmd-more-away")
                    .w(px(20000.))
                    .h(px(20000.))
                    .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        set_open(&away, cx, Some(false));
                    })
                    .region(|| "more/away".into()),
            );
        let (list, scroll) = crate::controls::scroll_y("cmd-more-list");
        let mut list = list
            .min_w(px(180.))
            .max_h(crate::kit::dense(360.))
            .p(crate::kit::dense(4.))
            .flex()
            .flex_col()
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.border))
            .shadow(crate::kit::float_shadow(t, 6., 18.))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (i, item) in more.into_iter().enumerate() {
            let Item::Button {
                command: id,
                icon,
                label,
                active,
                disabled,
                note,
                ..
            } = item
            else {
                continue;
            };
            let st = state_entity.clone();
            let mut row = div()
                .id(("cmd-more-item", i))
                .flex_none()
                .h(crate::kit::dense(28.))
                .px(crate::kit::dense(8.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .rounded(crate::kit::radius(6.))
                .text_size(px(12.5))
                .text_color(c(if disabled { t.ui.text_faint } else { t.ui.text }))
                .child(ic(
                    icon,
                    15.,
                    if active { t.ui.accent } else { t.ui.text_muted },
                ))
                .child(div().flex_1().child(label))
                .children(active.then(|| ic("check", 13., t.ui.accent)));
            if disabled && let Some(reason) = note {
                let theme = t.clone();
                let title = state
                    .commands
                    .get(id)
                    .map(|s| s.title())
                    .unwrap_or(label)
                    .to_owned();
                row = row.tooltip(move |_, cx| {
                    Tooltip::why(title.clone(), None, Some(reason.to_owned()), &theme, cx)
                });
            }
            if disabled && state.bar_pick.is_none() {
                row = row.opacity(0.55);
            } else {
                row = row
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .on_click(move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run("command_bar.more", serde_json::json!({ "open": false }));
                            s.bar_click(tab, id);
                            cx.notify();
                        })
                    });
            }
            // its size, as on the bar: a tool sent here can come back
            let menu = state_entity.clone();
            row = row.on_mouse_down(gpui::MouseButton::Right, move |ev, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                menu.update(cx, |s, cx| {
                    s.run("command_bar.more", serde_json::json!({ "open": false }));
                    s.open_bar_menu(tab, id, at);
                    cx.notify();
                })
            });
            let row = row.named(|| format!("more/{id}"));
            list = list.child(match guided(id) {
                Some(ring) => {
                    crate::show_me_view::ringed(row, state, &ring, 6., &format!("ring-more-{id}"))
                        .w_full()
                        .into_any_element()
                }
                None => row.into_any_element(),
            });
        }
        let placed = div().absolute().top(crate::kit::dense(50.)).left_0().child(
            gpui::anchored()
                .snap_to_window_with_margin(gpui::Edges::all(px(8.)))
                .child(crate::controls::with_thumb(list, scroll, false, t)),
        );
        wrap = wrap
            .child(gpui::deferred(backdrop).priority(3))
            .child(gpui::deferred(placed).priority(4));
    }
    wrap.into_any_element()
}

pub fn render(state_entity: &Entity<AppState>, state: &AppState, width: f32) -> impl IntoElement {
    let t = &state.theme;
    // customising: the groups framed, Cancel and OK at the end
    if state.customising_bar() && state.bar_tab().is_some() {
        return bar_island(
            state_entity,
            state,
            crate::bar_custom_views::tools_row(state_entity, state, width),
        );
    }
    let groups = grouped(state);
    // headings under their groups make the bar taller
    let headings = groups.iter().any(|g| g.heading.is_some());
    let mut row = div()
        .h(crate::kit::dense(if headings { 72. } else { 58. }))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(Metrics::current().gap))
        .px(crate::kit::dense(10.))
        .overflow_hidden();
    // a drawing's tray and tools: one bar, tray left
    let mut acts = match state.drawing() {
        Some(_) => crate::drawing_panels::bar_actions(state),
        None => actions(state),
    };
    // what starts something in a version that cannot be changed here
    let ro = state.read_only();
    for a in &mut acts {
        if let Some(why) = ro.refuses(a.command) {
            a.why = Some(why.to_string());
        }
    }
    let others = tray_others(state, &acts);
    let mut items = flatten(groups.clone());
    // before the view has a size (the first frame), everything shows
    let keep = if width > 1.0 {
        fitting(&items, widest(&acts, &others), width - 20.0)
    } else {
        items.len()
    };
    let more: Vec<Item> = items
        .split_off(keep)
        .into_iter()
        .filter(|i| *i != Item::Separator)
        .collect();
    if !acts.is_empty() {
        row = row.child(tray(state_entity, state, acts, &others));
        if !items.is_empty() {
            row = row.child(divider(t));
        }
    }
    if let Some(tab) = state.bar_tab() {
        if headings {
            row = row.children(grouped_grid(state_entity, state, tab, groups, keep));
        } else {
            row = row.children(tool_grid(state_entity, state, tab, items, "cmd"));
        }
        if !more.is_empty() {
            row = row.child(more_button(state_entity, state, tab, more));
        }
    }

    bar_island(state_entity, state, row)
}

/// The bar's island: its tabs over `row`. A drop on it while customising
/// lands where the drag last planned (`command_bar.drop`).
fn bar_island(
    state_entity: &Entity<AppState>,
    state: &AppState,
    row: gpui::Div,
) -> impl IntoElement {
    let t = &state.theme;
    let drop = state_entity.clone();
    div()
        .id("command-bar")
        .flex_none()
        .flex()
        .flex_col()
        .bg(c(t.ui.bg_surface))
        .rounded(crate::kit::radius(10.))
        .overflow_hidden()
        .on_drop::<crate::bar_custom_views::BarCarried>(move |_, _, cx| {
            drop.update(cx, |s, cx| {
                s.run("command_bar.drop", Value::Null);
                cx.notify();
            })
        })
        .child(tabs(state_entity, state))
        .child(row)
        .region(|| "command-bar".into())
}

/// How far a group's heading may reach past its buttons on each side, into the
/// space before the divider.
const HEADING_OVER: f32 = 7.;

/// The tools in their groups with each group's heading under it (empty
/// where it has none), the first `keep` buttons of them (the rest are
/// More's), dividers between groups.
fn grouped_grid(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: BarTab,
    groups: Vec<BarGroup>,
    keep: usize,
) -> Vec<AnyElement> {
    let t = &state.theme;
    let m = Metrics::current();
    let mut out = Vec::new();
    // counted as the flattened items are: a divider between groups
    let mut at = 0;
    for (gi, g) in groups.into_iter().enumerate() {
        if g.items.is_empty() {
            continue;
        }
        if !out.is_empty() {
            at += 1;
            if at > keep {
                break;
            }
            out.push(divider(t).into_any_element());
        }
        let take = keep.saturating_sub(at).min(g.items.len());
        if take == 0 {
            break;
        }
        at += g.items.len();
        let items: Vec<Item> = g.items.into_iter().take(take).collect();
        // the heading under the buttons, as wide as they are and the space
        // beside them at most (French's Fichier under one button): a long
        // one ends in … rather than widening its group
        out.push(
            div()
                .id(("bar-group", gi))
                .relative()
                .flex_none()
                .pb(px(14.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(m.gap))
                        .children(tool_grid(state_entity, state, tab, items, "cmd")),
                )
                .children(g.heading.map(|h| {
                    div()
                        .absolute()
                        .left(px(-HEADING_OVER))
                        .right(px(-HEADING_OVER))
                        .bottom_0()
                        .h(px(13.))
                        .flex()
                        .justify_center()
                        .text_size(px(10.))
                        .line_height(px(13.))
                        .text_color(c(t.ui.text_muted))
                        .child(div().min_w_0().truncate().child(h))
                }))
                .into_any_element(),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar() -> Vec<Item> {
        vec![
            button("feature.extrude", "extrude", "Extrude"),
            button("feature.cut", "cut", "Cut"),
            Item::Separator,
            button("feature.fillet", "fillet", "Fillet"),
            button("feature.loft", "loft", "Loft"),
            Item::Separator,
            button("feature.plane", "plane", "Plane"),
            button("edit.rebuild", "rebuild", "Rebuild"),
        ]
    }

    #[test]
    fn what_does_not_fit_goes_under_more() {
        // The bar clipped its last tools with both panes open
        let items = bar();
        assert_eq!(fitting(&items, &[], 2000.0), items.len(), "room for all");
        let some = fitting(&items, &[], 300.0);
        assert!(some > 0 && some < items.len(), "{some}");
        // a group's divider does not stay at the end without its group
        assert_ne!(items[some - 1], Item::Separator);
        assert!(fitting(&items, &[], 300.0) <= fitting(&items, &[], 400.0));
        assert_eq!(fitting(&items, &[], 10.0), 0);
    }
}
