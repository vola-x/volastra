//! The contract: a tool declared once, its
//! inputs (each naming a set of what can be picked for it), params and
//! options; and the logic the app and the engine share on it: which
//! inputs exist under the options chosen, Tab's order, where a click goes,
//! what a selection made first fills, which prompt shows and what an
//! option change drops.
//!
//! Contracts are `const`s ([`crate::tools`]), so the compiler checks them
//! and both sides read the same declaration; [`crate::ALL`] lists them.

use crate::inputs::{Inputs, Pick};
use crate::picks::{Element, Filter, Picks, Refusal, Taken};
use crate::verdict::Status;
use cad_core::ids::ElementRef;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::ops::RangeInclusive;

/// A tool: what it takes, declared once.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    /// Its command (`cad-commands`' builtin), which starts it.
    pub id: &'static str,
    /// Raised when the engine must know the change (an input, param or
    /// option added, gone or meaning something else): `kernel.hello`
    /// lists the contracts an engine supports by id and version, and the
    /// app hides a tool whose version the engine does not support.
    pub version: u32,
    /// Its command's title, in title case: the panel's title names it.
    pub title: cad_words::Msg,
    /// In order: Tab's order, and the order a selection made before the
    /// tool starts fills them.
    pub inputs: &'static [Input],
    pub params: &'static [Param],
    pub options: &'static [Opt],
    /// How its panel lays them out: sections
    /// in order, each holding inputs' boxes, params' fields, options'
    /// controls and actions. None declared: a section per input, then
    /// one per choice, the switches together under Options
    /// (`Tool::layout`).
    pub sections: &'static [Section],
}

/// One input: what can be picked for it, how many, and what to say.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    /// What the build reads it by, and the protocol sends its picks by.
    pub id: &'static str,
    /// Its box's heading, sentence case.
    pub label: cad_words::Msg,
    /// A named set (`Picks::NAMED`), never one of its own.
    pub set: Picks,
    pub count: Count,
    /// What its picks must be together.
    pub rules: &'static [Rule],
    /// What to click, in the voice of the waiting texts: the empty box
    /// and the status bar say it.
    pub prompt: cad_words::Msg,
    /// None picked is enough (its count says how many once some are).
    pub optional: bool,
    /// It exists only while all of these hold (Cut's tool: Standard
    /// only). Two inputs may share an id under conditions that never hold
    /// together: the input is the same one, its picks kept across the
    /// change (Cut's bodies, two or more in Mutual).
    pub only: &'static [When],
    /// The inputs it takes clicks together with, in the order a click its
    /// set does not take tries them (Revolve's profile and axis: a region
    /// is the profile's, a line the axis's, whichever box is ringed).
    pub together: &'static [&'static str],
    /// Its picks' order is the build's (a loft's profiles, a boundary's
    /// curves): its box's rows are dragged to reorder them
    /// (`feature.move_pick`). Elsewhere order means nothing and the rows
    /// stay as picked.
    pub ordered: bool,
    /// What its box says under its picks while it has some and still
    /// wants more ("Click another sketch, region or face"); none, its
    /// count's sentence.
    pub more: cad_words::Msg,
    /// The keys card's line for a click while it takes them ("Add or
    /// remove a profile").
    pub click: cad_words::Msg,
    /// Picked once the tool runs, never filled from a selection made
    /// before it starts (what an extrude's end stops at: a face selected
    /// first is its profile).
    pub after: bool,
    /// How its rows and the view mark its picks.
    pub mark: Mark,
    /// Once it has what it needs, clicks go on to the first input still
    /// wanting picks (a revolve's or a sweep's profile, then its axis or
    /// path); elsewhere they stay in its box (a loft's profiles).
    pub moves_on: bool,
    /// `false`: shown greyed, "Not built yet", its prompt in its tooltip,
    /// taking nothing (a sweep's guide curves), until it
    /// does something; no input of the tool's logic (`Tool::inputs_now`).
    pub built: bool,
    /// Not `built` and not shown either: the engine still reads its picks
    /// from a saved feature, the panel, clicks and scripts know nothing of it
    /// (Shell's `follow`).
    pub shelved: bool,
    /// A choice each of its picks has of its own (how a boundary or a
    /// fill meets the face beside each model edge), under its row.
    pub each: Option<Each>,
    /// What its empty box says where none is a choice ("Every piece is
    /// kept, each a body"); none, the frame's.
    pub none: cad_words::Msg,
    /// How the view shows its picks while the tool runs.
    pub shows: Shows,
    /// Several of its picks can be one curve: a row says
    /// whether it runs on from the one before it, the engine reading it where
    /// nothing was said.
    pub chains: bool,
    /// What another box holds it may hold too: it says which bodies the tool
    /// reaches (`only`) and uses nothing of them, so a boss that ends at a
    /// body can merge into that body alone.
    pub shared: bool,
}

/// How the view shows an input's picks while its tool runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shows {
    /// Lit in the selection's colour, as every pick is.
    #[default]
    Lit,
    /// Outlined where they were: what the tool takes away (Delete Face's
    /// faces), which lit would hide the opening its result has there.
    Removed,
    /// As its preview builds them, not lit: what the tool reshapes whole
    /// (a Cut's bodies, shown as their pieces, the deleted ones faint),
    /// which lit would hide.
    AsBuilt,
    /// Faint, not lit: what the tool takes away whole (a Delete Body's
    /// bodies), over the part without them, there to click back; the
    /// entry selected in its box still lights apart.
    Faint,
}

/// A choice each pick of an input has of its own (`Input::each`): its
/// id (the word `feature.pick_option` sets), its choices, the first the
/// start, and the picks that have it (a set: a model edge has a face
/// beside it, a sketch's curve none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Each {
    pub id: &'static str,
    pub choices: &'static [Choice],
    pub on: Picks,
}

/// How an input's rows (and the view) mark its picks: a plain dot, a
/// number in pick order (a fill's edges, numbered alike in the view), or
/// a guide's number on a square in the guides' colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mark {
    #[default]
    Dot,
    Numbered,
    Guide,
    /// A boundary's Direction 1 and 2, each in its colour.
    First,
    Second,
}

impl Input {
    /// An input of `set`, `count` of it; a prompt follows.
    pub const fn new(id: &'static str, label: cad_words::Msg, set: Picks, count: Count) -> Self {
        Self {
            id,
            label,
            set,
            count,
            rules: &[],
            prompt: cad_words::app::EMPTY,
            optional: false,
            only: &[],
            together: &[],
            ordered: false,
            more: cad_words::app::EMPTY,
            click: cad_words::app::EMPTY,
            after: false,
            mark: Mark::Dot,
            moves_on: false,
            built: true,
            shelved: false,
            each: None,
            none: cad_words::app::EMPTY,
            shows: Shows::Lit,
            chains: false,
            shared: false,
        }
    }

    /// What another box holds it may hold too.
    pub const fn shared(mut self) -> Self {
        self.shared = true;
        self
    }

    /// What its empty box says while none is picked, where none is a
    /// choice.
    pub const fn none(mut self, none: cad_words::Msg) -> Self {
        self.none = none;
        self
    }

    /// How the view shows its picks.
    pub const fn shows(mut self, shows: Shows) -> Self {
        self.shows = shows;
        self
    }

    /// Each of its picks has a choice of its own.
    pub const fn each(mut self, each: Each) -> Self {
        self.each = Some(each);
        self
    }

    /// Its rows marked so (`Mark`).
    pub const fn chains(mut self) -> Self {
        self.chains = true;
        self
    }

    pub const fn marked(mut self, mark: Mark) -> Self {
        self.mark = mark;
        self
    }

    /// Picked once the tool runs, never from a selection made first.
    /// Once it has what it needs, clicks go on to the next box wanting
    /// picks.
    pub const fn moves_on(mut self) -> Self {
        self.moves_on = true;
        self
    }

    /// Shown greyed, "Not built yet", until it does something.
    pub const fn not_built(mut self) -> Self {
        self.built = false;
        self
    }

    /// Set aside: not shown, its code kept.
    pub const fn shelved(mut self) -> Self {
        self.built = false;
        self.shelved = true;
        self
    }

    pub const fn after(mut self) -> Self {
        self.after = true;
        self
    }

    /// Its picks' order is the build's: its rows reorder by drag.
    pub const fn ordered(mut self) -> Self {
        self.ordered = true;
        self
    }

    /// What its box says while it has some picks and wants more.
    pub const fn more(mut self, more: cad_words::Msg) -> Self {
        self.more = more;
        self
    }

    /// The keys card's line for a click into it.
    pub const fn click(mut self, click: cad_words::Msg) -> Self {
        self.click = click;
        self
    }

    pub const fn prompt(mut self, prompt: cad_words::Msg) -> Self {
        self.prompt = prompt;
        self
    }

    pub const fn rules(mut self, rules: &'static [Rule]) -> Self {
        self.rules = rules;
        self
    }

    pub const fn optional(mut self) -> Self {
        self.optional = true;
        self
    }

    pub const fn only(mut self, only: &'static [When]) -> Self {
        self.only = only;
        self
    }

    pub const fn together(mut self, with: &'static [&'static str]) -> Self {
        self.together = with;
        self
    }

    /// Whether it has room for one more beside `held`.
    pub fn has_room(&self, held: usize) -> bool {
        self.count.most().is_none_or(|most| held < most as usize)
    }

    /// What its picks say as a whole (2.5): enough, or how they fall short,
    /// by its count first, then its rules in order, with the sentence.
    pub fn status(&self, picks: &[Pick]) -> Status {
        let have = u32::try_from(picks.len()).unwrap_or(u32::MAX);
        if picks.is_empty() && self.optional {
            return Status::OK;
        }
        let least = self.count.least();
        if have < least {
            return Status::short(least - have);
        }
        if let Some(most) = self.count.most()
            && have > most
        {
            return Status::over(most, have);
        }
        for rule in self.rules {
            if let Some(verdict) = crate::rules::broken(*rule, self.set, picks) {
                return Status::rule(*rule, verdict);
            }
        }
        Status::OK
    }
}

/// How many picks an input takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Count {
    One,
    AtLeast(u32),
    Range(RangeInclusive<u32>),
}

impl Count {
    /// The fewest it needs (not optional).
    pub fn least(&self) -> u32 {
        match self {
            Count::One => 1,
            Count::AtLeast(n) => *n,
            Count::Range(r) => *r.start(),
        }
    }

    /// The most it takes, if bounded.
    pub fn most(&self) -> Option<u32> {
        match self {
            Count::One => Some(1),
            Count::AtLeast(_) => None,
            Count::Range(r) => Some(*r.end()),
        }
    }
}

/// What an input's picks must be together. Each is checked on what is
/// known of the picks ([`Pick`]); what is not known (an edge's ends the
/// app has not got) leaves the rule open, and the engine, knowing,
/// decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rule {
    /// Faces, edges and vertices of one body. Broken: too many.
    SameBody,
    /// Regions, curves and points of one sketch. Broken: too many.
    SameSketch,
    /// No two standing for the same thing (two faces of one body where a
    /// face stands for its body). Broken: too many.
    Distinct,
    /// Edges and curves that run end to end, in any order. A gap: needs
    /// more; a branch: too many.
    EndToEnd,
    /// End to end and closed, a loop (a fill's edges round its hole).
    /// Open: needs more.
    Closed,
    /// In one plane. Broken: too many.
    Coplanar,
}

/// A value typed or dragged: its kind gives its unit.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    /// What the build reads it by; the spec path an expression binds.
    pub id: &'static str,
    /// Its field's label, sentence case.
    pub label: cad_words::Msg,
    pub kind: ParamKind,
    /// In its unit (mm, degrees, a whole number).
    pub default: f64,
    /// Smallest and largest, inclusive, of its size (its sign, where it
    /// has one, is a way: a minus typed turns it, Reverse does).
    pub range: Option<(f64, f64)>,
    /// What drags it in the view: one of the shared gizmos,
    /// never a tool's own.
    pub handle: Option<Handle>,
    /// The tool's main value: its field the panel's top row, what digits
    /// typed straight away go into (an extrude's distance).
    pub main: bool,
    /// Where its gizmo sits.
    pub place: Place,
    /// Its gizmo runs the other way from this param's (Direction 2's
    /// arrow from Direction 1's).
    pub against: Option<&'static str>,
    /// Values offered as buttons, each choice's id its number: one is lit
    /// while the value is its, none between them (a surface's tension,
    /// dragged in the view for the rest). They are its row in the panel, in
    /// place of a field.
    pub presets: &'static [Choice],
    /// It exists only while all of these hold.
    pub only: &'static [When],
}

impl Param {
    pub const fn length(id: &'static str, label: cad_words::Msg, default: f64) -> Self {
        Self::new(id, label, ParamKind::Length, default)
    }

    pub const fn angle(id: &'static str, label: cad_words::Msg, default: f64) -> Self {
        Self::new(id, label, ParamKind::Angle, default)
    }

    pub const fn factor(id: &'static str, label: cad_words::Msg, default: f64) -> Self {
        Self::new(id, label, ParamKind::Factor, default)
    }

    pub const fn count(id: &'static str, label: cad_words::Msg, default: f64) -> Self {
        Self::new(id, label, ParamKind::Count, default)
    }

    const fn new(id: &'static str, label: cad_words::Msg, kind: ParamKind, default: f64) -> Self {
        Self {
            id,
            label,
            kind,
            default,
            range: None,
            handle: None,
            main: false,
            place: Place::Preview,
            against: None,
            presets: &[],
            only: &[],
        }
    }

    /// Offered as buttons, `presets` its values (`Param::presets`).
    pub const fn presets(mut self, presets: &'static [Choice]) -> Self {
        self.presets = presets;
        self
    }

    /// Its value held to its range, where it has one.
    pub fn held(&self, value: f64) -> f64 {
        match self.range {
            Some((least, most)) => value.clamp(least, most),
            None => value,
        }
    }

    /// The tool's main value: what digits typed in the view go to, at the
    /// panel's top, or in the section that lists it with the values it goes
    /// with (Scale's factor).
    pub const fn main(mut self) -> Self {
        self.main = true;
        self
    }

    /// Its gizmo sits on `place`.
    pub const fn at(mut self, place: Place) -> Self {
        self.place = place;
        self
    }

    /// Its gizmo runs the other way from `param`'s.
    pub const fn against(mut self, param: &'static str) -> Self {
        self.against = Some(param);
        self
    }

    pub const fn range(mut self, least: f64, most: f64) -> Self {
        self.range = Some((least, most));
        self
    }

    pub const fn handle(mut self, handle: Handle) -> Self {
        self.handle = Some(handle);
        self
    }

    pub const fn only(mut self, only: &'static [When]) -> Self {
        self.only = only;
        self
    }
}

/// A param's kind: millimetres, degrees or a whole number. Typed as text through
/// `cad_core::expr`, so a variable can drive it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParamKind {
    Length,
    Angle,
    Count,
    /// A plain ratio, with no unit: a K-factor.
    Factor,
}

impl ParamKind {
    /// Its unit as the panel writes it after the value.
    pub fn unit(self) -> &'static str {
        match self {
            ParamKind::Length => "mm",
            ParamKind::Angle => "\u{b0}",
            ParamKind::Count | ParamKind::Factor => "",
        }
    }
}

/// What drags a param in the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handle {
    /// A dot on an arrow, dragged along it (a distance, a fillet's size).
    Arrow,
    /// A dot on a circle, dragged out from its centre.
    Radius,
    /// A dot on an arc, dragged round its axis (a revolve's angle).
    Angle,
    /// The transform gizmo (`cad-render`'s `gizmo`): arrows, planes
    /// and rings moving and turning what it is on (Move/Copy).
    Transform,
    /// A dot on the copy a count moves, dragged along its way or round
    /// its axis, the count the copies that fit (a circular pattern's).
    Count,
    /// A dot on an arrow leaving an end of a surface, dragged along it: the
    /// arrow is as long as the tension makes the surface run on.
    Tension,
}

/// Where a param's gizmo sits, so no tool
/// places its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// On an input's first pick: where it lies, along its normal (an
    /// extrude's arrow on its profile).
    Pick(&'static str),
    /// Where the preview says (a fillet's dot on its edge, as built).
    Preview,
}

/// One of a tool's options. Its kind decides its control, so a segmented
/// control only ever chooses one of several.
#[derive(Clone, Debug, PartialEq)]
pub struct Opt {
    /// What the build reads it by; the word `feature.option` sends.
    pub id: &'static str,
    /// Its section's heading or its switch's label, sentence case.
    pub label: cad_words::Msg,
    pub kind: OptKind,
    /// It exists only while all of these hold.
    pub only: &'static [When],
    /// A choice what is picked first chooses, until one is chosen on the
    /// panel (an axis's method: a plane clicked first, Planes): the choice
    /// whose input's set takes it (`Tool::infer`).
    pub inferred: bool,
    /// Its label is written before its segments: a choice among a section's other
    /// rows, whose heading says nothing of it.
    pub labelled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OptKind {
    /// One of several: a segmented control (`controls::segmented`).
    OneOf {
        choices: &'static [Choice],
        /// The one chosen at the start; `None` while the build decides
        /// until one is chosen (an operation's Add or Cut, by which way it
        /// goes), `undecided` saying so.
        default: Option<&'static str>,
        undecided: cad_words::Msg,
        /// Drawn as a drop-down list, not segments: too many for a row
        /// (an extrude's ends).
        listed: bool,
        /// The commands whose keys step it to the choice before or after
        /// (a hole's size, smaller and larger), for the keys card.
        steps: Option<(&'static str, &'static str)>,
    },
    /// On or off, on its own: a switch (`controls::switch_row`).
    Switch {
        default: bool,
        tip: cad_words::Msg,
        /// The command its key runs, for the key hint from the keymap.
        key: Option<&'static str>,
        /// Shown greyed, "Not built yet", until it does something.
        built: bool,
    },
    /// Words of the user's, none to choose from: where a file is (an
    /// Import's). A tool's own panel shows it; the one panel draws none.
    Text,
}

impl Opt {
    /// One of `choices`, the first chosen at the start.
    pub const fn one_of(
        id: &'static str,
        label: cad_words::Msg,
        choices: &'static [Choice],
    ) -> Self {
        Self {
            id,
            label,
            kind: OptKind::OneOf {
                choices,
                default: Some(choices[0].id),
                undecided: cad_words::app::EMPTY,
                listed: false,
                steps: None,
            },
            only: &[],
            inferred: false,
            labelled: false,
        }
    }

    /// A choice with its label before its segments (`Opt::labelled`).
    pub const fn labelled(mut self) -> Self {
        self.labelled = true;
        self
    }

    /// A choice: stepped to the one before or after by the keys of
    /// `back` and `on`.
    pub const fn steps(mut self, back: &'static str, on: &'static str) -> Self {
        if let OptKind::OneOf { steps, .. } = &mut self.kind {
            *steps = Some((back, on));
        }
        self
    }

    /// A choice the first pick makes (`Opt::inferred`).
    pub const fn inferred(mut self) -> Self {
        self.inferred = true;
        self
    }

    /// A choice: drawn as a drop-down list.
    pub const fn listed(mut self) -> Self {
        if let OptKind::OneOf { listed, .. } = &mut self.kind {
            *listed = true;
        }
        self
    }

    /// On or off.
    /// Words of the user's (`OptKind::Text`): where a file is.
    pub const fn text(id: &'static str, label: cad_words::Msg) -> Self {
        Self {
            id,
            label,
            kind: OptKind::Text,
            only: &[],
            inferred: false,
            labelled: false,
        }
    }

    pub const fn switch(id: &'static str, label: cad_words::Msg, default: bool) -> Self {
        Self {
            id,
            label,
            kind: OptKind::Switch {
                default,
                tip: cad_words::app::EMPTY,
                key: None,
                built: true,
            },
            only: &[],
            inferred: false,
            labelled: false,
        }
    }

    /// A choice: `choice` chosen at the start.
    pub const fn starts(mut self, choice: &'static str) -> Self {
        if let OptKind::OneOf { default, .. } = &mut self.kind {
            *default = Some(choice);
        }
        self
    }

    /// A choice: none chosen at the start, the build deciding, `note`
    /// saying so until one is.
    pub const fn undecided(mut self, note: cad_words::Msg) -> Self {
        if let OptKind::OneOf {
            default, undecided, ..
        } = &mut self.kind
        {
            *default = None;
            *undecided = note;
        }
        self
    }

    /// A choice the build decides, as [`Opt::undecided`], with nothing said
    /// while none is chosen: where the view shows what the build decided
    /// (Extrude's and Revolve's Operation, the menu under the panel's title
    /// reading Add or Cut).
    pub const fn undecided_quietly(self) -> Self {
        self.undecided(cad_words::app::EMPTY)
    }

    /// A switch: its tooltip.
    pub const fn tip(mut self, text: cad_words::Msg) -> Self {
        if let OptKind::Switch { tip, .. } = &mut self.kind {
            *tip = text;
        }
        self
    }

    /// A switch: the command its key runs.
    pub const fn key(mut self, command: &'static str) -> Self {
        if let OptKind::Switch { key, .. } = &mut self.kind {
            *key = Some(command);
        }
        self
    }

    /// A switch shown greyed, "Not built yet".
    pub const fn not_built(mut self) -> Self {
        if let OptKind::Switch { built, .. } = &mut self.kind {
            *built = false;
        }
        self
    }

    pub const fn only(mut self, only: &'static [When]) -> Self {
        self.only = only;
        self
    }

    /// The choice a script names by `text`, its id or its label (any case),
    /// a number written as its text (`1.25`): refused where there is none,
    /// listing those there are, and where it is not built yet, by name. The app's script layer and the engine's
    /// scripts both read choices through it.
    pub fn choice_named(&self, text: &str) -> Result<&'static str, String> {
        let OptKind::OneOf { choices, .. } = &self.kind else {
            return Err(format!("{} is not one of several choices", self.id));
        };
        match choices
            .iter()
            .find(|c| c.id == text || c.label.english().eq_ignore_ascii_case(text))
        {
            Some(c) if c.built => Ok(c.id),
            Some(c) => Err(format!(
                "{}: {} is not built yet: {}",
                self.id,
                c.label.english(),
                self.built_choices()
            )),
            None => Err(format!(
                "{}: there is no {text}: {}",
                self.id,
                self.built_choices()
            )),
        }
    }

    /// A switch a script turns on or off: refused on where it is not built
    /// yet, which built nothing of it and said nothing.
    pub fn switch_set(&self, on: bool) -> Result<bool, String> {
        match &self.kind {
            OptKind::Switch { built: false, .. } if on => Err(format!(
                "{}: {} is not built yet",
                self.id,
                self.label.english()
            )),
            OptKind::Switch { .. } => Ok(on),
            _ => Err(format!("{} is not a switch", self.id)),
        }
    }

    /// The ids of the choices built, as a script names them.
    fn built_choices(&self) -> String {
        match &self.kind {
            OptKind::OneOf { choices, .. } => choices
                .iter()
                .filter(|c| c.built)
                .map(|c| c.id)
                .collect::<Vec<_>>()
                .join(", "),
            _ => String::new(),
        }
    }
}

/// One choice of a [`OptKind::OneOf`].
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// The word `feature.option` sends.
    pub id: &'static str,
    /// Its segment's label, title case (Mid Plane).
    pub label: cad_words::Msg,
    pub tip: cad_words::Msg,
    /// The command its key runs, for the key hint from the keymap.
    pub key: Option<&'static str>,
    /// Shown greyed, "Not built yet", until it does something.
    pub built: bool,
}

impl Choice {
    pub const fn new(id: &'static str, label: cad_words::Msg) -> Self {
        Self {
            id,
            label,
            tip: cad_words::app::EMPTY,
            key: None,
            built: true,
        }
    }

    pub const fn tip(mut self, tip: cad_words::Msg) -> Self {
        self.tip = tip;
        self
    }

    pub const fn key(mut self, command: &'static str) -> Self {
        self.key = Some(command);
        self
    }

    pub const fn not_built(mut self) -> Self {
        self.built = false;
        self
    }
}

/// One of a panel's sections (`Tool::sections`): its fold key, heading
/// and icon, and what it holds, in order. A section of one input, or
/// with no title of its own, is headed by the input it shows, with its
/// count ("Profiles  3").
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// Its fold key, kept per tool ("loft.profiles").
    pub id: &'static str,
    /// Its heading, sentence case; a section of one input takes the
    /// input's label.
    pub title: cad_words::Msg,
    /// Another heading while a condition holds ("Direction 1" once
    /// Direction 2 is on).
    pub retitled: Option<(When, cad_words::Msg)>,
    /// The icon after its heading ("" none): what its box holds.
    pub icon: &'static str,
    /// Another icon while a condition holds (a mirror's bodies' box, its
    /// features' otherwise).
    pub reiconed: Option<(When, &'static str)>,
    pub items: &'static [Item],
    /// It shows only while all of these hold.
    pub only: &'static [When],
    /// It starts folded (an extrude's Start, its Result and Operation): what it holds is seldom changed.
    pub folded: bool,
    /// An option whose choice its header says, faint, while it is folded
    /// (Start's "Sketch").
    pub summary: Option<&'static str>,
    /// A switch in its header that turns what it holds on (Direction 2):
    /// folded while off, and its controls exist only while on.
    pub switch: Option<&'static str>,
    /// Its options are menus in one row under the panel's title, no header
    /// (what a tool makes and does, Solid ⌄ and Add ⌄): always in sight, a
    /// click listing the choices.
    pub chips: bool,
}

impl Section {
    pub const fn new(id: &'static str, title: cad_words::Msg, items: &'static [Item]) -> Self {
        Self {
            id,
            title,
            retitled: None,
            icon: "",
            reiconed: None,
            items,
            only: &[],
            folded: false,
            summary: None,
            switch: None,
            chips: false,
        }
    }

    pub const fn chips(mut self) -> Self {
        self.chips = true;
        self
    }

    pub const fn folded(mut self) -> Self {
        self.folded = true;
        self
    }

    pub const fn summary(mut self, option: &'static str) -> Self {
        self.summary = Some(option);
        self
    }

    pub const fn switch(mut self, option: &'static str) -> Self {
        self.switch = Some(option);
        self
    }

    pub const fn icon(mut self, icon: &'static str) -> Self {
        self.icon = icon;
        self
    }

    pub const fn reiconed(mut self, when: When, icon: &'static str) -> Self {
        self.reiconed = Some((when, icon));
        self
    }

    pub const fn retitled(mut self, when: When, title: cad_words::Msg) -> Self {
        self.retitled = Some((when, title));
        self
    }

    pub const fn only(mut self, only: &'static [When]) -> Self {
        self.only = only;
        self
    }
}

/// What a section holds: an input's box, a param's field, an option's
/// control or an action's button, each by its id; or a line saying how
/// the tool works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    Input(&'static str),
    Param(&'static str),
    Opt(&'static str),
    Action(Action),
    /// A sentence saying how the tool does what it does (Projected
    /// Curve's sketches swept square to their planes), muted, in
    /// the app's voice.
    Note(cad_words::Msg),
}

/// A button that does something once (Reverse): a command, its label and
/// tip; its key the keymap's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    pub command: &'static str,
    pub label: cad_words::Msg,
    pub tip: cad_words::Msg,
}

/// A condition on an option, for what exists only under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// A choice is one of these (an undecided one is none of them).
    Is(&'static str, &'static [&'static str]),
    /// A choice is none of these (an undecided one is none of them).
    IsNot(&'static str, &'static [&'static str]),
    /// A switch is on.
    On(&'static str),
    /// A switch is off.
    Off(&'static str),
}

impl When {
    /// The option it is about.
    pub fn option(self) -> &'static str {
        match self {
            When::Is(o, _) | When::IsNot(o, _) | When::On(o) | When::Off(o) => o,
        }
    }
}

/// What a running tool's options are now: a choice by its id, a switch on
/// or off. An option not set here is at its start (`Tool::chosen`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Options(BTreeMap<String, Value>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Switch(bool),
    Choice(String),
}

impl Options {
    pub fn new() -> Self {
        Self::default()
    }

    /// With `option` at `choice`.
    pub fn choose(mut self, option: &str, choice: &str) -> Self {
        self.set(option, Value::Choice(choice.to_owned()));
        self
    }

    /// With the switch `option` on or off.
    pub fn switch(mut self, option: &str, on: bool) -> Self {
        self.set(option, Value::Switch(on));
        self
    }

    pub fn set(&mut self, option: &str, value: Value) {
        self.0.insert(option.to_owned(), value);
    }

    pub fn get(&self, option: &str) -> Option<&Value> {
        self.0.get(option)
    }
}

/// Where a selection made before the tool started went, element by
/// element (`Tool::fill`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fill {
    /// Into this input.
    Into(&'static str),
    /// It stands for what this input has already (a second face of a body
    /// picked, or a body's row with its faces): in once.
    Already(&'static str),
    /// Inputs take it, but each of them is full: left out.
    NoRoom,
    /// No input takes it: why (`Refusal::sentence`; construction geometry
    /// selected first says so, as `REFERENCE_ONLY` did).
    Refused(Refusal),
}

/// A selection filled into a tool's inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct Filled {
    pub inputs: Inputs,
    /// Where each element of the selection went, in its order.
    pub each: Vec<Fill>,
}

/// A click routed to an input (`Tool::route`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Routed {
    pub input: &'static str,
    pub taken: Taken,
}

/// What an option change did to the picks (`Tool::option_changed`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    /// The inputs that went, their picks with them.
    pub dropped: Vec<&'static str>,
    /// The input clicks go into now.
    pub active: Option<&'static str>,
}

impl Tool {
    /// The option `id`'s declaration, if it exists now.
    fn opt(&self, options: &Options, id: &str) -> Option<&'static Opt> {
        self.options
            .iter()
            .find(|o| o.id == id && self.all_hold(options, o.only))
    }

    /// The choice an option is at now: as set, else its start; `None`
    /// while undecided, or for a switch. A choice not built yet, or none
    /// of the option's, is not chosen (an old file's word): the start is.
    pub fn chosen<'a>(&'a self, options: &'a Options, id: &str) -> Option<&'a str> {
        let OptKind::OneOf {
            choices, default, ..
        } = &self.opt(options, id)?.kind
        else {
            return None;
        };
        match options.get(id) {
            Some(Value::Choice(c)) if choices.iter().any(|x| x.id == c && x.built) => {
                Some(c.as_str())
            }
            _ => *default,
        }
    }

    /// Whether a switch is on now: as set, else its start.
    pub fn is_on(&self, options: &Options, id: &str) -> bool {
        match self.opt(options, id).map(|o| &o.kind) {
            Some(OptKind::Switch { default, .. }) => match options.get(id) {
                Some(Value::Switch(on)) => *on,
                _ => *default,
            },
            _ => false,
        }
    }

    /// Whether `when` holds under `options`. An option that does not exist
    /// now (under another's choice) holds no condition on it.
    pub fn holds(&self, options: &Options, when: When) -> bool {
        match when {
            When::Is(o, any) => self.chosen(options, o).is_some_and(|c| any.contains(&c)),
            When::IsNot(o, none) => {
                self.opt(options, o).is_some()
                    && self.chosen(options, o).is_none_or(|c| !none.contains(&c))
            }
            When::On(o) => self.is_on(options, o),
            When::Off(o) => self.opt(options, o).is_some() && !self.is_on(options, o),
        }
    }

    pub fn all_hold(&self, options: &Options, whens: &[When]) -> bool {
        whens.iter().all(|w| self.holds(options, *w))
    }

    /// The inputs that exist under `options`, in order.
    pub fn inputs_now<'a>(
        &'a self,
        options: &'a Options,
    ) -> impl Iterator<Item = &'static Input> + 'a {
        self.inputs
            .iter()
            .filter(move |i| i.built && self.all_hold(options, i.only))
    }

    /// An input not built yet named `id` that shows under `options`
    /// (greyed, taking nothing): its panel draws it, nothing else sees it.
    pub fn stub(&self, options: &Options, id: &str) -> Option<&'static Input> {
        self.inputs
            .iter()
            .find(|i| !i.built && !i.shelved && i.id == id && self.all_hold(options, i.only))
    }

    /// The params that exist under `options`, in order.
    pub fn params_now<'a>(
        &'a self,
        options: &'a Options,
    ) -> impl Iterator<Item = &'static Param> + 'a {
        self.params
            .iter()
            .filter(move |p| self.all_hold(options, p.only))
    }

    /// The options that exist under `options`, in order.
    pub fn options_now<'a>(
        &'a self,
        options: &'a Options,
    ) -> impl Iterator<Item = &'static Opt> + 'a {
        self.options
            .iter()
            .filter(move |o| self.all_hold(options, o.only))
    }

    /// The input `id` as it is under `options`.
    pub fn input(&self, options: &Options, id: &str) -> Option<&'static Input> {
        self.inputs_now(options).find(|i| i.id == id)
    }

    /// Its options in the order a call's are read, so each finds what it
    /// exists under read already: each after every option its conditions
    /// read, else as declared (read as a call's map has them,
    /// an Extrude's Direction 2 end came before Direction 2 and was lost).
    /// Options whose conditions read each other, which the conformance suite
    /// refuses (`conformance::read_in_order`), keep their declared order.
    pub fn options_read_order(&self) -> Vec<&'static Opt> {
        let mut out: Vec<&'static Opt> = Vec::with_capacity(self.options.len());
        let mut left: Vec<&'static Opt> = self.options.iter().collect();
        while !left.is_empty() {
            let waits = |o: &Opt| {
                o.only
                    .iter()
                    .any(|w| w.option() != o.id && left.iter().any(|l| l.id == w.option()))
            };
            let next = left.iter().position(|o| !waits(o)).unwrap_or(0);
            out.push(left.remove(next));
        }
        out
    }

    /// The options as they start.
    pub fn defaults(&self) -> Options {
        let mut out = Options::new();
        for o in self.options {
            match &o.kind {
                OptKind::OneOf {
                    default: Some(c), ..
                } => out.set(o.id, Value::Choice((*c).to_owned())),
                OptKind::OneOf { default: None, .. } | OptKind::Text => {}
                OptKind::Switch { default, .. } => out.set(o.id, Value::Switch(*default)),
            }
        }
        out
    }

    /// Tab's order: the inputs that exist now.
    pub fn tab_order(&self, options: &Options) -> Vec<&'static str> {
        self.inputs_now(options).map(|i| i.id).collect()
    }

    /// Tab from `active`: the next input, after the last the first; the
    /// first when `active` does not exist now.
    pub fn next_input(&self, options: &Options, active: &str) -> Option<&'static str> {
        let order = self.tab_order(options);
        let next = match order.iter().position(|id| *id == active) {
            Some(i) => (i + 1) % order.len(),
            None => 0,
        };
        order.get(next).copied()
    }

    /// The inputs a click is tried against while `active` takes clicks:
    /// it, then the inputs it takes clicks together with, as it lists
    /// them, those that exist now.
    pub fn consulted(&self, options: &Options, active: &str) -> Vec<&'static Input> {
        let Some(first) = self.input(options, active) else {
            return vec![];
        };
        let mut out = vec![first];
        for id in first.together {
            if let Some(i) = self.input(options, id)
                && !out.iter().any(|o| o.id == i.id)
            {
                out.push(i);
            }
        }
        out
    }

    /// What the view looks for while `active` takes clicks: its set and
    /// those of the inputs it takes clicks together with. What it lights
    /// and picks is what [`Tool::route`] takes.
    pub fn view_takes(&self, options: &Options, active: &str) -> Picks {
        self.view_takes_in(options, active, Filter::ALL)
    }

    /// [`Tool::view_takes`] under the selection filter in effect `filter`: each input's set narrowed by it
    /// ([`Picks::narrowed`]) before they are joined, as [`Tool::route_in`]
    /// asks them, so what the view lights is what a click takes. The app
    /// narrows the filter set to [`Tool::kinds`] first ([`Filter::within`]).
    pub fn view_takes_in(&self, options: &Options, active: &str, filter: Filter) -> Picks {
        self.consulted(options, active)
            .iter()
            .fold(Picks::NONE, |all, i| all.with(i.set.narrowed(filter)))
    }

    /// The selection filter's kinds the inputs taking clicks with `active`
    /// take anything of: the place a filter is narrowed to while they take
    /// clicks.
    pub fn kinds(&self, options: &Options, active: &str) -> Filter {
        self.view_takes(options, active).kinds()
    }

    /// The choice the first pick of `element` makes of an option it
    /// chooses (`Opt::inferred`), and the input it goes into: of the inputs
    /// each under one choice of it, the first whose set takes it.
    pub fn infer(&self, element: &Element) -> Option<(&'static str, &'static str, &'static str)> {
        self.infer_in(element, Filter::ALL)
    }

    /// [`Tool::infer`] under the selection filter in effect: only an input
    /// whose set the filter leaves taking it.
    pub fn infer_in(
        &self,
        element: &Element,
        filter: Filter,
    ) -> Option<(&'static str, &'static str, &'static str)> {
        self.inputs
            .iter()
            .filter(|i| i.set.narrowed(filter).check(element).is_ok())
            .find_map(|i| self.inferred_by(i).map(|(o, c)| (o, c, i.id)))
    }

    /// What the view looks for while the first pick chooses
    /// (`Tool::infer`): the sets of every input it could go into.
    pub fn infer_takes(&self) -> Picks {
        self.infer_takes_in(Filter::ALL)
    }

    /// [`Tool::infer_takes`] under the selection filter in effect, each set
    /// narrowed before they are joined.
    pub fn infer_takes_in(&self, filter: Filter) -> Picks {
        self.inputs
            .iter()
            .filter(|i| self.inferred_by(i).is_some())
            .fold(Picks::NONE, |all, i| all.with(i.set.narrowed(filter)))
    }

    /// The inferred option and choice an input exists under alone.
    fn inferred_by(&self, input: &Input) -> Option<(&'static str, &'static str)> {
        match input.only {
            [When::Is(opt, [choice])] => self
                .options
                .iter()
                .any(|o| o.id == *opt && o.inferred)
                .then_some((*opt, *choice)),
            _ => None,
        }
    }

    /// Where a click on `element` goes while `active` takes clicks: the
    /// active input if its set takes it, else the first of those it takes
    /// clicks together with whose set does. Refused, the refusal that
    /// says most: a shape refused (by the first input asked that refuses
    /// one) stops the click with its sentence.
    pub fn route(
        &self,
        options: &Options,
        active: &str,
        element: &Element,
    ) -> Result<Routed, Refusal> {
        self.route_in(options, active, element, Filter::ALL)
    }

    /// [`Tool::route`] under the selection filter in effect: each input's
    /// set narrowed by it ([`Picks::narrowed`]), as the view looks for them
    /// ([`Tool::view_takes_in`]).
    pub fn route_in(
        &self,
        options: &Options,
        active: &str,
        element: &Element,
        filter: Filter,
    ) -> Result<Routed, Refusal> {
        let mut why = Refusal::Kind;
        for input in self.consulted(options, active) {
            match input.set.narrowed(filter).check(element) {
                Ok(taken) => {
                    return Ok(Routed {
                        input: input.id,
                        taken,
                    });
                }
                Err(r) => why = why.or(r),
            }
        }
        Err(why)
    }

    /// As [`Tool::route`], knowing which boxes hold the sketch of the curve
    /// clicked (`holds_sketch`): a curve standing for a sketch held by a box
    /// other than the active one never takes it out of that box (Revolve's
    /// axis taking clicks, a spline of its profile's sketch clicked): the
    /// active box's refusal says why. In the active
    /// box a click on its sketch's curve takes the sketch out, as a click on
    /// anything a box holds does.
    pub fn route_holding(
        &self,
        options: &Options,
        active: &str,
        element: &Element,
        holds_sketch: &dyn Fn(&'static str) -> bool,
    ) -> Result<Routed, Refusal> {
        self.route_holding_in(options, active, element, holds_sketch, Filter::ALL)
    }

    /// [`Tool::route_holding`] under the selection filter in effect
    /// ([`Tool::route_in`]).
    pub fn route_holding_in(
        &self,
        options: &Options,
        active: &str,
        element: &Element,
        holds_sketch: &dyn Fn(&'static str) -> bool,
        filter: Filter,
    ) -> Result<Routed, Refusal> {
        let routed = self.route_in(options, active, element, filter)?;
        if routed.taken != Taken::Sketch || routed.input == active || !holds_sketch(routed.input) {
            return Ok(routed);
        }
        Err(self
            .input(options, active)
            .and_then(|i| i.set.narrowed(filter).check(element).err())
            .unwrap_or(Refusal::Kind))
    }

    /// A selection made before the tool started, element by element into
    /// the first input (in order, existing now) whose set takes it and
    /// that has room. One standing for what that input has already goes
    /// in once. Linear in the selection: a body's row selects every face
    /// of it.
    pub fn fill(&self, options: &Options, selection: &[Pick]) -> Filled {
        let mut inputs = Inputs::new();
        let mut each = Vec::with_capacity(selection.len());
        let mut stood: BTreeMap<&'static str, HashSet<ElementRef>> = BTreeMap::new();
        for pick in selection {
            let mut why = Refusal::Kind;
            let mut full = false;
            let mut went = None;
            for input in self.inputs_now(options).filter(|i| !i.after) {
                if let Err(r) = input.set.check(&pick.element) {
                    why = why.or(r);
                    continue;
                }
                let held = stood.entry(input.id).or_default();
                let stands = pick.stands_for(input.set);
                if held.contains(&stands) {
                    went = Some(Fill::Already(input.id));
                    break;
                }
                if input.has_room(inputs.of(input.id).len()) {
                    held.insert(stands);
                    inputs.put(input.id, pick.clone());
                    went = Some(Fill::Into(input.id));
                    break;
                }
                full = true;
            }
            each.push(went.unwrap_or(if full {
                Fill::NoRoom
            } else {
                Fill::Refused(why)
            }));
        }
        Filled { inputs, each }
    }

    /// Each input's status now, in order.
    pub fn statuses(&self, options: &Options, inputs: &Inputs) -> Vec<(&'static str, Status)> {
        self.inputs_now(options)
            .map(|i| (i.id, i.status(inputs.of(i.id))))
            .collect()
    }

    /// The first input, in order, still wanting picks.
    pub fn first_wanting(&self, options: &Options, inputs: &Inputs) -> Option<&'static str> {
        self.inputs_now(options)
            .find(|i| i.status(inputs.of(i.id)).wants_more())
            .map(|i| i.id)
    }

    /// The prompt the status bar shows: the active input's while it still
    /// wants picks, else the first input's that does (what the box clicks
    /// go into wants, so the box and the status bar say the same); none once every input has enough.
    pub fn prompt(
        &self,
        options: &Options,
        active: Option<&str>,
        inputs: &Inputs,
    ) -> Option<cad_words::Msg> {
        if let Some(input) = active.and_then(|a| self.input(options, a))
            && input.status(inputs.of(input.id)).wants_more()
        {
            return Some(input.prompt);
        }
        let id = self.first_wanting(options, inputs)?;
        self.input(options, id).map(|i| i.prompt)
    }

    /// An option changed from `before` to `after`: the inputs gone drop
    /// their picks (an input under the same id in both keeps them, as
    /// Cut's bodies do from Standard to Mutual). While the inputs are the
    /// same, clicks go where they went; once some came or went, into the
    /// first input wanting picks, else where they went if it is still
    /// there, else the first.
    pub fn option_changed(
        &self,
        before: &Options,
        after: &Options,
        inputs: &mut Inputs,
        active: Option<&str>,
    ) -> Changed {
        let was = self.tab_order(before);
        let now = self.tab_order(after);
        let dropped: Vec<&'static str> = was
            .iter()
            .copied()
            .filter(|id| !now.contains(id) && !inputs.of(id).is_empty())
            .collect();
        for id in was.iter().filter(|id| !now.contains(id)) {
            inputs.clear(id);
        }
        let kept = active.and_then(|a| now.iter().copied().find(|id| *id == a));
        let active = if was == now {
            kept.or_else(|| now.first().copied())
        } else {
            self.first_wanting(after, inputs)
                .or(kept)
                .or_else(|| now.first().copied())
        };
        Changed { dropped, active }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picks::{EdgeKind, FaceFacts, FaceKind};
    use crate::tools::{CUT, FILLET, REVOLVE};
    use crate::verdict::InputVerdict;

    fn face(object: &str, name: &str, body: &str, kind: FaceKind) -> Pick {
        Pick::new(Element::Face(FaceFacts::kind(kind)), object, name).on(body)
    }

    /// What the view looks for while a box takes clicks (`view_takes`)
    /// takes every face a click there routes, whatever its shape: in
    /// every tool on the panel, under each choice of its options. A box
    /// taking a face for its body or its feature takes any face, so the
    /// flat faces a box beside it narrows to (a mirror's plane, a
    /// pattern's direction) narrow nothing then (in Mirror of Bodies no curved face lit or went in).
    #[test]
    fn the_view_looks_for_every_face_a_click_routes() {
        let shapes = [
            FaceFacts::found_flat(true),
            FaceFacts::found_flat(false),
            FaceFacts::kind(FaceKind::Flat),
            FaceFacts::kind(FaceKind::Round),
            FaceFacts::kind(FaceKind::Other),
        ];
        let mut failures = vec![];
        for tool in crate::ON_PANEL {
            let mut each = vec![Options::new()];
            for opt in tool.options {
                if let OptKind::OneOf { choices, .. } = &opt.kind {
                    for c in choices.iter() {
                        let mut o = Options::new();
                        o.set(opt.id, Value::Choice(c.id.into()));
                        each.push(o);
                    }
                }
            }
            for o in &each {
                for input in tool.inputs_now(o) {
                    for facts in shapes {
                        let face = Element::Face(facts);
                        if tool.route(o, input.id, &face).is_ok()
                            && tool.view_takes(o, input.id).check(&face).is_err()
                        {
                            failures.push(format!(
                                "{} › {} ({o:?}): {facts:?} goes in, yet the view looks past it",
                                tool.title, input.id
                            ));
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }

    /// Mirror's bodies beside its plane: a curved face is looked for (for
    /// its body), and the plane's narrowing to flat faces is gone from
    /// the union.
    #[test]
    fn a_body_taken_by_a_face_widens_the_flat_faces_beside_it() {
        let both = Picks::BODIES.with(Picks::PLANE);
        assert!(!both.flat_faces, "{both:?}");
        assert!(
            both.check(&Element::Face(FaceFacts::found_flat(false)))
                .is_ok()
        );
        // a plane's flat faces alone stay flat ones only
        let plane = Picks::NONE.with(Picks::PLANE);
        assert!(plane.flat_faces);
        assert!(
            plane
                .check(&Element::Face(FaceFacts::found_flat(false)))
                .is_err()
        );
        // bodies alone take no face as a face
        assert!(!Picks::NONE.with(Picks::BODIES).faces);
    }

    /// A selection whose elements fit more than one input, filled in
    /// order: a face fits what cuts and the bodies cut; the first goes to
    /// the tool (one), the next to the bodies; a second face of a body
    /// already in is that body again; a sketch after the tool is full has
    /// nowhere to go; a construction line is no input's and says why.
    /// Then Mutual, where no input takes a sketch at all.
    #[test]
    fn a_selection_fills_the_first_input_with_room_that_takes_it() {
        let standard = CUT.defaults();
        let selection = [
            face("Part", "Face1", "BodyA", FaceKind::Flat),
            Pick::whole(Element::Sketch, "Sketch"),
            face("Part", "Face7", "BodyB", FaceKind::Round),
            face("Part", "Face8", "BodyB", FaceKind::Other),
            Pick::whole(Element::Body, "BodyB"),
            Pick::new(Element::curve(true, true), "Sketch", "Geo3").on("Sketch"),
            Pick::whole(Element::Body, "BodyC"),
        ];
        let filled = CUT.fill(&standard, &selection);
        assert_eq!(
            filled.each,
            vec![
                Fill::Into("tool"),
                Fill::NoRoom,
                Fill::Into("bodies"),
                Fill::Already("bodies"),
                Fill::Already("bodies"),
                // a construction line is no input's: no sentence for Cut's,
                // which takes no reference geometry
                Fill::Refused(Refusal::Construction { point: false }),
                Fill::Into("bodies"),
            ]
        );
        assert_eq!(filled.inputs.of("tool"), &selection[..1]);
        assert_eq!(filled.inputs.of("bodies").len(), 2);
        assert!(filled.inputs.of("pieces").is_empty());
        // Mutual: no tool; the faces are bodies, two of them enough
        let mutual = Options::new().choose("mode", "mutual");
        let filled = CUT.fill(&mutual, &selection);
        assert_eq!(filled.each[0], Fill::Into("bodies"));
        assert_eq!(filled.each[1], Fill::Refused(Refusal::Kind));
        assert_eq!(filled.each[2], Fill::Into("bodies"));
        assert_eq!(filled.each[3], Fill::Already("bodies"));
        let bodies = CUT.input(&mutual, "bodies").expect("Mutual has its bodies");
        assert_eq!(
            bodies.status(filled.inputs.of("bodies")).verdict,
            InputVerdict::Ok
        );
        // Revolve: a round face is no profile but an axis, whatever came
        // first; a flat face the app found flat is a profile; a straight
        // edge, the axis taken, a curve of the profile,
        // which the engine refuses beside a face
        let round_first = [
            Pick::new(
                Element::Face(FaceFacts::kind(FaceKind::Round)),
                "Part",
                "Face2",
            ),
            Pick::new(Element::Face(FaceFacts::found_flat(true)), "Part", "Face5"),
            Pick::new(Element::Edge(Some(EdgeKind::Straight)), "Part", "Edge9"),
        ];
        let filled = REVOLVE.fill(&REVOLVE.defaults(), &round_first);
        assert_eq!(
            filled.each,
            vec![
                Fill::Into("axis"),
                Fill::Into("profile"),
                Fill::Into("profile")
            ]
        );
    }

    /// Cut, Standard to Mutual with a tool, a body and a piece picked:
    /// the tool goes with its picks; the bodies stay (one input, two
    /// declarations) but now want another; clicks go there. Back to
    /// Standard the tool is empty and wanted first; a change that moves
    /// no input (Fillet's type) keeps the box and its edges, its prompt
    /// following the type.
    #[test]
    fn an_option_that_removes_an_input_drops_its_picks() {
        let standard = CUT.defaults();
        let mutual = Options::new().choose("mode", "mutual");
        let mut inputs = Inputs::new();
        inputs.put("tool", Pick::whole(Element::Sketch, "Sketch"));
        inputs.put("bodies", Pick::whole(Element::Body, "BodyA"));
        inputs.put(
            "pieces",
            Pick::new(Element::Face(FaceFacts::UNKNOWN), "Cut", "Face3"),
        );
        assert_eq!(CUT.prompt(&standard, Some("pieces"), &inputs), None);
        let changed = CUT.option_changed(&standard, &mutual, &mut inputs, Some("tool"));
        assert_eq!(changed.dropped, vec!["tool"]);
        assert_eq!(changed.active, Some("bodies"));
        assert!(inputs.of("tool").is_empty());
        assert_eq!(inputs.of("bodies").len(), 1);
        let status = CUT
            .input(&mutual, "bodies")
            .map(|b| b.status(inputs.of("bodies")));
        assert_eq!(status.map(|s| s.verdict), Some(InputVerdict::NeedsMore(1)));
        assert_eq!(
            CUT.prompt(&mutual, Some("pieces"), &inputs)
                .map(cad_words::Msg::english),
            Some(
                "Select bodies that cut each other. Select a face of each, or their rows in the Outliner."
            )
        );
        // Tab skips the tool Mutual has not got
        assert_eq!(CUT.tab_order(&mutual), vec!["bodies", "pieces"]);
        assert_eq!(CUT.next_input(&mutual, "pieces"), Some("bodies"));
        // back: nothing to drop, the tool empty and wanted
        let back = CUT.option_changed(&mutual, &standard, &mut inputs, Some("pieces"));
        assert!(back.dropped.is_empty());
        assert_eq!(back.active, Some("tool"));
        // Fillet's type: the same box, its edges kept, its prompt the type's
        let fillet = FILLET.defaults();
        let chamfer = Options::new().choose("type", "chamfer");
        let mut edges = Inputs::new();
        let still = FILLET.option_changed(&fillet, &chamfer, &mut edges, Some("edges"));
        assert_eq!(still.active, Some("edges"));
        assert_eq!(
            FILLET
                .prompt(&chamfer, None, &edges)
                .map(cad_words::Msg::english),
            Some("Select the edges to chamfer, or a face to chamfer all its edges")
        );
        assert_eq!(
            FILLET
                .prompt(&fillet, None, &edges)
                .map(cad_words::Msg::english),
            Some("Select the edges to round, or a face to round all its edges")
        );
        // a choice not built yet is not chosen: Face Fillet reads as the
        // start, so its box is there and says what it said
        let face_fillet = Options::new().choose("type", "face_fillet");
        assert_eq!(FILLET.chosen(&face_fillet, "type"), Some("fillet"));
        assert_eq!(FILLET.tab_order(&face_fillet), vec!["edges"]);
        assert_eq!(
            FILLET
                .prompt(&face_fillet, None, &edges)
                .map(cad_words::Msg::english),
            Some("Select the edges to round, or a face to round all its edges")
        );
    }

    /// Linear in what is picked:
    /// a body's row selects every face of it, a fillet takes thousands of
    /// edges. Twenty thousand faces of two hundred bodies fill Cut, and a
    /// chain of twenty thousand edges is checked, well within a tenth of a
    /// second (`perf::BUDGET`).
    #[test]
    fn a_big_selection_fills_and_checks_within_the_budget() {
        let faces: Vec<Pick> = (0..20_000)
            .map(|i| {
                let name = format!("Face{i}");
                let body = format!("Body{}", i % 200);
                face("Part", &name, &body, FaceKind::Other)
            })
            .collect();
        let edges: Vec<Pick> = (0..20_000)
            .map(|i| {
                let x = f64::from(i);
                Pick::new(
                    Element::Edge(Some(EdgeKind::Straight)),
                    "Part",
                    format!("Edge{i}"),
                )
                .on("Body")
                .ends([x, 0.0, 0.0], [x + 1.0, 0.0, 0.0])
            })
            .collect();
        const PATH: Input = Input::new(
            "path",
            cad_words::Msg::typed("Path"),
            Picks::EDGES,
            Count::AtLeast(1),
        )
        .rules(&[Rule::Distinct, Rule::SameBody, Rule::EndToEnd])
        .prompt(cad_words::Msg::typed(
            "Click the edges of the path, end to end",
        ));
        let started = std::time::Instant::now();
        let filled = CUT.fill(&CUT.defaults(), &faces);
        let status = PATH.status(&edges);
        let took = started.elapsed();
        assert_eq!(filled.inputs.of("tool").len(), 1);
        assert_eq!(filled.inputs.of("bodies").len(), 200);
        assert!(status.is_ok(), "{status:?}");
        assert!(took < std::time::Duration::from_millis(100), "{took:?}");
    }

    /// Revolve's two boxes take clicks together: whichever is ringed, a
    /// region is the profile's and a line the axis's; a shape refused
    /// says so in the words of the box ringed.
    #[test]
    fn clicks_go_where_their_set_takes_them() {
        let o = REVOLVE.defaults();
        let region = Element::Region;
        let line = Element::curve(true, true);
        let freeform = Element::Face(FaceFacts::kind(FaceKind::Other));
        let to = |active, e: &Element| REVOLVE.route(&o, active, e).map(|r| r.input);
        assert_eq!(to("axis", &region), Ok("profile"));
        // a centreline (construction) is no profile: the axis
        assert_eq!(to("profile", &line), Ok("axis"));
        // a line of the sketch stands for its sketch in the profile's box, a click on it while held taking the sketch out
        let plain = Element::curve(true, false);
        assert_eq!(to("profile", &plain), Ok("profile"));
        let holding = |held: bool| {
            REVOLVE
                .route_holding(&o, "profile", &plain, &|input| held && input == "profile")
                .map(|r| (r.input, r.taken))
        };
        assert_eq!(holding(false), Ok(("profile", Taken::Sketch)));
        assert_eq!(holding(true), Ok(("profile", Taken::Sketch)));
        // a control point curve, no axis, is the profile's sketch too
        assert_eq!(to("profile", &Element::curve(false, false)), Ok("profile"));
        assert_eq!(
            to("profile", &Element::Face(FaceFacts::found_flat(false))),
            Ok("axis")
        );
        assert_eq!(
            to("axis", &Element::Face(FaceFacts::found_flat(true))),
            Ok("profile")
        );
        assert_eq!(to("profile", &freeform), Err(Refusal::NotFlat));
        assert_eq!(to("axis", &freeform), Err(Refusal::NotRound));
        // a circle is an axis now; a control point curve, no axis,
        // is the profile's sketch, but never takes a sketch the profile
        // holds out while the axis takes clicks
        let spline = Element::sketch_curve(EdgeKind::Other, false, false);
        assert_eq!(
            to(
                "axis",
                &Element::sketch_curve(EdgeKind::Circular, false, false)
            ),
            Ok("axis")
        );
        assert_eq!(to("axis", &spline), Ok("profile"));
        assert_eq!(
            REVOLVE
                .route_holding(&o, "axis", &spline, &|i| i == "profile")
                .map(|r| r.input),
            Err(Refusal::CurveNotStraightOrRound)
        );
        assert_eq!(to("profile", &Element::Vertex), Err(Refusal::Kind));
        let view = REVOLVE.view_takes(&o, "profile");
        assert!(view.regions && view.curves && view.straight_curves && view.reference);
        assert!(view.flat_faces && view.round_faces && view.axes);
    }
}
