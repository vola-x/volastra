//! Customising the command bar. No GPUI: what the user made of the bar,
//! how a tab's groups sit while it is customised, and where a drag
//! would land.
//!
//! **What is kept** ([`BarArrangement`]): Volastra's tabs as the user
//! arranged them (by tab id, as `bar_layout::Sizes` is), each a list of
//! groups of buttons with an optional heading; the user's own tabs, each
//! belonging to a row (the tabs a part, an assembly, a drawing or a sheet
//! template shows); each row's tab order and its hidden tabs; tabs renamed.
//! It lives in the layout showing (`docks::Layout::bar`), so Save Layout
//! As… keeps it with the docks and Reset resets both. A tab nobody
//! arranged is as `bar_layout::layout` gives it, the sizes picked before
//! customising existed included.
//!
//! **While customising** each group is framed, its heading in a strip under
//! it ([`geom`]). Every change is one edit of a tab's [`TabLayout`],
//! [`apply`]: a button placed, taken off, a divider moved, a group moved.
//! A drag shows where it would land by drawing the tab as [`apply`] would
//! leave it ([`plan`]): the target picked is the one whose result puts the
//! dragged thing nearest the pointer, so what the user sees is what a
//! release does.

use crate::bar_layout::{BarTab, Column, Entry, Item, Metrics, Size, columns};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A button on a tab the user arranged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Button {
    pub command: String,
    #[serde(default)]
    pub size: Size,
}

/// Buttons between two dividers, with the name the user gave them.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    pub buttons: Vec<Button>,
}

/// One tab as the user arranged it.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TabLayout {
    pub groups: Vec<Group>,
    /// Volastra's commands taken off this tab: a later release does not put
    /// them back at its end.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub removed: BTreeSet<String>,
}

/// The tabs one kind of document shows: a part's, an assembly's, a
/// drawing's, a sheet template's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Row {
    Part,
    Assembly,
    Drawing,
    Template,
    /// An algorithmic part's.
    Algo,
}

impl Row {
    /// Volastra's tabs in this row, in its order; which of them show now
    /// is the app's business (sheet metal, Freeform).
    pub fn stock(self) -> &'static [BarTab] {
        use BarTab::*;
        match self {
            Row::Part => &[Solids, Surfaces, SheetMetal, Sketch, View, Evaluate],
            Row::Assembly => &[Assembly, View, AssemblyEvaluate],
            Row::Drawing => &[DrawingViews, DrawingAnnotate, DrawingSheet, DrawingView],
            Row::Template => &[TemplateAnnotate, TemplateSheet, DrawingView],
            Row::Algo => &[Script, View, Evaluate],
        }
    }
}

/// A tab of the user's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnTab {
    /// Its number: `BarTab::Own(id)`, never reused while the tab is there.
    pub id: u16,
    pub name: String,
    pub row: Row,
    #[serde(default)]
    pub layout: TabLayout,
}

/// What the user made of the command bar.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BarArrangement {
    /// Volastra's tabs as arranged, by tab id; one missing is as Volastra
    /// lays it out.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub tabs: BTreeMap<String, TabLayout>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub own: Vec<OwnTab>,
    /// Each row's tabs in the user's order, by id; none: Volastra's.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub order: BTreeMap<Row, Vec<String>>,
    /// Volastra's tabs hidden, per row.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub hidden: BTreeMap<Row, BTreeSet<String>>,
    /// Volastra's tabs renamed, by id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, String>,
}

impl BarArrangement {
    pub fn is_empty(&self) -> bool {
        *self == BarArrangement::default()
    }

    pub fn own_tab(&self, id: u16) -> Option<&OwnTab> {
        self.own.iter().find(|t| t.id == id)
    }

    pub fn own_tab_mut(&mut self, id: u16) -> Option<&mut OwnTab> {
        self.own.iter_mut().find(|t| t.id == id)
    }

    /// The number a new tab of the user's takes.
    pub fn next_own(&self) -> u16 {
        self.own.iter().map(|t| t.id + 1).max().unwrap_or(1)
    }

    pub fn is_hidden(&self, row: Row, tab: BarTab) -> bool {
        self.hidden
            .get(&row)
            .is_some_and(|h| h.contains(&*tab.id()))
    }

    /// The tab's name as the row shows it: the user's for one renamed or
    /// one of their own.
    pub fn name(&self, tab: BarTab) -> String {
        match tab {
            BarTab::Own(id) => self.own_tab(id).map(|t| t.name.clone()).unwrap_or_default(),
            t => self
                .names
                .get(&*t.id())
                .cloned()
                .unwrap_or_else(|| t.name().to_owned()),
        }
    }

    /// The row's tabs in order: `available` (Volastra's that show now, in
    /// its order) and the user's own, as the user ordered them. One the
    /// order does not name (new in a release, or the row's own just made)
    /// goes after the one before it in Volastra's order, or first.
    pub fn row_tabs(&self, row: Row, available: &[BarTab]) -> Vec<BarTab> {
        let mut all: Vec<BarTab> = available.to_vec();
        all.extend(
            self.own
                .iter()
                .filter(|t| t.row == row)
                .map(|t| BarTab::Own(t.id)),
        );
        let Some(order) = self.order.get(&row) else {
            return all;
        };
        let mut out: Vec<BarTab> = order
            .iter()
            .filter_map(|id| all.iter().copied().find(|t| *t.id() == **id))
            .collect();
        for (i, t) in all.iter().enumerate() {
            if out.contains(t) {
                continue;
            }
            let at = all[..i]
                .iter()
                .rev()
                .find_map(|p| out.iter().position(|o| o == p))
                .map_or(0, |p| p + 1);
            out.insert(at, *t);
        }
        out
    }

    /// The row's tabs that show: [`Self::row_tabs`] without the hidden.
    pub fn shown_tabs(&self, row: Row, available: &[BarTab]) -> Vec<BarTab> {
        self.row_tabs(row, available)
            .into_iter()
            .filter(|t| !self.is_hidden(row, *t))
            .collect()
    }
}

impl TabLayout {
    /// From `bar_layout`'s entries: Volastra's layout with its headings,
    /// the sizes picked laid over it.
    pub fn from_entries(entries: &[Entry]) -> TabLayout {
        let mut groups = vec![Group::default()];
        for e in entries {
            match e {
                Entry::Separator => groups.push(Group::default()),
                Entry::Heading(h) => {
                    groups.last_mut().expect("one group at least").heading = Some((*h).to_owned())
                }
                Entry::Button { command, size } => groups
                    .last_mut()
                    .expect("one group at least")
                    .buttons
                    .push(Button {
                        command: (*command).to_owned(),
                        size: *size,
                    }),
            }
        }
        let mut l = TabLayout {
            groups,
            removed: BTreeSet::new(),
        };
        l.normalise();
        l
    }

    /// Where `command` is: its group and place in it.
    pub fn find(&self, command: &str) -> Option<(usize, usize)> {
        self.groups.iter().enumerate().find_map(|(g, gr)| {
            gr.buttons
                .iter()
                .position(|b| b.command == command)
                .map(|i| (g, i))
        })
    }

    pub fn has(&self, command: &str) -> bool {
        self.find(command).is_some()
    }

    pub fn size_of(&self, command: &str) -> Option<Size> {
        self.find(command)
            .map(|(g, i)| self.groups[g].buttons[i].size)
    }

    /// Takes `command` off, leaving its group in place even when empty.
    fn take(&mut self, command: &str) -> Option<Button> {
        let (g, i) = self.find(command)?;
        Some(self.groups[g].buttons.remove(i))
    }

    /// No empty group, and a heading left empty is no heading.
    pub fn normalise(&mut self) {
        self.groups.retain(|g| !g.buttons.is_empty());
        for g in &mut self.groups {
            if g.heading.as_deref().is_some_and(|h| h.trim().is_empty()) {
                g.heading = None;
            }
        }
    }

    /// Groups `after` and `after + 1` as one, the first one's heading kept.
    fn join(&mut self, after: usize) {
        if after + 1 >= self.groups.len() {
            return;
        }
        let next = self.groups.remove(after + 1);
        let g = &mut self.groups[after];
        g.buttons.extend(next.buttons);
        if g.heading.is_none() {
            g.heading = next.heading;
        }
    }

    /// Group `group` in two before its `index`th button; the heading stays
    /// with the first.
    fn split(&mut self, group: usize, index: usize) {
        let Some(g) = self.groups.get_mut(group) else {
            return;
        };
        if index == 0 || index >= g.buttons.len() {
            return;
        }
        let rest = g.buttons.split_off(index);
        self.groups.insert(
            group + 1,
            Group {
                heading: None,
                buttons: rest,
            },
        );
    }

    /// Every command on the tab.
    pub fn commands(&self) -> impl Iterator<Item = &str> {
        self.groups
            .iter()
            .flat_map(|g| g.buttons.iter().map(|b| b.command.as_str()))
    }
}

// ------------------------------------------------------------- edits

/// What a drag carries.
#[derive(Clone, Debug, PartialEq)]
pub enum Carried {
    /// A button off a tab (`from`), or a command from the list (`from`
    /// none).
    Button {
        command: String,
        size: Size,
        from: Option<BarTab>,
    },
    /// The handle between groups `after` and `after + 1`.
    Handle { after: usize },
    /// Divider, from the list.
    Divider,
    /// A group, by its heading.
    Heading { group: usize },
    /// A tab along the row.
    Tab(BarTab),
}

/// Where a release lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Into group `group` before its `index`th button, counted with the
    /// carried button already off the tab.
    Insert { group: usize, index: usize },
    /// A group of its own before group `at` (counted as `Insert`'s).
    NewGroup { at: usize },
    /// Group `group` split before its `index`th button (a handle's counted
    /// with its two groups joined).
    Split { group: usize, index: usize },
    /// The two groups a handle divides joined: it went off the bar.
    Join,
    /// The group moved before group `to`, counted without it.
    MoveGroup { to: usize },
    /// Taken off the tab: it went off the bar.
    Remove,
    /// To the end of another tab, released on its name.
    OnTab(BarTab),
    /// Before the `index`th tab of the row (a tab dragged).
    TabAt(usize),
}

/// The tab as `t` would leave it with `c` dropped. `None` when `c` cannot
/// go there (the tab is left as it was).
pub fn apply(l: &TabLayout, c: &Carried, t: Target) -> Option<TabLayout> {
    let mut l = l.clone();
    match (c, t) {
        (Carried::Button { command, size, .. }, Target::Insert { group, index }) => {
            let b = taken(&mut l, command, *size);
            let g = l.groups.get_mut(group)?;
            g.buttons.insert(index.min(g.buttons.len()), b);
            l.removed.remove(command);
        }
        (Carried::Button { command, size, .. }, Target::NewGroup { at }) => {
            let b = taken(&mut l, command, *size);
            let at = at.min(l.groups.len());
            l.groups.insert(
                at,
                Group {
                    heading: None,
                    buttons: vec![b],
                },
            );
            l.removed.remove(command);
        }
        (Carried::Button { command, .. }, Target::Remove) => {
            l.take(command)?;
            l.normalise();
        }
        (Carried::Handle { after }, Target::Split { group, index }) => {
            l.join(*after);
            l.split(group, index);
        }
        (Carried::Handle { after }, Target::Join) => l.join(*after),
        (Carried::Divider, Target::Split { group, index }) => l.split(group, index),
        (Carried::Heading { group }, Target::MoveGroup { to }) => {
            if *group >= l.groups.len() {
                return None;
            }
            let g = l.groups.remove(*group);
            let to = to.min(l.groups.len());
            l.groups.insert(to, g);
        }
        _ => return None,
    }
    l.normalise();
    Some(l)
}

/// `command` taken off `l` (its emptied group dropped), or a new button.
fn taken(l: &mut TabLayout, command: &str, size: Size) -> Button {
    let b = l.take(command).unwrap_or(Button {
        command: command.to_owned(),
        size,
    });
    l.normalise();
    b
}

/// The tab `c` is laid out against while it is carried: a button already
/// on it taken off, a handle's two groups joined.
pub fn base(l: &TabLayout, c: &Carried) -> TabLayout {
    let mut l = l.clone();
    match c {
        Carried::Button { command, .. } => {
            l.take(command);
            l.normalise();
        }
        Carried::Handle { after } => l.join(*after),
        _ => {}
    }
    l
}

/// Every place `c` could land on the tab.
pub fn targets(l: &TabLayout, c: &Carried) -> Vec<Target> {
    let b = base(l, c);
    let mut out = Vec::new();
    match c {
        Carried::Button { .. } => {
            for (g, gr) in b.groups.iter().enumerate() {
                for index in 0..=gr.buttons.len() {
                    out.push(Target::Insert { group: g, index });
                }
            }
        }
        Carried::Handle { .. } | Carried::Divider => {
            for (g, gr) in b.groups.iter().enumerate() {
                for index in 1..gr.buttons.len() {
                    out.push(Target::Split { group: g, index });
                }
            }
        }
        Carried::Heading { group } => {
            for to in 0..b.groups.len() {
                if to != *group {
                    out.push(Target::MoveGroup { to });
                }
            }
        }
        Carried::Tab(_) => {}
    }
    out
}

// ------------------------------------------------------------- geometry

/// A button placed on the customised bar, in the tools' own pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub group: usize,
    pub index: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Placed {
    fn centre(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// A group's frame: its buttons and the heading strip under them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub group: usize,
    pub x: f32,
    pub w: f32,
}

/// The handle between groups `after` and `after + 1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gap {
    pub after: usize,
    pub x: f32,
    pub w: f32,
}

/// The customised bar's measures, from the grid's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frames {
    /// Inside a frame, round its buttons.
    pub pad: f32,
    /// Between two frames: the handle.
    pub gap: f32,
    /// The heading strip under a group's buttons.
    pub strip: f32,
    /// A frame's height, its strip included.
    pub height: f32,
}

impl Frames {
    pub fn of(m: &Metrics) -> Frames {
        let k = m.cell_h / 24.0;
        let pad = (4.0 * k).round();
        let strip = (16.0 * k).round();
        Frames {
            pad,
            gap: (11.0 * k).round(),
            strip,
            height: pad + m.height_of(2) + 1.0 + strip,
        }
    }

    /// The strip's top, in a frame.
    pub fn strip_y(&self, m: &Metrics) -> f32 {
        self.pad + m.height_of(2) + 1.0
    }
}

/// The customised bar laid out.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Geom {
    pub buttons: Vec<Placed>,
    pub frames: Vec<Frame>,
    pub gaps: Vec<Gap>,
    pub width: f32,
}

impl Geom {
    pub fn placed(&self, group: usize, index: usize) -> Option<&Placed> {
        self.buttons
            .iter()
            .find(|p| p.group == group && p.index == index)
    }
}

/// Each group framed, side by side, the handles between them; `groups`
/// holds each group's buttons as the bar draws them (a label and a size).
pub fn geom(groups: &[Vec<Item>], m: &Metrics) -> Geom {
    let f = Frames::of(m);
    let mut out = Geom::default();
    let mut x = 0.0;
    for (g, items) in groups.iter().enumerate() {
        if g > 0 {
            out.gaps.push(Gap {
                after: g - 1,
                x,
                w: f.gap,
            });
            x += f.gap;
        }
        let fx = x;
        x += f.pad;
        let mut any = false;
        for col in columns(items, m) {
            match col {
                Column::Large { item, span } => {
                    let w = m.width_of(span);
                    out.buttons.push(Placed {
                        group: g,
                        index: item,
                        x,
                        y: f.pad,
                        w,
                        h: m.height_of(2),
                    });
                    x += w + m.gap;
                    any = true;
                }
                Column::Small(stack) => {
                    for (r, item) in stack.into_iter().enumerate() {
                        out.buttons.push(Placed {
                            group: g,
                            index: item,
                            x,
                            y: f.pad + r as f32 * (m.cell_h + m.gap),
                            w: m.cell_w,
                            h: m.cell_h,
                        });
                    }
                    x += m.cell_w + m.gap;
                    any = true;
                }
                Column::Divider => {}
            }
        }
        if any {
            x -= m.gap;
        } else {
            x += m.cell_w;
        }
        x += f.pad;
        out.frames.push(Frame {
            group: g,
            x: fx,
            w: x - fx,
        });
    }
    out.width = x;
    out
}

// ------------------------------------------------------------- planning

/// Where the carried thing would land with the pointer at `(x, y)` in the
/// tools' pixels, `shown` being the geometry drawn now (of the tab as the
/// target last planned leaves it). `items` gives a laid-out tab's buttons
/// as the bar draws them. `None`: nowhere on the tools.
pub fn plan(
    l: &TabLayout,
    c: &Carried,
    at: (f32, f32),
    shown: &Geom,
    shown_target: Option<Target>,
    items: &dyn Fn(&TabLayout) -> Vec<Vec<Item>>,
    m: &Metrics,
) -> Option<Target> {
    let b = base(l, c);
    let (x, y) = at;
    // a button over a handle, or past either end, starts a group of its own
    if let Carried::Button { command, .. } = c {
        if b.groups.is_empty() {
            return Some(Target::NewGroup { at: 0 });
        }
        // drawn as it is (no target yet), the tab still has the group the
        // button is alone in, which `base` has dropped
        let dropped = match shown_target {
            None => l
                .find(command)
                .filter(|(g, _)| l.groups[*g].buttons.len() == 1)
                .map(|(g, _)| g),
            _ => None,
        };
        if let Some(at) = new_group_at(shown, shown_target, dropped, x) {
            return Some(Target::NewGroup { at });
        }
    }
    let mut best: Option<(f32, Target)> = None;
    for t in targets(l, c) {
        let Some(after) = apply(l, c, t) else {
            continue;
        };
        let g = geom(&items(&after), m);
        let d = match (c, t) {
            (Carried::Button { command, .. }, _) => {
                let Some((gi, i)) = after.find(command) else {
                    continue;
                };
                let Some(p) = g.placed(gi, i) else {
                    continue;
                };
                let (cx, cy) = p.centre();
                (x - cx).powi(2) + ((y - cy) * 1.5).powi(2)
            }
            (_, Target::Split { group, .. }) => {
                let Some(gap) = g.gaps.get(group) else {
                    continue;
                };
                (x - (gap.x + gap.w / 2.0)).abs()
            }
            (Carried::Heading { .. }, Target::MoveGroup { to }) => {
                let Some(f) = g.frames.get(to) else {
                    continue;
                };
                (x - (f.x + f.w / 2.0)).abs()
            }
            _ => continue,
        };
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, t));
        }
    }
    best.map(|(_, t)| t)
}

/// The group a button starts with the pointer at `x`: over a handle drawn
/// now, or past the first or last frame. Counted against [`base`].
fn new_group_at(
    shown: &Geom,
    shown_target: Option<Target>,
    dropped: Option<usize>,
    x: f32,
) -> Option<usize> {
    let n_shown = shown.frames.len();
    if n_shown == 0 {
        return Some(0);
    }
    // the shown groups against the base's: a group of its own made by the
    // target shown is not one of the base's, nor is the one the carried
    // button was alone in (the group before it stands for it)
    let own = match shown_target {
        Some(Target::NewGroup { at }) => Some(at),
        _ => None,
    };
    let base_index = |shown_g: usize| -> isize {
        let g = shown_g as isize;
        match (own, dropped) {
            (Some(at), _) if shown_g > at => g - 1,
            (_, Some(d)) if shown_g >= d => g - 1,
            _ => g,
        }
    };
    let after = |shown_g: usize| (base_index(shown_g) + 1).max(0) as usize;
    let first = shown.frames[0];
    if x < first.x + 3.0 {
        return Some(0);
    }
    let last = shown.frames[n_shown - 1];
    if x > last.x + last.w - 3.0 {
        return Some(after(n_shown - 1));
    }
    for gap in &shown.gaps {
        if x >= gap.x - 2.0 && x <= gap.x + gap.w + 2.0 {
            // either side of the group a release would make keeps it
            if let Some(at) = own
                && (gap.after == at || gap.after + 1 == at)
            {
                return Some(at);
            }
            return Some(after(gap.after));
        }
    }
    None
}

// ------------------------------------------------------------- the session

/// What a drag is doing now.
#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    pub carried: Carried,
    /// Where a release would land; none: nowhere (it goes back).
    pub target: Option<Target>,
    /// ⌥ held: a button released on another tab is copied there.
    pub copy: bool,
    /// The tab whose name the pointer is over, since when (a hold opens
    /// it).
    pub over_tab: Option<(BarTab, std::time::Instant)>,
    /// Esc pressed mid-drag: the release puts nothing anywhere.
    pub cancelled: bool,
}

/// A question asked before something is undone for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Reset(BarTab),
    Delete(BarTab),
}

/// What is typed while customising.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming {
    /// A group's heading.
    Heading(BarTab, usize),
    /// A tab's name.
    Tab(BarTab),
    /// The Commands list's search.
    Search,
}

/// Customise Command Bar…, while it is open.
#[derive(Clone, Debug, Default)]
pub struct Session {
    /// The arrangement as customising started: Cancel puts it back, in the
    /// layout it was customised in.
    pub before: BarArrangement,
    pub layout: Option<String>,
    /// The sizes Settings held as customising began (a Reset clears a
    /// tab's): Cancel puts them back too.
    pub sizes: crate::bar_layout::Sizes,
    /// The window customising runs in: the others draw their bars at rest.
    pub win: Option<crate::windows::WinId>,
    pub drag: Option<Drag>,
    pub naming: Option<(Naming, crate::text_field::TextField)>,
    /// The Commands list's search, kept while another field is typed in.
    pub search: String,
    /// The category the list shows (a tab id); none: the tab showing's.
    pub category: Option<String>,
    pub ask: Option<Ask>,
    /// The button the pointer is over: its × and size badge show.
    pub hover: Option<String>,
    /// The tools scrolled sideways, when the tab is wider than the bar.
    pub scroll: f32,
    /// The list's edge being dragged: the pointer's y and the height then.
    pub edge: Option<(f32, f32)>,
    /// Where the field typed in is drawn, window pixels: a press outside it
    /// keeps what was typed.
    pub field_box: std::cell::Cell<Option<[f32; 4]>>,
    /// Where each tab's name is drawn, and the tab row, window pixels: what
    /// a drag is over.
    pub tab_boxes: std::cell::RefCell<Vec<(BarTab, [f32; 4])>>,
    pub row_box: std::cell::Cell<Option<[f32; 4]>>,
}
