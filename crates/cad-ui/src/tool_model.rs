//! A running tool on its contract:
//! what it holds of its contract's inputs, which box clicks go into, the
//! entry selected in a box, and what a click, a ×, a row dragged and Tab
//! do to them. The one tool panel (`tool_panel`) draws it, the view
//! lights what it holds (`tool_lit`, `viewport_scene`) and the shared
//! gizmos sit where its params say (`gizmos`), so every tool on the panel
//! behaves alike by construction: none keeps picks, a panel, a light or a
//! handle of its own. GPUI-free.
//!
//! The three things built here once for every tool:
//! - everything picked lights in the view: [`OnContract::lit`]
//!   lists every pick of every input, whatever its kind;
//! - the entry selected in a box lights apart:
//!   [`OnContract::selected`], by what it is, so it stays on it when rows
//!   move;
//! - an input's picks reorder by drag:
//!   [`OnContract::move_pick`], where its order is the build's
//!   (`Input::ordered`).

use cad_core::ids::ElementRef;
use cad_core::ids::ObjectName;
use cad_tools::{Element, Fill, Input, Inputs, Options, Pick, Status, Tool};
use cad_words::ui::tool_model as words;
use std::collections::BTreeSet;

/// A tool's picks on its contract, and where clicks go.
#[derive(Clone, Debug, PartialEq)]
pub struct OnContract {
    pub tool: &'static Tool,
    pub inputs: Inputs,
    /// The input clicks in the view go into (its box ringed).
    pub active: Option<&'static str>,
    /// The entry selected in a box (a click on its row): its input and
    /// what it is.
    pub selected: Option<(&'static str, ElementRef)>,
    /// The entry whose row the pointer is on: its input and what it is.
    pub pointed: Option<(&'static str, ElementRef)>,
    /// Where a row dragged in a box would land: its
    /// input, and the entry its line is before.
    pub drop: Option<(&'static str, usize)>,
    /// Each pick's own choice where its input has one (`Input::each`): its
    /// input, what it is, the choice's id; none set, the first choice.
    pub each: Vec<(&'static str, ElementRef, &'static str)>,
    /// What was said of a pick and the one above it in its box: one curve or
    /// two (`Input::chains`); nothing said, the engine reads how they meet.
    pub joined: Vec<(&'static str, ElementRef, bool)>,
    /// What the last build read of the rows of a box of curves, how they meet:
    /// its input, what the row is, what was read.
    pub read: Vec<(&'static str, ElementRef, RowRead)>,
    /// Curves folded to one row (a click on the first row of one), by that row.
    pub folded: Vec<(&'static str, ElementRef)>,
    /// What a box has to say under it of a join it could not keep, until the
    /// next pick or click on a row.
    pub told: Option<(&'static str, cad_words::Text)>,
    /// The height its panel keeps while the pointer stays on it: a curve folded
    /// there leaves its first row under the pointer, the panel standing on the
    /// foot of the view and growing up.
    pub panel_held: Option<f32>,
    /// Picks that take the other of the two faces beside them.
    pub other_face: Vec<(&'static str, ElementRef)>,
    /// What the app knows of a pick beyond the last build: lost since the
    /// part changed under an edit (a region its sketch no longer has),
    /// its row saying so with why; never built.
    pub lost: Vec<(ElementRef, crate::picks::Verdict)>,
    /// The options as they were when it last looked (`follow`): a change
    /// by any way (a key, a drag that made an end Blind) drops the picks
    /// of the inputs it took away.
    pub seen: Options,
    /// Every sketch its picks were of while it ran (`keep_sketches`): one
    /// taken out stays drawn and clickable, to be picked again, though
    /// the engine hides a sketch a feature absorbed and shows it again
    /// only on OK.
    pub kept: BTreeSet<ObjectName>,
}

/// What a build read of one row of a box of curves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowRead {
    /// Which curve it is part of, where the tool says: rows of one number are
    /// one curve, wherever they are in the box.
    pub section: Option<u32>,
    /// It runs on from the row above, where the tool says no more than that.
    pub joined: bool,
    /// Where it starts and ends and how long it is, as built.
    pub ends: Option<([f64; 3], [f64; 3], f64)>,
}

/// Whether two rows touch as the engine reads it: an end of one within a
/// thousandth of the longest of them, a thousandth of a millimetre at the least
/// (`skinned::reach_of`).
pub fn ends_touch(a: ([f64; 3], [f64; 3], f64), b: ([f64; 3], [f64; 3], f64)) -> bool {
    let reach = 1e-3 * a.2.max(b.2).max(1.0);
    let near = |p: [f64; 3], q: [f64; 3]| {
        ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt() <= reach
    };
    [a.0, a.1].iter().any(|p| near(*p, b.0) || near(*p, b.1))
}

/// A row's place among the curves of its box (`Input::chains`), which reads
/// down as curves one after another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurveRow {
    /// Which curve of the box, from 0: what its row and the view number it by.
    pub curve: usize,
    /// The curve's first row.
    pub head: usize,
    /// How many rows the curve has.
    pub rows: usize,
}

impl CurveRow {
    /// The rows of its curve.
    pub fn span(&self) -> std::ops::Range<usize> {
        self.head..self.head + self.rows
    }
}

/// Whether a pick can be part of a curve of several rows: an edge or a curve,
/// not a sketch, a region or a face (a loft's other sections).
pub fn chainable(p: &Pick) -> bool {
    matches!(p.element, Element::Edge(_) | Element::Curve { .. })
}

/// `pick` as `set` takes it: a face standing for its body or for the
/// feature that made it is that body or feature, whole (its row's
/// pick), a curve standing for its sketch the sketch; else itself. `None` for a face whose body or maker is not
/// known.
pub fn taken_whole(pick: Pick, set: cad_tools::Picks) -> Option<Pick> {
    use cad_tools::Taken;
    match set.check(&pick.element) {
        Ok(Taken::Body) if pick.element != Element::Body => {
            pick.owner.map(|b| Pick::whole(Element::Body, b))
        }
        Ok(Taken::Feature) if pick.element != Element::Feature => {
            pick.made_by.map(|f| Pick::whole(Element::Feature, f))
        }
        // a curve standing for its sketch: the sketch, whole
        Ok(Taken::Sketch) => Some(Pick::whole(Element::Sketch, pick.at.object)),
        _ => Some(pick),
    }
}

/// What a click did to an input (`OnContract::toggle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggled {
    /// In, last (or in place of the whole it is part of, or of the one
    /// an input of one had).
    In,
    /// It was there: out again.
    Out,
    /// The input is full: nothing changed.
    Full,
    /// Another box of the tool has it (its label): nothing changed.
    Elsewhere(&'static str),
    /// Off the plane its input's picks must share (a hole's places on
    /// one face): nothing changed.
    OffPlane,
}

impl OnContract {
    /// Started with nothing: clicks go into its first input.
    pub fn new(tool: &'static Tool, options: &Options) -> Self {
        Self {
            tool,
            inputs: Inputs::new(),
            active: tool.inputs_now(options).next().map(|i| i.id),
            selected: None,
            drop: None,
            each: vec![],
            joined: vec![],
            read: vec![],
            folded: vec![],
            told: None,
            panel_held: None,
            pointed: None,
            other_face: vec![],
            lost: vec![],
            seen: options.clone(),
            kept: BTreeSet::new(),
        }
    }

    /// The options are `now`: if they changed since it last looked, the
    /// inputs gone drop their picks and clicks go where they should
    /// (`options_changed`). Called after every change to the tool.
    pub fn follow(&mut self, now: &Options) -> bool {
        if *now == self.seen {
            return false;
        }
        let before = std::mem::replace(&mut self.seen, now.clone());
        self.options_changed(&before, now);
        true
    }

    /// Started from a selection made first (`Tool::fill`): each element
    /// in the first input that takes it; clicks go into the first input
    /// still wanting picks. Where each element went comes back, for the
    /// tool to say what it left out.
    pub fn filled(tool: &'static Tool, options: &Options, selection: &[Pick]) -> (Self, Vec<Fill>) {
        let filled = tool.fill(options, selection);
        let mut on = Self::new(tool, options);
        on.inputs = filled.inputs;
        // a face standing for its body or its feature is that, whole, as a
        // click on it is
        for i in tool.inputs_now(options) {
            let picks: Vec<Pick> = on
                .inputs
                .of(i.id)
                .iter()
                .filter_map(|p| taken_whole(p.clone(), i.set))
                .collect();
            on.inputs.set(i.id, picks);
        }
        on.active_as_picked(options);
        (on, filled.each)
    }

    /// [`Self::filled`] for a tool with no use for a plane, an axis or a point:
    /// one selected beside something it takes is left out and not refused. A
    /// click at 0,0 with a region round it takes the Origin, and the region
    /// selected next was refused for it.
    pub fn filled_past_datums(
        tool: &'static Tool,
        options: &Options,
        selection: &[Pick],
    ) -> (Self, Vec<Fill>) {
        let (on, mut each) = Self::filled(tool, options, selection);
        if each.iter().any(|f| matches!(f, Fill::Into(_))) {
            let mut of = selection.iter();
            each.retain(|f| {
                let datum = of.next().is_some_and(|p| {
                    matches!(p.element, Element::Plane | Element::Axis | Element::Point)
                });
                !(datum && matches!(f, Fill::Refused(_)))
            });
        }
        (on, each)
    }

    /// Picks put in whole (a selection made first, an edit's): clicks go where
    /// picking them one by one would have left them (`toggle`), the first box
    /// still wanting picks, else the last one holding some; not the first box,
    /// full (an edited Combine's next click on a body went into its Main body),
    /// nor one that says only what the tool reaches (`Input::shared`).
    pub fn active_as_picked(&mut self, options: &Options) {
        let inputs = &self.inputs;
        self.active = self
            .tool
            .first_wanting(options, inputs)
            .or_else(|| {
                self.tool
                    .inputs_now(options)
                    .filter(|i| !i.shared && !inputs.of(i.id).is_empty())
                    .last()
                    .map(|i| i.id)
            })
            .or(self.active);
    }

    /// The input `id` as it is now.
    pub fn input(&self, options: &Options, id: &str) -> Option<&'static Input> {
        self.tool.input(options, id)
    }

    /// A click routed into `input` (`Tool::route`): out again if it is
    /// there (or what it stands for is); a part of a whole the input has
    /// in place of the whole (a region of a sketch picked whole), a whole
    /// in place of its parts; in, last, while there is room; in place of
    /// the one an input of one has. Clicks go on into that input.
    pub fn toggle(&mut self, options: &Options, input: &'static str, pick: Pick) -> Toggled {
        let done = self.toggle_here(options, input, pick);
        // an input that moves on, once it has what it needs: clicks go on
        // to the first box still wanting picks (a revolve's profile,
        // then its axis)
        if done == Toggled::In
            && let Some(declared) = self.input(options, input)
            && declared.moves_on
            && !declared.status(self.live().of(input)).wants_more()
            && let Some(next) = self.tool.first_wanting(options, &self.live())
        {
            self.active = Some(next);
        }
        done
    }

    fn toggle_here(&mut self, options: &Options, input: &'static str, pick: Pick) -> Toggled {
        let Some(declared) = self.input(options, input) else {
            return Toggled::Full;
        };
        // what another box has is not this one's too (a fill's edge is no
        // guide): said, nothing changed
        let shared = declared.shared;
        if let Some(other) = self.tool.inputs_now(options).find(|i| {
            i.id != input
                && !shared
                && !i.shared
                && self.inputs.of(i.id).iter().any(|p| p.at == pick.at)
        }) {
            return Toggled::Elsewhere(other.label.text());
        }
        self.active = Some(input);
        let mut picks = self.inputs.of(input).to_vec();
        let stands = pick.stands_for(declared.set);
        if let Some(i) = picks
            .iter()
            .position(|p| p.stands_for(declared.set) == stands)
        {
            let gone = picks.remove(i);
            self.row_gone(input, &picks, i, &gone.at);
            self.inputs.set(input, picks);
            return Toggled::Out;
        }
        // a part of a whole in it: the part in the whole's place
        let whole_of = |p: &Pick| {
            p.at.element.as_str().is_empty() && Some(&p.at.object) == pick.owner.as_ref()
        };
        if !pick.at.element.as_str().is_empty()
            && let Some(i) = picks.iter().position(whole_of)
        {
            let gone = std::mem::replace(&mut picks[i], pick);
            self.unselect(input, &gone.at);
            self.inputs.set(input, picks);
            return Toggled::In;
        }
        // a whole whose parts are in it: the whole in the first's place
        if pick.at.element.as_str().is_empty() {
            let part_of = |p: &Pick| {
                !p.at.element.as_str().is_empty() && p.owner.as_ref() == Some(&pick.at.object)
            };
            if let Some(first) = picks.iter().position(part_of) {
                let mut kept = Vec::with_capacity(picks.len());
                for (i, p) in picks.into_iter().enumerate() {
                    if i == first {
                        kept.push(pick.clone());
                    } else if part_of(&p) {
                        self.unselect(input, &p.at);
                    } else {
                        kept.push(p);
                    }
                }
                self.inputs.set(input, kept);
                return Toggled::In;
            }
        }
        // of one sketch or one body only: a pick of another starts it over
        // with that one (an extrude's profile, a face after a sketch)
        let one_owner = declared
            .rules
            .iter()
            .any(|r| matches!(r, cad_tools::Rule::SameSketch | cad_tools::Rule::SameBody));
        if one_owner && picks.first().is_some_and(|p| p.owner != pick.owner) {
            for p in &picks {
                self.unselect(input, &p.at);
            }
            self.inputs.set(input, vec![pick]);
            return Toggled::In;
        }
        // in one plane where they must be (`Rule::Coplanar`): one off it
        // is refused, not added to break the rule
        if declared.rules.contains(&cad_tools::Rule::Coplanar) && !picks.is_empty() {
            let mut with = picks.clone();
            with.push(pick.clone());
            if declared.status(&with).rule == Some(cad_tools::Rule::Coplanar) {
                return Toggled::OffPlane;
            }
        }
        if let Some(i) = self.takes_place_of(options, declared, &pick) {
            let gone = std::mem::replace(&mut picks[i], pick);
            self.row_gone(input, &picks, i + 1, &gone.at);
            self.inputs.set(input, picks);
            return Toggled::In;
        }
        if declared.has_room(picks.len()) {
            // where the order is the build's, a region clicked in place of one
            // its sketch lost goes where that one is
            let lost = |p: &Pick| p.owner == pick.owner && self.lost_of(&p.at).is_some();
            match picks.iter().position(lost) {
                Some(i) if declared.ordered && pick.element == Element::Region => {
                    picks.insert(i, pick)
                }
                _ => picks.push(pick),
            }
        } else if declared.count.most() == Some(1) {
            if let Some(gone) = picks.pop() {
                self.unselect(input, &gone.at);
            }
            picks.push(pick);
        } else {
            return Toggled::Full;
        }
        self.inputs.set(input, picks);
        Toggled::In
    }

    /// The face or edge of `declared` that the part no longer has, whose place
    /// `pick` takes: the order of its box is the build's, so in its place and
    /// not last. The row selected, else the first. None for a
    /// pick of a profile held already: a region of a sketch held, an edge that
    /// the row selected takes into its curve.
    fn takes_place_of(&self, options: &Options, declared: &Input, pick: &Pick) -> Option<usize> {
        if !declared.ordered || self.lost.is_empty() {
            return None;
        }
        let picks = self.inputs.of(declared.id);
        let of_one_held = match pick.element {
            Element::Region => picks
                .iter()
                .any(|p| p.element == Element::Region && p.owner == pick.owner),
            _ => chainable(pick) && self.joining(options, declared.id).is_some(),
        };
        if of_one_held {
            return None;
        }
        let gone = |p: &Pick| p.element != Element::Region && self.lost_of(&p.at).is_some();
        let selected = self.selected.as_ref().filter(|(i, _)| *i == declared.id);
        selected
            .and_then(|(_, at)| picks.iter().position(|p| p.at == *at && gone(p)))
            .or_else(|| picks.iter().position(gone))
    }

    /// `pick` out of `input`, which holds what it stands for: a click on a
    /// held pick takes it out, whichever box takes clicks, and clicks stay
    /// where they go. `false` if it holds none.
    pub fn take_out(&mut self, options: &Options, input: &str, pick: &Pick) -> bool {
        let Some(declared) = self.input(options, input) else {
            return false;
        };
        let mut picks = self.inputs.of(input).to_vec();
        let stands = pick.stands_for(declared.set);
        let Some(i) = picks
            .iter()
            .position(|p| p.stands_for(declared.set) == stands)
        else {
            return false;
        };
        let gone = picks.remove(i);
        self.row_gone(input, &picks, i, &gone.at);
        self.inputs.set(input, picks);
        true
    }

    /// The engine named `input`'s picks afresh, in order (a boundary's or
    /// a fill's, on what it builds on, once built): each takes its new
    /// name, its own choice, selection and lost mark with it.
    pub fn rename(&mut self, input: &str, names: impl IntoIterator<Item = ElementRef>) {
        let mut picks = self.inputs.of(input).to_vec();
        for (p, new) in picks.iter_mut().zip(names) {
            if p.at == new {
                continue;
            }
            let old = std::mem::replace(&mut p.at, new.clone());
            for (i, r, _) in self.each.iter_mut() {
                if *i == input && *r == old {
                    *r = new.clone();
                }
            }
            for (i, r) in [&mut self.selected, &mut self.pointed]
                .into_iter()
                .flatten()
            {
                if *i == input && *r == old {
                    *r = new.clone();
                }
            }
            for (r, _) in self.lost.iter_mut() {
                if *r == old {
                    *r = new.clone();
                }
            }
            for (i, r, _) in self.joined.iter_mut() {
                if *i == input && *r == old {
                    *r = new.clone();
                }
            }
            for (i, r, _) in self.read.iter_mut() {
                if *i == input && *r == old {
                    *r = new.clone();
                }
            }
            for (i, r) in self.folded.iter_mut() {
                if *i == input && *r == old {
                    *r = new.clone();
                }
            }
            for (i, r) in self.other_face.iter_mut() {
                if *i == input && *r == old {
                    *r = new.clone();
                }
            }
        }
        self.inputs.set(input, picks);
    }

    /// `sketch`'s regions were numbered anew (a dimension of it changed in the
    /// tool's panel): each it holds is named by `now`, the
    /// region it is now and the point it is held by there (its curves moved
    /// it); one in none as no region is. Whether any is held
    /// by another point now.
    pub fn regions_again(
        &mut self,
        sketch: &ObjectName,
        now: impl Fn([f64; 2]) -> Option<(usize, [f64; 2])>,
    ) -> bool {
        let mut any_moved = false;
        let ids: Vec<String> = self.inputs.ids().map(str::to_owned).collect();
        for id in ids {
            let found: Vec<(ElementRef, Option<[f64; 2]>)> = self
                .inputs
                .of(&id)
                .iter()
                .map(|p| match p.inside {
                    Some(at) if &p.at.object == sketch && self.lost_of(&p.at).is_none() => {
                        let there = now(at);
                        let name = ElementRef {
                            object: sketch.clone(),
                            element: crate::app_state::region_named(there.map(|(n, _)| n)),
                        };
                        (name, Some(there.map_or(at, |(_, q)| q)))
                    }
                    _ => (p.at.clone(), p.inside),
                })
                .collect();
            let names: Vec<ElementRef> = found.iter().map(|(n, _)| n.clone()).collect();
            let moved = found
                .iter()
                .zip(self.inputs.of(&id))
                .any(|((_, q), p)| *q != p.inside);
            if names.iter().eq(self.inputs.of(&id).iter().map(|p| &p.at)) && !moved {
                continue;
            }
            any_moved |= moved;
            // two can change numbers with each other: apart from both first
            let apart = |(k, n): (usize, &ElementRef)| ElementRef {
                object: n.object.clone(),
                element: cad_core::ids::ElementName(format!("{}~{k}", n.element)),
            };
            self.rename(&id, names.iter().enumerate().map(apart).collect::<Vec<_>>());
            self.rename(&id, names);
            // held where the region is now
            let mut picks = self.inputs.of(&id).to_vec();
            for (p, (_, q)) in picks.iter_mut().zip(&found) {
                p.inside = *q;
            }
            self.inputs.set(&id, picks);
        }
        any_moved
    }

    /// A dimension of `sketch` changed in the tool's panel: each region of it
    /// lost before the edit opened is held again as `again` has it, the region
    /// the point inside it is in now. One whose region
    /// another row holds stays lost: it is not a region of its own. `true` when
    /// one came back.
    pub fn lost_regions_back(
        &mut self,
        sketch: &ObjectName,
        again: impl Fn([f64; 2]) -> Option<Pick>,
    ) -> bool {
        let mut back = false;
        let ids: Vec<String> = self.inputs.ids().map(str::to_owned).collect();
        for id in ids {
            let mut picks = self.inputs.of(&id).to_vec();
            let mut came = false;
            for k in 0..picks.len() {
                let was = picks[k].at.clone();
                if &was.object != sketch || self.lost_of(&was).is_none() {
                    continue;
                }
                let Some(there) = picks[k].inside.and_then(&again) else {
                    continue;
                };
                if picks.iter().any(|p| p.at == there.at) {
                    continue;
                }
                self.lost.retain(|(r, _)| *r != was);
                picks[k] = there;
                came = true;
            }
            if came {
                // its row's choice, selection and light with it
                self.rename(&id, picks.iter().map(|p| p.at.clone()).collect::<Vec<_>>());
                self.inputs.set(&id, picks);
                back = true;
            }
        }
        back
    }

    /// What was said of pick `at` and the one above it.
    pub fn joined_of(&self, input: &str, at: &ElementRef) -> Option<bool> {
        self.joined
            .iter()
            .find(|(i, r, _)| *i == input && r == at)
            .map(|(_, _, v)| *v)
    }

    /// Entry `index` of `input` and the entry above it are one curve, or two
    /// (`feature.pick_join`); `false` if nothing changed.
    pub fn set_joined(
        &mut self,
        options: &Options,
        input: &str,
        index: usize,
        value: bool,
    ) -> bool {
        let Some(declared) = self.input(options, input) else {
            return false;
        };
        if !declared.chains || index == 0 {
            return false;
        }
        let Some(p) = self.inputs.of(input).get(index) else {
            return false;
        };
        let at = p.at.clone();
        if self.joined_of(declared.id, &at) == Some(value) {
            return false;
        }
        self.joined
            .retain(|(i, r, _)| !(*i == declared.id && *r == at));
        self.joined.push((declared.id, at, value));
        true
    }

    /// How `input`'s rows fall into curves, one row of each to a row: what was
    /// said of a row and the one above it, else what the last build read. A
    /// box that does not chain has a curve to a row.
    pub fn curve_rows(&self, options: &Options, input: &str) -> Vec<CurveRow> {
        let Some(declared) = self.input(options, input) else {
            return vec![];
        };
        let picks = self.inputs.of(declared.id);
        let mut out: Vec<CurveRow> = Vec::with_capacity(picks.len());
        for k in 0..picks.len() {
            let runs_on = declared.chains
                && k > 0
                && chainable(&picks[k - 1])
                && chainable(&picks[k])
                && self.runs_on(declared.id, &picks[k - 1].at, &picks[k].at);
            let row = match out.last() {
                Some(above) if runs_on => CurveRow { rows: 1, ..*above },
                Some(above) => CurveRow {
                    curve: above.curve + 1,
                    head: k,
                    rows: 1,
                },
                None => CurveRow {
                    curve: 0,
                    head: 0,
                    rows: 1,
                },
            };
            out.push(row);
        }
        let lengths: Vec<usize> = out
            .iter()
            .map(|r| out.iter().filter(|o| o.head == r.head).count())
            .collect();
        for (r, rows) in out.iter_mut().zip(lengths) {
            r.rows = rows;
        }
        out
    }

    /// Whether a row runs on from the one above it, by what they are.
    fn runs_on(&self, input: &str, above: &ElementRef, at: &ElementRef) -> bool {
        if let Some(said) = self.joined_of(input, at) {
            return said;
        }
        let read_of = |r: &ElementRef| {
            self.read
                .iter()
                .find(|(i, x, _)| *i == input && x == r)
                .map(|(_, _, read)| *read)
                .unwrap_or_default()
        };
        match (read_of(above).section, read_of(at)) {
            (
                Some(a),
                RowRead {
                    section: Some(b), ..
                },
            ) => a == b,
            (_, read) => read.joined,
        }
    }

    /// What the last build read of `input`'s rows, in their order: taken as how
    /// they fall into curves from now. A join said that the build could not
    /// keep (they do not touch) goes, said under the box, and what was waiting
    /// to join stops; rows of one curve come together, as the box reads down.
    /// Whether rows moved.
    pub fn take_read(&mut self, options: &Options, input: &str, read: Vec<RowRead>) -> bool {
        let Some(declared) = self.input(options, input) else {
            return false;
        };
        let id = declared.id;
        let mut picks = self.inputs.of(id).to_vec();
        if !declared.chains || read.len() != picks.len() {
            return false;
        }
        self.read.retain(|(i, _, _)| *i != id);
        for (p, r) in picks.iter().zip(&read) {
            self.read.push((id, p.at.clone(), *r));
        }
        for k in 1..picks.len() {
            if self.joined_of(id, &picks[k].at) != Some(true) {
                continue;
            }
            let (Some(a), Some(b)) = (read[k - 1].section, read[k].section) else {
                continue;
            };
            if a == b {
                continue;
            }
            let number = self
                .curve_rows(options, id)
                .get(k - 1)
                .map_or(k, |r| r.curve + 1);
            let at = picks[k].at.clone();
            self.joined.retain(|(i, r, _)| !(*i == id && *r == at));
            self.told = Some((id, words::that_does_not_touch_curve_number(&number)));
            if self.selected.as_ref().is_some_and(|(i, _)| *i == id) {
                self.selected = None;
            }
        }
        // the rows of each curve together, in the order of the first of each
        let mut order: Vec<usize> = Vec::with_capacity(picks.len());
        for k in 0..picks.len() {
            if order.contains(&k) {
                continue;
            }
            order.push(k);
            if let Some(s) = read[k].section.filter(|_| chainable(&picks[k])) {
                order.extend(
                    (k + 1..picks.len())
                        .filter(|j| read[*j].section == Some(s) && chainable(&picks[*j])),
                );
            }
        }
        let moved = order.iter().enumerate().any(|(to, from)| to != *from);
        if moved {
            let mut left: Vec<Option<Pick>> = picks.drain(..).map(Some).collect();
            picks = order.into_iter().filter_map(|k| left[k].take()).collect();
            self.inputs.set(id, picks);
        }
        if self.told.is_none() {
            self.told = self.fork_in(options, id).map(|w| (id, w));
        }
        moved
    }

    /// What a build that failed read of `input`'s rows: where each ends, for
    /// what is said of a fork, and nothing of how they fall into curves. A
    /// failed build reads none, so the rows keep what the last build that
    /// built read of them, and the box keeps its curves, numbered as the
    /// failure's message numbers them, while it fails.
    pub fn take_ends(&mut self, options: &Options, input: &str, read: Vec<RowRead>) {
        let Some(declared) = self.input(options, input) else {
            return;
        };
        let id = declared.id;
        let picks = self.inputs.of(id);
        if !declared.chains || read.len() != picks.len() {
            return;
        }
        // the rows as the last read had them, in its order
        let before: Vec<(&ElementRef, RowRead)> = self
            .read
            .iter()
            .filter(|(i, _, _)| *i == id)
            .map(|(_, x, l)| (x, *l))
            .collect();
        let rows: Vec<_> = picks
            .iter()
            .zip(&read)
            .enumerate()
            .map(|(k, (p, r))| {
                // what was read of a row holds while the row above it is the
                // one above it then: a row taken out from between two leaves
                // the two apart until a build reads them
                let at = before.iter().position(|(x, _)| **x == p.at);
                let last = match at {
                    Some(j) if k == 0 || (j > 0 && *before[j - 1].0 == picks[k - 1].at) => {
                        before[j].1
                    }
                    _ => RowRead::default(),
                };
                (
                    id,
                    p.at.clone(),
                    RowRead {
                        ends: r.ends,
                        ..last
                    },
                )
            })
            .collect();
        self.read.retain(|(i, _, _)| *i != id);
        self.read.extend(rows);
        if self.told.is_none() {
            self.told = self.fork_in(options, id).map(|w| (id, w));
        }
    }

    /// What to say of three or more of `input`'s curves meeting at one point,
    /// none joined there: which is whose to say (`skinned::curves_of`).
    fn fork_in(&self, options: &Options, input: &'static str) -> Option<cad_words::Text> {
        let picks = self.inputs.of(input);
        let curves = self.curve_rows(options, input);
        let ends: Vec<Option<_>> = picks
            .iter()
            .map(|p| {
                self.read
                    .iter()
                    .find(|(i, r, _)| *i == input && *r == p.at)
                    .and_then(|(_, _, read)| read.ends)
            })
            .collect();
        for (k, end) in ends.iter().enumerate() {
            let Some(e) = *end else { continue };
            for point in [e.0, e.1] {
                let here: Vec<usize> = ends
                    .iter()
                    .enumerate()
                    .filter(|(_, x)| x.is_some_and(|x| ends_touch((point, point, e.2), x)))
                    .map(|(j, _)| j)
                    .collect();
                let mut numbers: Vec<usize> = here.iter().map(|j| curves[*j].curve + 1).collect();
                numbers.dedup();
                if here.len() >= 3 && numbers.len() == here.len() && here.contains(&k) {
                    let (last, rest) = numbers.split_last()?;
                    let rest: Vec<String> = rest.iter().map(ToString::to_string).collect();
                    return Some(words::curves_join_and_last_meet_at(
                        &rest.join(cad_words::app::LIST_SEPARATOR.text()),
                        &last,
                    ));
                }
            }
        }
        None
    }

    /// The rows of `input` lit apart: the one selected, its whole curve if it
    /// is the first row of one (that is the curve a click on it selects).
    pub fn chosen_rows(&self, options: &Options, input: &str) -> std::ops::Range<usize> {
        let Some(declared) = self.input(options, input) else {
            return 0..0;
        };
        let Some(k) = self
            .selected
            .as_ref()
            .filter(|(i, _)| *i == declared.id)
            .and_then(|(_, at)| self.inputs.of(declared.id).iter().position(|p| p.at == *at))
        else {
            return 0..0;
        };
        if declared.chains
            && let Some(row) = self.curve_rows(options, declared.id).get(k)
            && row.head == k
        {
            return row.span();
        }
        k..k + 1
    }

    /// The picks of the row the pointer is on: one, or a folded row's whole
    /// curve; none once its pick has gone.
    pub fn pointed_picks(&self, options: &Options) -> &[Pick] {
        let Some((input, at)) = &self.pointed else {
            return &[];
        };
        let picks = self.inputs.of(input);
        let Some(k) = picks.iter().position(|p| p.at == *at) else {
            return &[];
        };
        if self.is_folded(input, at)
            && let Some(row) = self.curve_rows(options, input).get(k)
            && row.head == k
        {
            return &picks[row.span()];
        }
        &picks[k..k + 1]
    }

    /// The curve the next pick into `input` joins, the row selected being of
    /// it: its number, from 0, and its last row. What selecting a row asks for.
    pub fn joining(&self, options: &Options, input: &str) -> Option<(usize, usize)> {
        let declared = self.input(options, input)?;
        if !declared.chains {
            return None;
        }
        let (_, at) = self.selected.as_ref().filter(|(i, _)| *i == declared.id)?;
        let picks = self.inputs.of(declared.id);
        let k = picks.iter().position(|p| p.at == *at)?;
        if !chainable(&picks[k]) {
            return None;
        }
        let row = *self.curve_rows(options, declared.id).get(k)?;
        Some((row.curve, row.span().end - 1))
    }

    /// The pick just put last in `input` joins the curve whose last row is
    /// `after`: its place under that row, said to run on from it. Nothing if
    /// it cannot be part of a curve.
    pub fn join_last(&mut self, input: &'static str, after: usize) {
        let mut picks = self.inputs.of(input).to_vec();
        if picks.last().is_none_or(|p| !chainable(p)) {
            return;
        }
        let Some(p) = picks.pop() else { return };
        let at = p.at.clone();
        picks.insert((after + 1).min(picks.len()), p);
        self.inputs.set(input, picks);
        self.joined.retain(|(i, r, _)| !(*i == input && *r == at));
        self.joined.push((input, at, true));
    }

    /// The pick just put last in `input` does not touch curve `curve` (from 0),
    /// which the row selected had it join: it stays where any pick goes, said
    /// under the box, and nothing waits to join any more.
    pub fn not_joined(&mut self, input: &'static str, curve: usize) {
        self.told = Some((input, words::that_does_not_touch_curve_curve(&(curve + 1))));
        self.selected = None;
    }

    /// Whether the curve of first row `at` is folded to one row.
    pub fn is_folded(&self, input: &str, at: &ElementRef) -> bool {
        self.folded.iter().any(|(i, r)| *i == input && r == at)
    }

    /// Whether pick `at` takes the other of the two faces beside it.
    pub fn other_face_of(&self, input: &str, at: &ElementRef) -> bool {
        self.other_face.iter().any(|(i, r)| *i == input && r == at)
    }

    /// Entry `index` of `input` takes the other face beside it, or back
    /// (`feature.pick_other_face`); `false` if there is no such entry.
    pub fn toggle_other_face(&mut self, options: &Options, input: &str, index: usize) -> bool {
        let Some(declared) = self.input(options, input) else {
            return false;
        };
        let Some(p) = self.inputs.of(input).get(index) else {
            return false;
        };
        let at = p.at.clone();
        if self.other_face_of(declared.id, &at) {
            self.other_face
                .retain(|(i, r)| !(*i == declared.id && *r == at));
        } else {
            self.other_face.push((declared.id, at));
        }
        true
    }

    /// Pick `at` of `input`'s own choice, if set.
    pub fn each_of(&self, input: &str, at: &ElementRef) -> Option<&'static str> {
        self.each
            .iter()
            .find(|(i, r, _)| *i == input && r == at)
            .map(|(_, _, v)| *v)
    }

    /// Entry `index` of `input` has its own choice `value` now
    /// (`feature.pick_option`); `false` if it had it, or no such choice.
    pub fn set_each(&mut self, options: &Options, input: &str, index: usize, value: &str) -> bool {
        let Some(declared) = self.input(options, input) else {
            return false;
        };
        let Some(each) = declared.each else {
            return false;
        };
        let Some(choice) = each.choices.iter().find(|c| c.id == value) else {
            return false;
        };
        let Some(p) = self.inputs.of(input).get(index) else {
            return false;
        };
        // a pick its input gives no choice (a fill's sketch curve, beside no
        // face, only touches) never holds one, whatever set them all
        if each.on.check(&p.element).is_err() {
            return false;
        }
        let at = p.at.clone();
        if self.each_of(declared.id, &at) == Some(choice.id) {
            return false;
        }
        self.each
            .retain(|(i, r, _)| !(*i == declared.id && *r == at));
        self.each.push((declared.id, at, choice.id));
        true
    }

    /// What the app knows of pick `at` beyond the build: lost, and why.
    pub fn lost_of(&self, at: &ElementRef) -> Option<&crate::picks::Verdict> {
        self.lost.iter().find(|(r, _)| r == at).map(|(_, s)| s)
    }

    /// The regions `input` holds that their sketches lost, in its order.
    pub fn lost_regions(&self, input: &str) -> impl Iterator<Item = &Pick> {
        self.inputs
            .of(input)
            .iter()
            .filter(|p| p.element == Element::Region && self.lost_of(&p.at).is_some())
    }

    /// The picks of `input` whose profile is all gone, in its order: a face or
    /// an edge the part no longer has (one edge of a curve of several too, a
    /// curve with a gap being another), and a region its sketch lost with
    /// nothing else of that sketch held (a sketch's regions are one profile).
    pub fn profiles_gone(&self, input: &str) -> impl Iterator<Item = &Pick> {
        let picks = self.inputs.of(input);
        picks.iter().filter(move |gone| {
            let held = |p: &Pick| p.at.object == gone.at.object && self.lost_of(&p.at).is_none();
            self.lost_of(&gone.at).is_some()
                && (gone.element != Element::Region || !picks.iter().any(held))
        })
    }

    /// The × on entry `index` of `input`.
    pub fn remove(&mut self, input: &str, index: usize) -> bool {
        let mut picks = self.inputs.of(input).to_vec();
        if index >= picks.len() {
            return false;
        }
        let gone = picks.remove(index);
        self.row_gone(input, &picks, index, &gone.at);
        self.inputs.set(input, picks);
        true
    }

    /// A row left `input`, `picks` being what is left and `index` where it was:
    /// no longer selected or folded, and the row now in its place has a new row
    /// above it, so what was said of the two old ones no longer holds.
    fn row_gone(&mut self, input: &str, picks: &[Pick], index: usize, gone: &ElementRef) {
        self.unselect(input, gone);
        self.folded.retain(|(i, r)| !(*i == input && r == gone));
        self.joined.retain(|(i, r, _)| !(*i == input && r == gone));
        if let Some(next) = picks.get(index) {
            self.joined
                .retain(|(i, r, said)| !(*i == input && *r == next.at && *said));
        }
    }

    /// A click on entry `index` of `input`'s row: selected, lit apart in
    /// the view; a click on it again, not. In a box of curves the next pick
    /// joins the curve of the row selected, so clicks go to that box; and a
    /// click on the first row of a curve of several folds or unfolds it.
    pub fn select(&mut self, options: &Options, input: &str, index: usize) -> bool {
        let Some(declared) = self.input(options, input) else {
            return false;
        };
        let Some(p) = self.inputs.of(input).get(index) else {
            return false;
        };
        let at = p.at.clone();
        self.told = None;
        if declared.chains
            && self
                .curve_rows(options, declared.id)
                .get(index)
                .is_some_and(|r| r.head == index && r.rows > 1)
        {
            if self.is_folded(declared.id, &at) {
                self.folded
                    .retain(|(i, r)| !(*i == declared.id && *r == at));
            } else {
                self.folded.push((declared.id, at.clone()));
            }
        }
        let was = self.selected.take();
        if was.as_ref() != Some(&(declared.id, at.clone())) {
            self.selected = Some((declared.id, at));
            if declared.chains {
                self.active = Some(declared.id);
            }
        }
        true
    }

    /// `count` entries of `input` from `from` dragged to `to` (the first's
    /// index once they are there; a curve folded to one row goes whole), where
    /// its order is the build's: the rest close up behind them. Elsewhere
    /// nothing moves.
    pub fn move_pick(
        &mut self,
        options: &Options,
        input: &str,
        from: usize,
        count: usize,
        to: usize,
    ) -> bool {
        if !self.input(options, input).is_some_and(|i| i.ordered) {
            return false;
        }
        let mut picks = self.inputs.of(input).to_vec();
        if count == 0 || from + count > picks.len() || to + count > picks.len() || from == to {
            return false;
        }
        let moved: Vec<Pick> = picks.drain(from..from + count).collect();
        for (j, p) in moved.into_iter().enumerate() {
            picks.insert(to + j, p);
        }
        self.inputs.set(input, picks);
        true
    }

    /// Clicks go into `input` now (a click on its box).
    pub fn activate(&mut self, options: &Options, input: &str) -> bool {
        match self.input(options, input) {
            Some(i) if self.active != Some(i.id) => {
                self.active = Some(i.id);
                true
            }
            _ => false,
        }
    }

    /// Tab: clicks go into the next input; `false` with one input only.
    pub fn tab(&mut self, options: &Options) -> bool {
        if self.tool.inputs_now(options).nth(1).is_none() {
            return false;
        }
        let from = self.active.unwrap_or_default();
        self.active = self.tool.next_input(options, from);
        true
    }

    /// The options changed from `before` to `after`: the inputs gone drop
    /// their picks; clicks go where `Tool::option_changed` says.
    pub fn options_changed(&mut self, before: &Options, after: &Options) {
        let changed = self
            .tool
            .option_changed(before, after, &mut self.inputs, self.active);
        self.active = changed.active;
        for of in [&mut self.selected, &mut self.pointed] {
            of.take_if(|(input, _)| changed.dropped.contains(input));
        }
    }

    /// The input clicks go into, as it is now: the active one if it still
    /// exists, else the first.
    pub fn active_now(&self, options: &Options) -> Option<&'static Input> {
        self.active
            .and_then(|a| self.input(options, a))
            .or_else(|| self.tool.inputs_now(options).next())
    }

    /// Each input's status now (`Input::status`).
    pub fn statuses(&self, options: &Options) -> Vec<(&'static str, Status)> {
        self.tool.statuses(options, &self.live())
    }

    /// Some input still wants picks: the tool waits, building nothing.
    pub fn waiting(&self, options: &Options) -> bool {
        self.tool.first_wanting(options, &self.live()).is_some()
    }

    /// What to click: the active input's prompt while it wants picks,
    /// else the first input's that does (the box and the status bar say
    /// the same).
    pub fn prompt(&self, options: &Options) -> Option<cad_words::Msg> {
        self.tool.prompt(options, self.active, &self.live())
    }

    /// Its picks but those lost (an edit's, listed, never built): what
    /// counts towards what each input has, so a box holding only lost
    /// picks waits for new ones.
    pub fn live(&self) -> std::borrow::Cow<'_, Inputs> {
        if self.lost.is_empty() {
            return std::borrow::Cow::Borrowed(&self.inputs);
        }
        let mut live = self.inputs.clone();
        let ids: Vec<String> = self.inputs.ids().map(str::to_owned).collect();
        for id in ids {
            let picks: Vec<Pick> = self
                .inputs
                .of(&id)
                .iter()
                .filter(|p| self.lost_of(&p.at).is_none())
                .cloned()
                .collect();
            live.set(&id, picks);
        }
        std::borrow::Cow::Owned(live)
    }

    /// Every pick of the inputs that exist now and are lit (`Shows::Lit`),
    /// each with whether it is the entry selected: what the view lights.
    /// An input's that shows faint (what the tool takes away,
    /// `Shows::Faint`) is not lit, but for the entry selected.
    pub fn lit<'a>(&'a self, options: &'a Options) -> impl Iterator<Item = (&'a Pick, bool)> + 'a {
        self.lit_in(options).map(|(_, p, selected)| (p, selected))
    }

    /// [`lit`](Self::lit), each pick with its input's place among the
    /// tool's inputs, its box's: what says its colour in the view and on
    /// the box's dots (`cad.pick_inputs`, `input_slot`).
    pub fn lit_in<'a>(
        &'a self,
        options: &'a Options,
    ) -> impl Iterator<Item = (usize, &'a Pick, bool)> + 'a {
        let faint = self
            .shown_in(options, cad_tools::Shows::Faint)
            .filter(|(_, _, selected)| *selected);
        self.shown_in(options, cad_tools::Shows::Lit).chain(faint)
    }

    /// Input `id`'s place among the tool's inputs, as `lit_in` gives it.
    pub fn input_slot(&self, id: &str) -> usize {
        self.tool
            .inputs
            .iter()
            .position(|i| i.id == id)
            .unwrap_or(0)
    }

    /// The picks of the inputs that exist now and show as `shows` (Delete
    /// Face's faces, outlined where they were: `Shows::Removed`), each with
    /// whether it is the entry selected.
    pub fn shown<'a>(
        &'a self,
        options: &'a Options,
        shows: cad_tools::Shows,
    ) -> impl Iterator<Item = (&'a Pick, bool)> + 'a {
        self.shown_in(options, shows)
            .map(|(_, p, selected)| (p, selected))
    }

    /// [`shown`](Self::shown), each pick with its box's place (`lit_in`).
    fn shown_in<'a>(
        &'a self,
        options: &'a Options,
        shows: cad_tools::Shows,
    ) -> impl Iterator<Item = (usize, &'a Pick, bool)> + 'a {
        let inputs = self
            .tool
            .inputs_now(options)
            .filter(move |i| i.shows == shows);
        inputs.flat_map(move |i| {
            let slot = self.input_slot(i.id);
            let chosen = self.chosen_rows(options, i.id);
            self.inputs
                .of(i.id)
                .iter()
                .enumerate()
                .map(move |(k, p)| (slot, p, chosen.contains(&k)))
        })
    }

    /// Whether what it takes away shows faint (`Shows::Faint`), there to
    /// click back: an input that exists now says so.
    pub fn shows_faint(&self, options: &Options) -> bool {
        self.tool
            .inputs_now(options)
            .any(|i| i.shows == cad_tools::Shows::Faint)
    }

    /// The sketches its picks are of (a sketch picked whole, a region,
    /// curve or point of one): seen through the model while it runs.
    pub fn uses(&self, options: &Options) -> BTreeSet<ObjectName> {
        self.lit(options)
            .filter_map(|(p, _)| sketch_of(p).cloned())
            .collect()
    }

    /// The sketches it is built from: profiles, paths, guides, an axis. One
    /// that only says which way (a pattern's direction) is none of them: its
    /// sizes make nothing here.
    pub fn built_from(&self, options: &Options) -> BTreeSet<ObjectName> {
        self.lit_in(options)
            .filter(|(slot, _, _)| {
                self.tool
                    .inputs
                    .get(*slot)
                    .is_none_or(|i| i.set != cad_tools::Picks::DIRECTION)
            })
            .filter_map(|(_, p, _)| sketch_under(p).cloned())
            .collect()
    }

    /// Notes the sketches its picks are of now among those it keeps
    /// showing (`kept`): after every change to its picks.
    pub fn keep_sketches(&mut self, options: &Options) {
        let now = self.uses(options);
        self.kept.extend(now);
    }

    /// Whether `sketch` is one it uses or used while it ran: drawn and
    /// clickable while it runs.
    pub fn keeps(&self, options: &Options, sketch: &ObjectName) -> bool {
        self.kept.contains(sketch) || self.lit(options).any(|(p, _)| sketch_of(p) == Some(sketch))
    }

    /// Takes what an earlier change lost out of every input (`gone`).
    pub fn forget(&mut self, gone: &ElementRef) {
        let ids: Vec<String> = self.inputs.ids().map(str::to_owned).collect();
        for id in ids {
            let mut picks = self.inputs.of(&id).to_vec();
            let before = picks.len();
            picks.retain(|p| &p.at != gone);
            if picks.len() != before {
                self.inputs.set(&id, picks);
            }
        }
        for of in [&mut self.selected, &mut self.pointed] {
            of.take_if(|(_, at)| at == gone);
        }
    }

    /// Its row goes: selected no more, and no more under the pointer, which
    /// leaves no row that is not there.
    fn unselect(&mut self, input: &str, at: &ElementRef) {
        for of in [&mut self.selected, &mut self.pointed] {
            of.take_if(|(i, s)| *i == input && s == at);
        }
    }
}

/// [`sketch_of`], and the 3D sketch a pick is a curve of, which is taken as an
/// edge of it.
pub(crate) fn sketch_under(p: &Pick) -> Option<&ObjectName> {
    match p.element {
        Element::Edge(_) if p.owner.as_ref() == Some(&p.at.object) => Some(&p.at.object),
        _ => sketch_of(p),
    }
}

/// The sketch a pick is of: a sketch picked whole, a region, curve or
/// point of one (a 3D curve's owner is its own object, no sketch, which
/// `is_sketch` tells apart where it matters).
fn sketch_of(p: &Pick) -> Option<&ObjectName> {
    match p.element {
        Element::Sketch => Some(&p.at.object),
        Element::Region | Element::SketchPoint { .. } | Element::Curve { .. } => p.owner.as_ref(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_tools::{BOUNDARY, FaceFacts, LOFT};

    fn sketch(name: &str) -> Pick {
        Pick::whole(Element::Sketch, name)
    }

    fn region(sketch: &str, n: usize) -> Pick {
        Pick::new(Element::Region, sketch, format!("Region{n}")).on(sketch)
    }

    fn edge(n: usize) -> Pick {
        Pick::new(Element::Edge(None), "Part", format!("Edge{n}"))
    }

    /// Direction 1 of a Boundary holding `n` edges, each read as curve `read[k]`.
    fn curves(n: usize, read: &[u32]) -> (OnContract, Options) {
        let o = BOUNDARY.defaults();
        let mut on = OnContract::new(&BOUNDARY, &o);
        for k in 1..=n {
            on.toggle(&o, "first", edge(k));
        }
        let rows = read
            .iter()
            .map(|s| RowRead {
                section: Some(*s),
                ..RowRead::default()
            })
            .collect();
        on.take_read(&o, "first", rows);
        (on, o)
    }

    fn heads(on: &OnContract, o: &Options) -> Vec<(usize, usize, usize)> {
        on.curve_rows(o, "first")
            .iter()
            .map(|r| (r.curve, r.head, r.rows))
            .collect()
    }

    /// The Origin or a plane selected beside a region does not refuse the region;
    /// alone, or with an edge no profile takes, it is refused as it was.
    #[test]
    fn a_datum_selected_beside_a_profile_is_left_out() {
        use cad_tools::EXTRUDE;
        let o = EXTRUDE.defaults();
        let origin = Pick::whole(Element::Point, "Origin");
        let plane = Pick::whole(Element::Plane, "XY_Plane");
        let filled = |picks: &[Pick]| OnContract::filled_past_datums(&EXTRUDE, &o, picks);
        let refused = |each: &[Fill]| each.iter().any(|f| matches!(f, Fill::Refused(_)));
        let (on, each) = filled(&[origin.clone(), region("Sketch1", 1), plane]);
        assert!(!refused(&each), "{each:?}");
        assert_eq!(on.inputs.of("profile"), [region("Sketch1", 1)]);
        assert!(refused(&filled(&[origin.clone()]).1));
        assert!(refused(
            &filled(&[region("Sketch1", 1), Pick::whole(Element::Body, "Body")]).1
        ));
    }

    /// A box of curves reads down as curves, as the build read them; what was
    /// said of a row wins over that, one way or the other.
    #[test]
    fn rows_fall_into_curves_as_read_and_as_said() {
        let (mut on, o) = curves(5, &[0, 0, 0, 1, 2]);
        assert_eq!(
            heads(&on, &o),
            [(0, 0, 3), (0, 0, 3), (0, 0, 3), (1, 3, 1), (2, 4, 1)]
        );
        assert!(on.set_joined(&o, "first", 2, false), "split under row 2");
        assert_eq!(heads(&on, &o)[2], (1, 2, 1));
        assert!(on.set_joined(&o, "first", 3, true), "row 4 onto row 3");
        assert_eq!(heads(&on, &o)[3], (1, 2, 2));
        assert_eq!(heads(&on, &o)[4], (2, 4, 1));
    }

    /// The rows of one curve come together in the box, the first of each
    /// keeping its order; a join said that the build could not keep goes, said
    /// under the box, and what waited to join stops.
    #[test]
    fn read_rows_gather_and_a_join_that_cannot_hold_is_said() {
        let (on, o) = curves(3, &[0, 1, 0]);
        assert_eq!(names(&on, "first"), ["PartEdge1", "PartEdge3", "PartEdge2"]);
        assert_eq!(heads(&on, &o)[1], (0, 0, 2));

        let (mut on, o) = curves(2, &[0, 1]);
        on.select(&o, "first", 0);
        on.set_joined(&o, "first", 1, true);
        let rows = vec![
            RowRead {
                section: Some(0),
                ..RowRead::default()
            },
            RowRead {
                section: Some(1),
                ..RowRead::default()
            },
        ];
        on.take_read(&o, "first", rows);
        assert_eq!(on.joined_of("first", &edge(2).at), None);
        assert!(on.told.as_ref().is_some_and(|(_, w)| w.contains("curve 1")));
        assert_eq!(on.selected, None);
        assert_eq!(heads(&on, &o)[1], (1, 1, 1));
    }

    /// A click on the first row of a curve of several folds it and selects it,
    /// its whole curve lit; again, neither. Any other row is selected alone.
    #[test]
    fn a_click_on_a_curves_first_row_folds_it_and_selects_it() {
        let (mut on, o) = curves(4, &[0, 0, 0, 1]);
        on.select(&o, "first", 0);
        assert!(on.is_folded("first", &edge(1).at));
        assert_eq!(on.chosen_rows(&o, "first"), 0..3);
        on.select(&o, "first", 0);
        assert!(!on.is_folded("first", &edge(1).at));
        assert_eq!(on.selected, None);

        on.select(&o, "first", 1);
        assert!(!on.is_folded("first", &edge(1).at), "only its first row");
        assert_eq!(on.chosen_rows(&o, "first"), 1..2);
        on.select(&o, "first", 3);
        assert!(
            !on.is_folded("first", &edge(4).at),
            "one row: nothing to fold"
        );
        assert_eq!(on.chosen_rows(&o, "first"), 3..4);
    }

    /// The row selected has the next pick join its curve, under its last row;
    /// taken in, it stays selected for the one after. Clicks go to its box.
    #[test]
    fn the_next_pick_joins_the_curve_of_the_row_selected() {
        let (mut on, o) = curves(3, &[0, 0, 1]);
        assert_eq!(on.joining(&o, "first"), None, "nothing selected");
        on.active = Some("second");
        on.select(&o, "first", 1);
        assert_eq!(on.active, Some("first"));
        assert_eq!(on.joining(&o, "first"), Some((0, 1)));
        assert_eq!(on.toggle(&o, "first", edge(9)), Toggled::In);
        on.join_last("first", 1);
        assert_eq!(
            names(&on, "first"),
            ["PartEdge1", "PartEdge2", "PartEdge9", "PartEdge3"]
        );
        assert_eq!(on.joined_of("first", &edge(9).at), Some(true));
        assert_eq!(heads(&on, &o)[2], (0, 0, 3));
        assert_eq!(on.joining(&o, "first"), Some((0, 2)));

        on.not_joined("first", 0);
        assert_eq!(on.selected, None);
        assert!(on.told.is_some());
    }

    /// A pick takes a missing one's place: the selected row's,
    /// else the first's; but a region of a sketch held is of that profile, and an
    /// edge that the row selected takes in is of its curve.
    #[test]
    fn a_pick_takes_the_place_of_a_missing_one() {
        let o = LOFT.defaults();
        let face = |n: &str| Pick::new(Element::Face(FaceFacts::UNKNOWN), "Part", n);
        let start = || {
            let mut on = OnContract::new(&LOFT, &o);
            let held = [
                face("LostFace1"),
                region("S", 1),
                face("LostFace2"),
                edge(1),
            ];
            for p in held {
                on.inputs.put("profiles", p);
            }
            for n in ["LostFace1", "LostFace2"] {
                on.lost.push((face(n).at, crate::picks::lost("missing")));
            }
            on
        };
        let mut on = start();
        on.toggle(&o, "profiles", sketch("T"));
        assert_eq!(
            names(&on, "profiles"),
            ["T", "SRegion1", "PartLostFace2", "PartEdge1"]
        );
        let mut on = start();
        on.select(&o, "profiles", 2);
        on.toggle(&o, "profiles", face("Face7"));
        assert_eq!(
            names(&on, "profiles"),
            ["PartLostFace1", "SRegion1", "PartFace7", "PartEdge1"]
        );
        assert_eq!(on.selected, None, "its row is gone");
        let mut on = start();
        on.toggle(&o, "profiles", region("S", 2));
        assert_eq!(names(&on, "profiles")[4], "SRegion2");
        let mut on = start();
        on.select(&o, "profiles", 3);
        on.toggle(&o, "profiles", edge(2));
        assert_eq!(names(&on, "profiles")[4], "PartEdge2");
        assert_eq!(on.profiles_gone("profiles").count(), 2);
    }

    /// Three curves meeting at a point are said to, with what to do; two are not,
    /// nor three once two of them are one.
    #[test]
    fn three_curves_at_one_point_are_said_until_two_are_joined() {
        let o = [0.0, 0.0, 0.0];
        let row = |section, end: [f64; 3]| RowRead {
            section: Some(section),
            joined: false,
            ends: Some((o, end, 10.0)),
        };
        let reads = vec![
            row(0, [10.0, 0.0, 0.0]),
            row(1, [0.0, 10.0, 0.0]),
            row(2, [0.0, 0.0, 10.0]),
        ];
        let (mut on, opts) = curves(3, &[0, 1, 2]);
        on.take_read(&opts, "first", reads.clone());
        let said = on
            .told
            .clone()
            .map(|(_, w)| w.english())
            .unwrap_or_default();
        assert!(said.starts_with("Curves 1, 2 and 3 meet"), "{said}");

        // what the engine reads once two of them are said to be one
        on.told = None;
        on.set_joined(&opts, "first", 1, true);
        on.take_read(
            &opts,
            "first",
            vec![
                row(0, [10.0, 0.0, 0.0]),
                row(0, [0.0, 10.0, 0.0]),
                row(1, [0.0, 0.0, 10.0]),
            ],
        );
        assert_eq!(on.told, None);

        let (mut on, opts) = curves(2, &[0, 1]);
        on.take_read(
            &opts,
            "first",
            vec![row(0, [10.0, 0.0, 0.0]), row(1, [0.0, 10.0, 0.0])],
        );
        assert_eq!(on.told, None, "two touching is no fork");
    }

    /// A row gone takes what was said of it and of the row now under the row
    /// above it; a curve folded moves whole.
    #[test]
    fn a_row_gone_leaves_nothing_said_and_a_folded_curve_moves_whole() {
        let (mut on, o) = curves(3, &[0, 1, 2]);
        on.set_joined(&o, "first", 2, true);
        assert!(on.remove("first", 1));
        assert_eq!(on.joined_of("first", &edge(3).at), None);

        let (mut on, o) = curves(4, &[0, 0, 1, 2]);
        assert!(on.move_pick(&o, "first", 0, 2, 2));
        assert_eq!(
            names(&on, "first"),
            ["PartEdge3", "PartEdge4", "PartEdge1", "PartEdge2"]
        );
        assert!(!on.move_pick(&o, "first", 3, 2, 0), "past the end");
    }

    fn names(on: &OnContract, input: &str) -> Vec<String> {
        on.inputs
            .of(input)
            .iter()
            .map(|p| format!("{}{}", p.at.object, p.at.element.as_str()))
            .collect()
    }

    /// A loft's profiles: a click puts a sketch in and takes it out
    /// again; a region of a sketch in whole takes its place, the whole
    /// sketch again its regions'; two are enough to build, one wants
    /// more and says so.
    #[test]
    fn clicks_go_in_and_out_and_parts_take_the_place_of_their_whole() {
        let o = LOFT.defaults();
        let mut on = OnContract::new(&LOFT, &o);
        assert_eq!(on.active, Some("profiles"));
        assert_eq!(
            on.prompt(&o).map(|m| m.english()),
            Some("Select two or more curves, regions, faces or chains of edges")
        );
        assert_eq!(on.toggle(&o, "profiles", sketch("S1")), Toggled::In);
        assert!(on.waiting(&o), "one profile wants another");
        assert_eq!(on.toggle(&o, "profiles", sketch("S2")), Toggled::In);
        assert!(!on.waiting(&o));
        assert_eq!(on.toggle(&o, "profiles", region("S1", 2)), Toggled::In);
        assert_eq!(names(&on, "profiles"), ["S1Region2", "S2"]);
        assert_eq!(on.toggle(&o, "profiles", region("S1", 3)), Toggled::In);
        assert_eq!(names(&on, "profiles"), ["S1Region2", "S2", "S1Region3"]);
        assert_eq!(on.toggle(&o, "profiles", sketch("S1")), Toggled::In);
        assert_eq!(names(&on, "profiles"), ["S1", "S2"]);
        assert_eq!(on.toggle(&o, "profiles", sketch("S2")), Toggled::Out);
        assert_eq!(names(&on, "profiles"), ["S1"]);
        // the guides' box and the bodies it reaches: Tab, and back
        assert!(on.tab(&o));
        assert_eq!(on.active, Some("guides"));
        assert!(on.tab(&o));
        assert_eq!(on.active, Some("only"));
        assert!(on.tab(&o));
        assert_eq!(on.active, Some("profiles"));
    }

    /// The entry selected stays on what it is when rows move, goes with
    /// it, and a click on it again unselects it; rows move only where the
    /// order is the build's, and lit says which pick is the one selected.
    #[test]
    fn the_selected_entry_follows_its_pick_and_rows_reorder() {
        let o = LOFT.defaults();
        let mut on = OnContract::new(&LOFT, &o);
        for s in ["S1", "S2", "S3"] {
            on.toggle(&o, "profiles", sketch(s));
        }
        assert!(on.select(&o, "profiles", 0));
        assert!(on.move_pick(&o, "profiles", 0, 1, 2));
        assert_eq!(names(&on, "profiles"), ["S2", "S3", "S1"]);
        let lit: Vec<(String, bool)> = on
            .lit(&o)
            .map(|(p, s)| (p.at.object.to_string(), s))
            .collect();
        assert_eq!(
            lit,
            [
                ("S2".into(), false),
                ("S3".into(), false),
                ("S1".into(), true)
            ]
        );
        assert!(!on.move_pick(&o, "profiles", 0, 1, 7), "no such row");
        // again: none selected
        assert!(on.select(&o, "profiles", 2));
        assert_eq!(on.selected, None);
        on.select(&o, "profiles", 1);
        assert!(on.remove("profiles", 1));
        assert_eq!(on.selected, None, "gone with its pick");
        assert_eq!(
            on.uses(&o).into_iter().collect::<Vec<_>>(),
            [ObjectName::from("S1"), ObjectName::from("S2")]
        );
    }

    /// An extrude's profile is of one sketch or a face: a region of
    /// another sketch, or a face, starts it over with that one.
    #[test]
    fn a_pick_of_another_sketch_starts_a_one_sketch_input_over() {
        let o = cad_tools::EXTRUDE.defaults();
        let mut on = OnContract::new(&cad_tools::EXTRUDE, &o);
        on.toggle(&o, "profile", sketch("S1"));
        on.toggle(&o, "profile", region("S1", 2));
        on.toggle(&o, "profile", region("S1", 3));
        assert_eq!(names(&on, "profile"), ["S1Region2", "S1Region3"]);
        on.toggle(&o, "profile", region("S2", 1));
        assert_eq!(names(&on, "profile"), ["S2Region1"]);
        let face =
            Pick::new(Element::Face(FaceFacts::found_flat(true)), "Part", "Face4").on("Body");
        on.toggle(&o, "profile", face);
        assert_eq!(names(&on, "profile"), ["PartFace4"]);
    }

    /// A fill's edge is no guide and a guide no edge: a pick another box
    /// holds is refused, saying which (as its own box did before); named afresh by a build, the picks keep their
    /// own choices and the selection.
    #[test]
    fn a_pick_in_one_box_is_refused_in_another_and_renames_keep_choices() {
        let o = cad_tools::VELAR.defaults();
        let mut on = OnContract::new(&cad_tools::VELAR, &o);
        let edge = |n: &str| Pick::new(Element::Edge(None), "Part", n);
        on.toggle(&o, "edges", edge("Edge3"));
        on.toggle(&o, "edges", edge("Edge4"));
        assert_eq!(
            on.toggle(&o, "guides", edge("Edge3")),
            Toggled::Elsewhere("Edges")
        );
        assert!(on.inputs.of("guides").is_empty());
        assert!(on.set_each(&o, "edges", 1, "tangent"));
        assert!(on.select(&o, "edges", 1));
        let named = |n: &str| ElementRef {
            object: "Pad".into(),
            element: cad_core::ids::ElementName(n.into()),
        };
        on.pointed = Some(("edges", on.inputs.of("edges")[1].at.clone()));
        on.rename("edges", [named("Edge7"), named("Edge8")]);
        assert_eq!(on.each_of("edges", &named("Edge8")), Some("tangent"));
        assert_eq!(on.selected, Some(("edges", named("Edge8"))));
        assert_eq!(on.pointed, Some(("edges", named("Edge8"))));
        assert_eq!(on.pointed_picks(&o), &on.inputs.of("edges")[1..]);
    }

    /// A selection made first fills the inputs in order; a face stands
    /// for itself in a loft's profiles.
    #[test]
    fn a_selection_made_first_fills_in_order() {
        let o = LOFT.defaults();
        let face = Pick::new(Element::Face(FaceFacts::UNKNOWN), "Part", "Face3").on("Body");
        let (on, each) = OnContract::filled(&LOFT, &o, &[sketch("S1"), face]);
        assert_eq!(each, [Fill::Into("profiles"), Fill::Into("profiles")]);
        assert_eq!(names(&on, "profiles"), ["S1", "PartFace3"]);
        assert!(!on.waiting(&o));
    }
}
