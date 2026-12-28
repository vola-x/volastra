//! The pick box (a selection box; every tool's
//! picked inputs): a well holding what is picked into
//! one input, ringed while clicks in the view go into it, a click on it
//! sending them there, Tab's next box saying Tab while empty. Each entry
//! has its × to take it out, and one the last build could not use, or
//! one lost because an earlier feature changed, is lit as such, its
//! reason in its tooltip. Part tools, the Mate panel and Insert
//! Components draw their inputs with it, so all of them look and behave
//! alike.
//!
//! A box shows at most `PICK_ROWS` entries and says how many more there
//! are: a fillet of thousands of edges draws a few rows a frame, not
//! thousands.

use crate::app_state::AppState;
use crate::kit::{Tooltip, c, ic};
use crate::targets::Named as _;
use cad_theme::Theme;
use cad_words::ui::pick_box as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use std::rc::Rc;

/// The most entries a box lists; the rest are counted.
pub const PICK_ROWS: usize = 100;

/// How many of `total` entries a box lists, and how many it only counts.
pub fn shown_rows(total: usize) -> (usize, usize) {
    let shown = total.min(PICK_ROWS);
    (shown, total - shown)
}

pub use crate::picks::Verdict;

/// What a picked thing is, for its name in a box.
#[derive(Clone, Debug, PartialEq)]
pub enum PickWhat {
    /// A whole object, by its name in the tree (a plane, a sketch, a
    /// body, an axis, a feature).
    Named(String),
    /// A face, an edge or a vertex of the model.
    Model(cad_core::ids::ElementKind),
    /// A piece of a sketch: its sketch's name and what it is ("line").
    Sketch(String, &'static str),
}

/// The names of a box's picks, in order: a whole object by its own name;
/// a face, an edge or a vertex by its kind and the order it was picked
/// among them ("Face 2"), never the engine's numbering, which means
/// nothing to the user and moves on a rebuild; a sketch's piece by its
/// sketch and kind, numbered where the box has more than one of them.
pub fn pick_names(whats: &[PickWhat]) -> Vec<String> {
    use std::collections::HashMap;
    let mut sketch_total: HashMap<(&str, &str), usize> = HashMap::new();
    for w in whats {
        if let PickWhat::Sketch(sketch, what) = w {
            *sketch_total.entry((sketch, what)).or_default() += 1;
        }
    }
    let mut model_seen: HashMap<cad_core::ids::ElementKind, usize> = HashMap::new();
    let mut sketch_seen: HashMap<(&str, &str), usize> = HashMap::new();
    whats
        .iter()
        .map(|w| match w {
            PickWhat::Named(name) => name.clone(),
            PickWhat::Model(kind) => {
                let n = model_seen.entry(*kind).or_default();
                *n += 1;
                words::kind_n(&kind_word(*kind), &*n).to_string()
            }
            PickWhat::Sketch(sketch, what) => {
                let n = sketch_seen.entry((sketch, what)).or_default();
                *n += 1;
                if sketch_total[&(sketch.as_str(), *what)] > 1 {
                    words::sketch_what_n(&*n, &sketch, &piece_word(what)).to_string()
                } else {
                    words::sketch_what(&sketch, &piece_word(what)).to_string()
                }
            }
        })
        .collect()
}

/// A face's, an edge's or a vertex's kind as its row names it.
fn kind_word(kind: cad_core::ids::ElementKind) -> &'static str {
    use cad_core::ids::ElementKind as K;
    match kind {
        K::Face => words::FACE.text(),
        K::Edge => words::EDGE.text(),
        K::Vertex => words::VERTEX.text(),
    }
}

/// A sketch's piece (`PickWhat::Sketch`'s key) as its row names it.
fn piece_word(what: &str) -> &'static str {
    match what {
        "point" => words::POINT.text(),
        "line" => words::LINE.text(),
        "region" => words::REGION.text(),
        _ => words::CURVE.text(),
    }
}

/// What `r` is in the part open now.
pub fn pick_what(
    d: &crate::app_state::OpenDocument,
    r: &cad_protocol::methods::feature::ElementRef,
) -> PickWhat {
    let e = &r.element;
    if e.as_str().is_empty() {
        // by the name the tree gives it ("Right Plane", "X Axis", a body)
        let part = d.state.part.as_ref();
        let name = d
            .plane_label(&r.object)
            .map(str::to_owned)
            .or_else(|| part.and_then(|p| p.reference_shown(&r.object)))
            .or_else(|| {
                part.and_then(|p| p.body(&r.object))
                    .map(|b| b.label.clone())
            })
            // a feature (a pattern standing for every body it made) as its row in the tree says it
            .or_else(|| {
                part.and_then(|p| p.features.iter().find(|f| f.name == r.object))
                    .map(|f| f.label.clone())
            })
            .unwrap_or_else(|| d.label_of(&r.object));
        return PickWhat::Named(name);
    }
    if d.is_sketch(&r.object) {
        let sketch = d.label_of(&r.object);
        if cad_protocol::sketch::GeoRef::of_element(e).is_some() {
            return PickWhat::Sketch(sketch, "point");
        }
        let line = e
            .as_str()
            .strip_prefix("Geo")
            .and_then(|n| n.parse::<i32>().ok())
            .and_then(|id| {
                let (state, _) = d.sketches.get(&r.object)?;
                state.geometry.iter().find(|g| g.id.0 == id)
            })
            .is_some_and(|g| {
                matches!(g.geometry, cad_protocol::sketch::Geometry::Line { .. })
                    // curves joined together are one curve
                    && !(d.free_curves() == Some(&r.object) && d.curve_joined(g.id))
            });
        let what = match line {
            // one its sketch lost too ("LostRegion1")
            _ if e.as_str().trim_start_matches("Lost").starts_with("Region") => "region",
            true => "line",
            false => "curve",
        };
        return PickWhat::Sketch(sketch, what);
    }
    match e.kind().or_else(|| lost_kind(e)) {
        Some(kind) => PickWhat::Model(kind),
        None => PickWhat::Named(d.label_of(&r.object)),
    }
}

/// What an element the part no longer has was, by the name it has while lost
/// (the engine's, "LostFace1f2e"; a fillet's, "LostEdge1"): counted among those
/// of its kind, its row keeps the name it had.
pub fn lost_kind(e: &cad_core::ids::ElementName) -> Option<cad_core::ids::ElementKind> {
    use cad_core::ids::ElementKind as K;
    let kind = e.as_str().strip_prefix("Lost")?;
    [K::Face, K::Edge, K::Vertex]
        .into_iter()
        .find(|k| kind.starts_with(k.prefix()))
}

/// The names of the first `PICK_ROWS` of a box's picks (the ones it
/// lists), in the part open now.
pub fn names_of<'a>(
    app: &AppState,
    refs: impl IntoIterator<Item = &'a cad_protocol::methods::feature::ElementRef>,
) -> Vec<String> {
    let refs = refs.into_iter().take(PICK_ROWS);
    match app.active() {
        Some(d) => pick_names(&refs.map(|r| pick_what(d, r)).collect::<Vec<_>>()),
        None => refs.map(|r| r.object.to_string()).collect(),
    }
}

type Act = Rc<dyn Fn(&mut AppState)>;
type Hover = Rc<dyn Fn(bool, &mut AppState) -> bool>;

/// A row of a box whose order is the build's, being dragged to another
/// place in it: its input, where it was, what it says.
#[derive(Clone, Debug)]
pub struct PickRowDrag {
    pub input: &'static str,
    pub from: usize,
    /// How many entries go with it: a curve folded to one row goes whole.
    pub rows: usize,
    pub label: String,
}

/// Where a row is on the line down the numbers that draws one curve of several
/// rows (`Input::chains`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rail {
    Start,
    Through,
    End,
}

/// The name of the hover group a box's rows are in: what shows the link on each
/// gap between its rows while the pointer is in the box.
pub fn box_group(id: &str) -> SharedString {
    SharedString::from(format!("{id}-rows"))
}

/// One thing picked into a box: its name, its state, its × and what
/// else its row carries.
pub struct PickEntry {
    id: (&'static str, usize),
    label: SharedString,
    /// The engine's verdict on it, or the app's lost (`picks`).
    state: Verdict,
    /// What its row says when lost, where its box words it otherwise than
    /// `picks::lost_word` (a drawing's references: "lost").
    lost_word: Option<&'static str>,
    remove: Option<Act>,
    hover: Option<Hover>,
    badge: Option<(SharedString, cad_theme::color::Rgba)>,
    square: bool,
    tools: Vec<AnyElement>,
    /// Shown whether the row is hovered or not, before its tools.
    always: Option<AnyElement>,
    below: Option<AnyElement>,
    /// Selected (a click on its row): lit apart in the
    /// view, its row in the selection's colour.
    selected: bool,
    select: Option<Act>,
    /// Dragged to reorder its box.
    carry: Option<PickRowDrag>,
    /// A row of a curve of several, past the first: a small dot on the line
    /// down the numbers, not a number of its own.
    small_dot: Option<cad_theme::color::Rgba>,
    /// Its place on that line.
    rail: Option<(Rail, cad_theme::color::Rgba)>,
    /// The first row of a curve of several: folded or not, its chevron.
    fold: Option<bool>,
    /// Laid over the gap above the row: the link between it and the row above.
    gap: Option<AnyElement>,
    /// Its × shows only under the pointer (a box of curves, kept slim); one
    /// refused or lost keeps it, to be found.
    quiet_remove: bool,
    /// Only looked at (`PickBox::looked`): what sets it is greyed.
    looked: bool,
}

impl PickEntry {
    /// `id` names the row among the box's (`row_key` for a row that
    /// lights the view on hover, so the next one does not inherit its
    /// hover when it goes).
    pub fn new(id: &'static str, key: usize, label: impl Into<SharedString>) -> Self {
        Self {
            id: (id, key),
            label: label.into(),
            state: Verdict::Ok,
            lost_word: None,
            remove: None,
            hover: None,
            badge: None,
            square: false,
            tools: vec![],
            always: None,
            below: None,
            selected: false,
            select: None,
            carry: None,
            small_dot: None,
            rail: None,
            fold: None,
            gap: None,
            quiet_remove: false,
            looked: false,
        }
    }

    /// A row of a curve of several, past the first (`small_dot`).
    pub fn small_dot(mut self, color: cad_theme::color::Rgba) -> Self {
        self.small_dot = Some(color);
        self
    }

    /// Its place on the line that draws its curve.
    pub fn rail(mut self, at: Rail, color: cad_theme::color::Rgba) -> Self {
        self.rail = Some((at, color));
        self
    }

    /// The first row of a curve of several, folded or not.
    pub fn fold(mut self, folded: bool) -> Self {
        self.fold = Some(folded);
        self
    }

    /// The link on the gap above the row (`box_group` shows it).
    pub fn gap(mut self, el: impl IntoElement) -> Self {
        self.gap = Some(el.into_any_element());
        self
    }

    /// Its × only under the pointer.
    pub fn quiet_remove(mut self) -> Self {
        self.quiet_remove = true;
        self
    }

    /// Selected: its row in the selection's colour, its pick lit apart
    /// in the view.
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }

    /// A click on the row (not its ×) runs a command: it selects it.
    pub fn select_cmd(mut self, cmd: &'static str, args: serde_json::Value) -> Self {
        self.select = Some(Rc::new(move |s| {
            s.run(cmd, args.clone());
        }));
        self
    }

    /// Its row drags to another place in its box: `input`'s entry
    /// `from`, and the `rows` entries it stands for.
    pub fn carried(mut self, input: &'static str, from: usize, rows: usize) -> Self {
        self.carry = Some(PickRowDrag {
            input,
            from,
            rows,
            label: self.label.to_string(),
        });
        self
    }

    pub fn state(mut self, state: Verdict) -> Self {
        self.state = state;
        self
    }

    /// The word its row says when lost.
    pub fn lost_word(mut self, word: &'static str) -> Self {
        self.lost_word = Some(word);
        self
    }

    /// The × runs `act`.
    pub fn remove(mut self, act: impl Fn(&mut AppState) + 'static) -> Self {
        self.remove = Some(Rc::new(act));
        self
    }

    /// The × runs a command.
    pub fn remove_cmd(self, cmd: &'static str, args: serde_json::Value) -> Self {
        self.remove(move |s| {
            s.run(cmd, args.clone());
        })
    }

    /// The × sets a tool option (`feature.option`).
    pub fn remove_option(self, args: serde_json::Value) -> Self {
        self.remove_cmd("feature.option", args)
    }

    /// Hovering the row: `f(on)`, true when the view must draw again.
    pub fn on_hover(mut self, f: impl Fn(bool, &mut AppState) -> bool + 'static) -> Self {
        self.hover = Some(Rc::new(f));
        self
    }

    /// A numbered dot in `color` in place of the plain one (a boundary's
    /// curves in their direction's colour, in order).
    pub fn badge(mut self, text: impl Into<SharedString>, color: cad_theme::color::Rgba) -> Self {
        self.badge = Some((text.into(), color));
        self
    }

    /// `badge` on a square, not a dot: a fill's guides, as the view marks
    /// them beside its edges' round numbers.
    pub fn square_badge(
        mut self,
        text: impl Into<SharedString>,
        color: cad_theme::color::Rgba,
    ) -> Self {
        self.square = true;
        self.badge(text, color)
    }

    /// A small button before the ×, shown while the row is hovered.
    pub fn tool(mut self, el: impl IntoElement) -> Self {
        self.tools.push(el.into_any_element());
        self
    }

    /// A small control always on the row, before the ×: whether it runs on
    /// from the row above as one curve.
    pub fn always(mut self, el: impl IntoElement) -> Self {
        self.always = Some(el.into_any_element());
        self
    }

    /// What goes under the row (how a fill meets the face at this edge).
    pub fn below(mut self, el: impl IntoElement) -> Self {
        self.below = Some(el.into_any_element());
        self
    }
}

/// A pick box being built (`pick_box`).
pub struct PickBox {
    id: SharedString,
    active: bool,
    tab: bool,
    target: Option<Act>,
    entries: Vec<PickEntry>,
    more: usize,
    waiting: SharedString,
    idle: SharedString,
    whole: Option<(&'static str, SharedString)>,
    note: Option<AnyElement>,
    /// Shown before what it takes is built: faint, taking nothing, its
    /// tooltip saying so.
    stub: Option<SharedString>,
    /// Where a row being dragged in it would land: a line before this
    /// entry (after the last, its count).
    drop_at: Option<usize>,
    /// The colour its picks light in the view, its entries' dots in it
    /// (`cad.pick_inputs`); the accent's where it lights
    /// none.
    dot: Option<cad_theme::color::Rgba>,
    /// The most rows it shows at once, the rest scrolled to in it.
    tall: Option<usize>,
}

/// A box for one input. It is the only box, always taking clicks, until
/// `target` says how a click on it sends them here.
pub fn pick_box(id: impl Into<SharedString>) -> PickBox {
    PickBox {
        id: id.into(),
        active: true,
        tab: false,
        target: None,
        entries: vec![],
        more: 0,
        waiting: words::CLICK_WHAT_GOES_IN_HERE.text().into(),
        idle: words::NONE_YET.text().into(),
        whole: None,
        note: None,
        stub: None,
        drop_at: None,
        dot: None,
        tall: None,
    }
}

impl PickBox {
    /// Clicks in the view go into it now: ringed.
    pub fn active(mut self, on: bool) -> Self {
        self.active = on;
        self
    }

    /// Tab goes here next: said on it.
    pub fn tab(mut self, on: bool) -> Self {
        self.tab = on;
        self
    }

    /// A click on it (while another box takes clicks) runs `act`.
    pub fn target(mut self, act: impl Fn(&mut AppState) + 'static) -> Self {
        self.target = Some(Rc::new(act));
        self
    }

    /// A click on it sends clicks here: `feature.option {"pick": word}`.
    pub fn target_word(self, word: &'static str) -> Self {
        self.target(move |s| {
            s.run("feature.option", serde_json::json!({ "pick": word }));
        })
    }

    /// What it says empty while it takes clicks (the tool's `waiting_for`
    /// where this is the box it waits on), and while
    /// another does.
    pub fn empty(
        mut self,
        waiting: impl Into<SharedString>,
        idle: impl Into<SharedString>,
    ) -> Self {
        self.waiting = waiting.into();
        self.idle = idle.into();
        self
    }

    /// Empty, it stands for something whole (an extrude's whole sketch):
    /// said with `icon`, muted, in place of the waiting row.
    pub fn whole(mut self, icon: &'static str, text: impl Into<SharedString>) -> Self {
        self.whole = Some((icon, text.into()));
        self
    }

    /// Its entries: `total` of them, the first `PICK_ROWS` made by
    /// `entry` and listed, the rest counted.
    pub fn entries(self, total: usize, entry: impl FnMut(usize) -> PickEntry) -> Self {
        self.entries_where(total, |_| true, entry)
    }

    /// `entries`, of those `listed` says are rows of their own (the rows of a
    /// curve folded are its first row's).
    pub fn entries_where(
        mut self,
        total: usize,
        listed: impl Fn(usize) -> bool,
        mut entry: impl FnMut(usize) -> PickEntry,
    ) -> Self {
        let kept: Vec<usize> = (0..total).filter(|k| listed(*k)).collect();
        let (shown, more) = shown_rows(kept.len());
        self.entries.extend(kept[..shown].iter().map(|k| entry(*k)));
        self.more += more;
        self
    }

    /// One entry more, after the others.
    pub fn entry(mut self, e: PickEntry) -> Self {
        if self.entries.len() < PICK_ROWS {
            self.entries.push(e);
        } else {
            self.more += 1;
        }
        self
    }

    /// Its entries' dots in `color`, the one its picks light in the view
    /// (`tool_lit::box_color`): which box a lit body or face is in. `None`
    /// keeps the accent's.
    pub fn dot(mut self, color: Option<cad_theme::color::Rgba>) -> Self {
        self.dot = color;
        self
    }

    /// At most `rows` of its entries high, scrolling the rest inside itself,
    /// so what its panel has after it stays in reach (hundreds of curves in
    /// Save as Template).
    pub fn tall(mut self, rows: usize) -> Self {
        self.tall = Some(rows);
        self
    }

    /// Only looked at (a feature of a version that cannot be changed here): it takes no clicks, and a row keeps its name, its
    /// state and its light in the view, nothing that takes it out, moves it
    /// or sets it.
    pub fn looked(mut self, on: bool) -> Self {
        if !on {
            return self;
        }
        self.active = false;
        self.tab = false;
        self.target = None;
        self.note = None;
        self.drop_at = None;
        for e in &mut self.entries {
            e.remove = None;
            e.tools.clear();
            e.carry = None;
            e.gap = None;
            e.looked = true;
        }
        self
    }

    /// A row dragged in it would land before entry `at`: its line there.
    pub fn drop_at(mut self, at: Option<usize>) -> Self {
        self.drop_at = at;
        self
    }

    /// A line under its entries (where a fillet carried on to).
    pub fn note(mut self, el: impl IntoElement) -> Self {
        self.note = Some(el.into_any_element());
        self
    }

    /// A box for an input not built yet (guide curves): greyed, taking
    /// no clicks, saying "Not built yet" in it and in its tooltip under
    /// `what`.
    pub fn not_built(mut self, what: impl Into<SharedString>) -> Self {
        self.stub = Some(what.into());
        self.active = false;
        self.tab = false;
        self.target = None;
        self.idle = crate::command_bar::NOT_BUILT.text().into();
        self
    }

    /// The box, as `state`'s view draws it.
    pub fn render(self, state: &Entity<AppState>, t: &Theme) -> gpui::Stateful<gpui::Div> {
        let mut rows = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(crate::kit::dense(1.));
        if self.entries.is_empty() {
            rows = rows.child(match (&self.whole, self.active) {
                (Some((icon, text)), _) => muted_row(t, Some(icon), text.clone()),
                (None, true) => waiting_row(t, self.waiting.clone()),
                (None, false) => muted_row(t, None, self.idle.clone()),
            });
        }
        // a row dragged dropped anywhere in the box lands where its line is;
        // its entries by the rows they stand for, where a curve is folded
        let carrying = self
            .entries
            .iter()
            .find_map(|e| e.carry.as_ref().map(|c| c.input));
        let end = self
            .entries
            .last()
            .and_then(|e| e.carry.as_ref())
            .map_or(self.entries.len(), |c| c.from + c.rows);
        let line = || {
            div()
                .h(px(2.))
                .mx(crate::kit::dense(4.))
                .rounded_full()
                .bg(c(t.ui.accent))
        };
        let any = !self.entries.is_empty();
        for (k, e) in self.entries.into_iter().enumerate() {
            if self.drop_at == Some(e.carry.as_ref().map_or(k, |c| c.from)) {
                rows = rows.child(line());
            }
            let name = format!("pick/{}/{}", self.id, e.label);
            rows = rows.child(entry_row(state, t, e, self.dot, &name).named(|| name));
        }
        if self.drop_at == Some(end) && any {
            rows = rows.child(line());
        }
        if self.more > 0 {
            rows = rows.child(muted_row(
                t,
                None,
                words::more_more_not_listed_click_one(&self.more).to_string(),
            ));
        }
        if let Some(note) = self.note {
            rows = rows.child(note);
        }
        if let Some(tall) = self.tall {
            let (pane, scroll) = crate::controls::scroll_y(format!("{}-rows", self.id));
            let height = crate::kit::dense(29. * tall as f32);
            let list = crate::controls::with_thumb(
                pane.max_h(height).min_w_0().child(rows),
                scroll.clone(),
                false,
                t,
            );
            rows = div()
                .flex_1()
                .min_w_0()
                .child(crate::controls::keeps_wheel(list, scroll));
        }
        let group = box_group(&self.id);
        let name = format!("pick/{}", self.id);
        let mut b = div()
            .id(self.id)
            .children(crate::targets::mark(|| name))
            .group(group)
            .flex()
            .items_start()
            .p(crate::kit::dense(2.))
            .rounded(crate::kit::radius(6.))
            // the islands' colour: white in a light theme, a well in a
            // dark one
            .bg(c(t.ui.bg_surface))
            .border_1()
            .child(rows)
            .children(self.tab.then(|| {
                div()
                    .flex_none()
                    .h(crate::kit::dense(28.))
                    .flex()
                    .items_center()
                    .px(crate::kit::dense(4.))
                    .child(crate::kit::key_hint(
                        words::TAB.text(),
                        t.ui.text_muted,
                        10.5,
                    ))
            }));
        if let Some(input) = carrying {
            // out of the box, the line where it would land goes: a drop
            // there moves nothing and leaves no line behind
            let st = state.clone();
            b = b.on_drag_move::<PickRowDrag>(move |ev, _, cx| {
                if ev.bounds.contains(&ev.event.position) || ev.drag(cx).input != input {
                    return;
                }
                st.update(cx, |s, cx| {
                    if s.pick_drop_at(input).is_some() && s.pick_drop(None) {
                        cx.notify();
                    }
                });
            });
            let st = state.clone();
            b = b.on_drop::<PickRowDrag>(move |drag, _, cx| {
                let from = drag.from;
                st.update(cx, |s, cx| {
                    let at = s.pick_drop_at(input);
                    s.pick_drop(None);
                    if let Some(at) = at {
                        let rows = drag.rows;
                        // into the rows it stands for: it stays
                        let inside = at > from && at < from + rows;
                        let to = if at > from {
                            at.saturating_sub(rows)
                        } else {
                            at
                        };
                        if to != from && !inside {
                            s.run(
                                "feature.move_pick",
                                serde_json::json!({
                                    "input": input, "from": from, "to": to, "count": rows,
                                }),
                            );
                        }
                    }
                    cx.notify();
                });
            });
        }
        if let Some(what) = self.stub {
            let theme = t.clone();
            return b
                .border_color(c(t.ui.border))
                .opacity(0.6)
                .on_mouse_down(MouseButton::Left, stop)
                .tooltip(move |_, cx| {
                    crate::kit::Tooltip::why(
                        what.clone(),
                        None,
                        Some(crate::command_bar::NOT_BUILT.text().into()),
                        &theme,
                        cx,
                    )
                });
        }
        if self.active {
            // as the Sketch plane box in Properties
            b = b.border_color(c(t.ui.border_focus)).shadow(vec![
                gpui::BoxShadow::new(px(0.), px(0.), c(t.ui.accent_bg)).spread_radius(px(2.)),
            ]);
        } else {
            b = b.border_color(c(t.ui.border));
            if let Some(act) = self.target {
                let st = state.clone();
                let strong = t.ui.border_strong;
                b = b
                    .cursor_pointer()
                    .hover(move |s| s.border_color(c(strong)))
                    .on_mouse_down(MouseButton::Left, stop)
                    .on_click(move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            act(s);
                            cx.notify();
                        });
                    });
            }
        }
        b
    }
}

fn stop(_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// What a tool waiting for its input wants clicked.
pub fn waiting_row(t: &Theme, text: impl Into<SharedString>) -> gpui::Div {
    // wraps rather than clipping: the longer hints do not fit one line
    div()
        .min_h(crate::kit::dense(28.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .pl(crate::kit::dense(6.))
        .py(crate::kit::dense(2.))
        .text_size(px(12.))
        .text_color(c(t.ui.accent))
        .child(div().flex_none().child(ic("info", 12., t.ui.accent)))
        .child(div().flex_1().min_w_0().child(text.into()))
}

/// A muted line in a box: what an empty one says while clicks go into
/// another, or what an empty one stands for.
pub(crate) fn muted_row(
    t: &Theme,
    icon: Option<&'static str>,
    text: impl Into<SharedString>,
) -> gpui::Div {
    div()
        .min_h(crate::kit::dense(28.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .pl(crate::kit::dense(6.))
        .py(crate::kit::dense(2.))
        .text_size(px(12.))
        .text_color(c(t.ui.text_muted))
        .children(icon.map(|i| div().flex_none().child(ic(i, 12., t.ui.text_muted))))
        .child(div().flex_1().min_w_0().child(text.into()))
}

/// An entry's row outside a box (Move/Copy's references, whose boxes are
/// still segments).
pub fn pick_row(state: &Entity<AppState>, t: &Theme, e: PickEntry) -> gpui::Stateful<gpui::Div> {
    let name = format!("pick/{}", e.label);
    entry_row(state, t, e, None, &name)
}

/// An entry's row: its dot (or badge), its name, its state lit, its
/// buttons and ×, and what goes under it.
fn entry_row(
    state: &Entity<AppState>,
    t: &Theme,
    e: PickEntry,
    dot: Option<cad_theme::color::Rgba>,
    name: &str,
) -> gpui::Stateful<gpui::Div> {
    // lit by its verdict (`Verdict::look`), saying why (`says`)
    let says = e.state.says();
    let (bg, fg, icon, word, tip) = match e.state.look() {
        cad_tools::Look::Plain => (None, t.ui.text, None, None, None),
        cad_tools::Look::Refused => (
            Some(t.ui.error_bg),
            t.ui.error,
            Some(("error-circle", t.ui.error)),
            None,
            says.map(|s| capitalised(&s.render())),
        ),
        cad_tools::Look::Lost => (
            Some(t.ui.warning_bg),
            t.ui.warning,
            Some(("alert", t.ui.warning)),
            e.lost_word
                .or_else(|| crate::picks::lost_word(&e.state))
                .map(str::to_owned),
            says.map(|s| s.to_string()),
        ),
        // as it is, the note in its tooltip
        cad_tools::Look::Note => (None, t.ui.text, None, None, says.map(|s| s.to_string())),
    };
    let group = SharedString::from(format!("pick-{}-{}", e.id.0, e.id.1));
    let lead = match (icon, &e.badge, e.small_dot) {
        (Some((name, color)), _, _) => div()
            .flex_none()
            .when(e.rail.is_some(), |d| {
                d.w(crate::kit::dense(16.)).flex().justify_center()
            })
            .child(ic(name, 12., color)),
        (None, _, Some(color)) => div()
            .flex_none()
            .w(crate::kit::dense(16.))
            .flex()
            .justify_center()
            .child(
                div()
                    .size(crate::kit::dense(8.))
                    .rounded_full()
                    .bg(c(color)),
            ),
        (None, Some((text, color)), None) => div()
            .size(crate::kit::dense(16.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .when(e.square, |d| d.rounded(crate::kit::radius(3.)))
            .when(!e.square, |d| d.rounded_full())
            .bg(c(*color))
            .text_size(px(10.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(c(t.ui.bg_base))
            .child(text.clone()),
        (None, None, None) => div()
            .flex_none()
            .w(crate::kit::dense(12.))
            .flex()
            .justify_center()
            .child(
                div()
                    .size(crate::kit::dense(8.))
                    .rounded_full()
                    .bg(c(dot.unwrap_or(t.ui.accent))),
            ),
    };
    let hover_bg = t.ui.bg_hover;
    let mut line = div()
        .id((e.id.0, e.id.1 + 10_000))
        .h(crate::kit::dense(28.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .pl(crate::kit::dense(6.))
        .pr(crate::kit::dense(2.))
        .text_size(px(12.))
        .child(lead)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(crate::kit::dense(4.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(c(fg))
                        .child(e.label.clone()),
                )
                .children(e.fold.map(|folded| {
                    div().flex_none().child(ic(
                        if folded {
                            "chevron-right"
                        } else {
                            "chevron-down"
                        },
                        11.,
                        t.ui.text_muted,
                    ))
                })),
        )
        .children(word.map(|w| {
            div()
                .flex_none()
                .text_size(px(11.5))
                .text_color(c(fg))
                .child(w)
        }));
    // what sets it, greyed where it is only looked at: its row says why
    let greyed = |el: AnyElement| {
        if e.looked {
            div()
                .relative()
                .child(div().opacity(crate::kit::INERT).child(el))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .block_mouse_except_scroll(),
                )
                .into_any_element()
        } else {
            el
        }
    };
    if let Some(el) = e.always {
        line = line.child(div().flex_none().child(greyed(el)));
    }
    if !e.tools.is_empty() {
        line = line.child(
            div()
                .flex()
                .flex_none()
                .invisible()
                .group_hover(group.clone(), |s| s.visible())
                .children(e.tools),
        );
    }
    if let Some(act) = e.remove {
        let st = state.clone();
        let color = if bg.is_some() { fg } else { t.ui.text_muted };
        let theme = t.clone();
        let quiet = e.quiet_remove && bg.is_none();
        let quiet_group = group.clone();
        line = line.child(
            div()
                .id(e.id)
                .flex_none()
                .when(quiet, |d| {
                    d.invisible().group_hover(quiet_group, |s| s.visible())
                })
                .size(crate::kit::dense(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(5.))
                .hover(move |s| s.bg(c(hover_bg)))
                .child(ic("x", 12., color))
                .tooltip(move |_, cx| Tooltip::view(words::TAKE_IT_OUT.text(), None, &theme, cx))
                .on_mouse_down(MouseButton::Left, stop)
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        act(s);
                        cx.notify();
                    });
                })
                .named(|| format!("{name}/x")),
        );
    }
    if let Some(tip) = tip {
        let theme = t.clone();
        line = line.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
    }
    if let Some(hover) = e.hover {
        let st = state.clone();
        line = line.on_hover(move |on: &bool, _, cx| {
            let on = *on;
            st.update(cx, |s, cx| {
                if hover(on, s) {
                    cx.notify();
                }
            });
        });
    }
    // selected: the selection's colour, under a refused or lost one's
    let bg = bg.or(e.selected.then_some(t.ui.bg_selected));
    let mut row = div()
        .id((e.id.0, e.id.1 + 20_000))
        .group(group)
        .relative()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(6.))
        .when_some(bg, |d, bg| d.bg(c(bg)));
    // the line down the numbers, under them: from a row's middle, to the next
    // row's across the gap between them (`rows`' gap)
    if let Some((at, color)) = e.rail {
        let middle = crate::kit::dense(14.);
        let across = crate::kit::dense(1.);
        let x = crate::kit::dense(13.);
        let mut rail = div().absolute().left(x).w(px(2.)).bg(c(color));
        rail = match at {
            Rail::Start => rail.top(middle).bottom(-across),
            Rail::Through => rail.top(-across).bottom(-across),
            Rail::End => rail.top(-across).h(middle + across),
        };
        row = row.child(rail);
    }
    row = row.child(line);
    if let Some(below) = e.below {
        row = row.child(greyed(below));
    }
    if let Some(gap) = e.gap {
        row = row.child(gap);
    }
    if let Some(act) = e.select {
        let st = state.clone();
        row = row
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, stop)
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    act(s);
                    cx.notify();
                });
            });
    }
    if let Some(carry) = e.carry {
        let (input, k, rows) = (carry.input, carry.from, carry.rows);
        let st = state.clone();
        row = row.on_drag_move::<PickRowDrag>(move |ev, _, cx| {
            if !ev.bounds.contains(&ev.event.position) || ev.drag(cx).input != input {
                return;
            }
            let y = f32::from(ev.event.position.y - ev.bounds.origin.y);
            let h = f32::from(ev.bounds.size.height).max(1.0);
            let at = if y < h / 2.0 { k } else { k + rows };
            st.update(cx, |s, cx| {
                if s.pick_drop(Some((input, at))) {
                    cx.notify();
                }
            });
        });
        let theme = t.clone();
        row = row.on_drag(carry, move |d, _, _, cx| {
            gpui::AppContext::new(cx, |_| {
                crate::drawing_panels::StyleDragGhost::new(d.label.clone(), &theme)
            })
        });
    }
    row
}

fn capitalised(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(f) => f.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// An entry's id by what it shows, not where: a row that lights the view
/// on hover and is clicked off its list would hand its id to the next
/// one, and GPUI, seeing the same id under a still pointer, says no hover
/// change, so the next one's edge stayed dark and the gone one's lit
/// (as the tree's rows).
pub fn row_key(object: &cad_core::ids::ObjectName, what: &str) -> usize {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (object, what).hash(&mut h);
    // within the rows' own range of ids (they add 10 000 and 20 000)
    (h.finish() % 1_000_000_007) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_lists_a_hundred_and_counts_the_rest() {
        assert_eq!(shown_rows(0), (0, 0));
        assert_eq!(shown_rows(7), (7, 0));
        assert_eq!(shown_rows(PICK_ROWS), (PICK_ROWS, 0));
        assert_eq!(shown_rows(3_000), (PICK_ROWS, 3_000 - PICK_ROWS));
    }

    /// What is gone is of the kind it was, so its row keeps its name.
    #[test]
    fn what_is_gone_is_named_by_the_kind_it_was() {
        use cad_core::ids::{ElementKind as K, ElementName};
        let kind = |e: &str| lost_kind(&ElementName(e.into()));
        assert_eq!(kind("LostFace1f2e"), Some(K::Face));
        assert_eq!(kind("LostEdge1"), Some(K::Edge));
        assert_eq!(kind("LostVertexa"), Some(K::Vertex));
        for other in ["Face1", "LostRegion1", "LostCurve1f", "Lost", ""] {
            assert_eq!(kind(other), None, "{other}");
        }
    }

    /// Picks are named by kind and the order picked, never the engine's
    /// numbers: a box's faces and edges counted each
    /// on their own, a sketch's pieces numbered only where there are
    /// several of a kind.
    #[test]
    fn picks_are_named_by_kind_and_pick_order() {
        use cad_core::ids::ElementKind::{Edge, Face};
        let whats = [
            PickWhat::Named("Top Plane".into()),
            PickWhat::Model(Face),
            PickWhat::Model(Edge),
            PickWhat::Model(Face),
            PickWhat::Sketch("Sketch1".into(), "line"),
            PickWhat::Sketch("Sketch2".into(), "curve"),
            PickWhat::Sketch("Sketch2".into(), "curve"),
        ];
        assert_eq!(
            pick_names(&whats),
            [
                "Top Plane",
                "Face 1",
                "Edge 1",
                "Face 2",
                "Sketch1 line",
                "Sketch2 curve 1",
                "Sketch2 curve 2",
            ]
        );
    }
}
