//! One selection grammar: what a
//! click with the keys held takes, the same in the model, Freeform, a sketch,
//! a 3D sketch and a running tool's boxes. Everything about it is here, so a
//! modifier is changed in one place ([`BINDINGS`], [`ADD`], [`double_click`])
//! and what each gesture takes of each kind of thing is one table
//! ([`levels`]); the app only carries it out.
//!
//! - **A click** takes the one thing under the pointer.
//! - **Alt and a click** takes the chain: a body's edge the edges carrying on
//!   from it smoothly (an open edge along the rim), a face the faces joined to
//!   it smoothly, a curve the curves joined end to end up to a fork.
//! - **⌘ and a click** (Ctrl on Windows and Linux) takes the whole: the body
//!   of an edge, face or vertex, the sketch of a curve or point.
//! - **⌘, Alt and a click** takes everything alike: of the same kind and size,
//!   lines and planes parallel.
//! - **The same gesture again**, without Shift, on what it took, while the
//!   selection is still that, takes the next level of [`levels`]: wider. At
//!   the widest it stays.
//! - **Shift** with any gesture only adds its set, or takes it out where all
//!   of it is in already ([`apply`]); it never widens.
//! - **A double-click** is a gesture on some things and opens others
//!   ([`double_click`]).
//!
//! In a tool's boxes a gesture's set always goes in, or comes out where the
//! box holds all of it (a click on what is held takes it out), and never
//! widens: [`Place::Tool`].
//!
//! No GPUI and no engine: plain data and functions, held by the tests below.

use std::collections::HashSet;
use std::hash::Hash;

/// The keys held with a click. `primary` is ⌘ on a Mac and Ctrl elsewhere,
/// as the app's shortcuts read it; Ctrl on a Mac is none of these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Keys {
    pub primary: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Keys {
    pub const NONE: Keys = Keys {
        primary: false,
        alt: false,
        shift: false,
    };
    pub const ALT: Keys = Keys {
        alt: true,
        ..Keys::NONE
    };
    pub const PRIMARY: Keys = Keys {
        primary: true,
        ..Keys::NONE
    };
    pub const PRIMARY_ALT: Keys = Keys {
        primary: true,
        alt: true,
        shift: false,
    };
    pub const SHIFT: Keys = Keys {
        shift: true,
        ..Keys::NONE
    };

    /// Whether every key of `other` is held.
    pub fn covers(self, other: Keys) -> bool {
        (self.primary || !other.primary) && (self.alt || !other.alt) && (self.shift || !other.shift)
    }

    /// These keys without `other`'s.
    pub fn without(self, other: Keys) -> Keys {
        Keys {
            primary: self.primary && !other.primary,
            alt: self.alt && !other.alt,
            shift: self.shift && !other.shift,
        }
    }
}

/// How much a click takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gesture {
    /// The one thing under the pointer.
    One,
    /// What runs on from it: a run of edges, a chain of curves, smooth faces.
    Chain,
    /// What it is part of: its body, its sketch.
    Whole,
    /// Everything like it: of the same kind and size.
    Alike,
}

impl Gesture {
    pub const ALL: [Gesture; 4] = [Gesture::One, Gesture::Chain, Gesture::Whole, Gesture::Alike];

    /// As a command's arguments carry it (`selection.set`'s `gesture`).
    pub fn id(self) -> &'static str {
        match self {
            Gesture::One => "one",
            Gesture::Chain => "chain",
            Gesture::Whole => "whole",
            Gesture::Alike => "alike",
        }
    }

    pub fn parse(id: &str) -> Option<Gesture> {
        Gesture::ALL.into_iter().find(|g| g.id() == id)
    }
}

/// Which keys held with a click make which gesture: change a modifier here
/// and every place a click selects follows. Shift is not among them: it
/// says whether the set is added ([`ADD`]). Keys bound to nothing take one.
pub const BINDINGS: &[(Keys, Gesture)] = &[
    (Keys::NONE, Gesture::One),
    (Keys::ALT, Gesture::Chain),
    (Keys::PRIMARY, Gesture::Whole),
    (Keys::PRIMARY_ALT, Gesture::Alike),
];

/// The keys that add a gesture's set to the selection, or take it out where
/// all of it is in already. Never a widening: only [`level`] widens.
pub const ADD: Keys = Keys::SHIFT;

/// A click read: the gesture its keys make, and whether it adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Press {
    pub gesture: Gesture,
    pub adds: bool,
}

impl Press {
    pub const ONE: Press = Press {
        gesture: Gesture::One,
        adds: false,
    };
}

/// What a click with `held` keys is ([`BINDINGS`], [`ADD`]).
pub fn press(held: Keys) -> Press {
    let rest = held.without(ADD);
    let gesture = BINDINGS
        .iter()
        .find(|(keys, _)| *keys == rest)
        .map_or(Gesture::One, |(_, g)| *g);
    Press {
        gesture,
        adds: held.covers(ADD) && ADD != Keys::NONE,
    }
}

/// Whether a box dragged with `held` keys adds what it takes to the
/// selection, as a click's Shift does.
pub fn adds(held: Keys) -> bool {
    press(held).adds
}

/// What is clicked, as the grammar tells things apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Thing {
    /// A body's edge.
    Edge,
    /// A body's face.
    Face,
    /// A body's vertex.
    Vertex,
    /// A curve of a sketch, a 3D sketch or Freeform's Curves.
    Curve,
    /// A point of a sketch (one of its own, or a curve's end or centre).
    Point,
    /// Anything else (a plane, an axis, a reference image): itself.
    Other,
}

/// Where the click lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// The model, no tool running (Features mode or Freeform).
    Model,
    /// Inside a sketch being edited, no drawing tool armed.
    Sketch,
    /// A running tool's boxes.
    Tool,
}

/// What a double-click is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Double {
    /// A gesture, as its keys would make it.
    Gesture(Gesture),
    /// Opens what made the thing: a face its feature, a
    /// sketch's curve or point its sketch, a reference image itself.
    Open,
}

/// A double-click on `thing` in `place`: a body's edge or a curve inside a
/// sketch is its chain; a face, or a sketch's curve or point in the model,
/// opens what made it, as before (refused while a tool runs). Anything else
/// takes one.
pub fn double_click(thing: Thing, place: Place) -> Double {
    match (place, thing) {
        (_, Thing::Edge) => Double::Gesture(Gesture::Chain),
        (Place::Sketch | Place::Tool, Thing::Curve) => Double::Gesture(Gesture::Chain),
        (Place::Model | Place::Tool, Thing::Face | Thing::Curve | Thing::Point | Thing::Other) => {
            Double::Open
        }
        (Place::Sketch, _) => Double::Gesture(Gesture::One),
        (_, Thing::Vertex) => Double::Gesture(Gesture::One),
    }
}

/// What a click is: a gesture with its keys, or a double-click as
/// [`double_click`] says (an even click count: two, or the second pair of a
/// quick four). A double-click keeps Shift's adding.
pub fn read(held: Keys, clicks: usize, thing: Thing, place: Place) -> Option<Press> {
    let p = press(held);
    if clicks >= 2 && clicks.is_multiple_of(2) {
        return match double_click(thing, place) {
            Double::Gesture(g) => Some(Press {
                gesture: g,
                adds: p.adds,
            }),
            Double::Open => None,
        };
    }
    Some(p)
}

/// What one level of a gesture takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Takes {
    /// What was clicked, alone.
    Itself,
    /// A body's edge: on along the edges carrying on from it smoothly, from
    /// each end while exactly one does; an open edge along the rim
    /// (`shape.related`'s `run`).
    EdgeRun,
    /// An open edge: every open edge joined to it through open edges,
    /// whatever corners they turn (a sheet's or a hole's whole rim). None for
    /// a solid's edge, so the level is passed over.
    Rim,
    /// The loop of edges round the face on the side clicked (the face under
    /// the pointer beside the edge).
    FaceLoop,
    /// The faces joined to it across smooth edges.
    SmoothFaces,
    /// The faces the feature that made it made.
    FeatureFaces,
    /// The body's edges of the same kind and size (a circle's radius, a
    /// line's length and direction).
    AlikeEdges,
    /// The body's faces of the same kind and size (a cylinder's radius), or
    /// parallel where flat.
    AlikeFaces,
    /// A sketch's curves joined end to end with it, on to where one forks.
    CurvesToFork,
    /// Every curve joined to it end to end, through forks.
    CurvesJoined,
    /// The sketch's curves of the same kind and size.
    AlikeCurves,
    /// The body it is of.
    Body,
    /// The sketch it is of.
    Sketch,
}

impl Takes {
    /// Whether the engine works this out (`shape.related`), else the app.
    pub fn engine(self) -> bool {
        matches!(
            self,
            Takes::EdgeRun
                | Takes::Rim
                | Takes::FaceLoop
                | Takes::SmoothFaces
                | Takes::AlikeEdges
                | Takes::AlikeFaces
        )
    }
}

/// What `gesture` takes of `thing`, level by level: its first level, then
/// what the same gesture again takes. The table every place follows.
pub fn levels(thing: Thing, gesture: Gesture) -> &'static [Takes] {
    use Takes::*;
    match (gesture, thing) {
        (Gesture::One, _) => &[Itself],
        (Gesture::Chain, Thing::Edge) => &[EdgeRun, Rim, FaceLoop],
        (Gesture::Chain, Thing::Face) => &[SmoothFaces, FeatureFaces],
        (Gesture::Chain, Thing::Curve) => &[CurvesToFork, CurvesJoined],
        (Gesture::Whole, Thing::Edge | Thing::Face | Thing::Vertex) => &[Body],
        (Gesture::Whole, Thing::Curve | Thing::Point) => &[Sketch],
        (Gesture::Alike, Thing::Edge) => &[AlikeEdges],
        (Gesture::Alike, Thing::Face) => &[AlikeFaces],
        (Gesture::Alike, Thing::Curve) => &[AlikeCurves],
        _ => &[Itself],
    }
}

/// What the last gesture took, kept for the same gesture again to widen it.
#[derive(Clone, Debug, PartialEq)]
pub struct Last<T> {
    pub gesture: Gesture,
    /// Its level in [`levels`].
    pub level: usize,
    /// What it took (the selection it left, where it replaced it).
    pub items: Vec<T>,
}

/// Whether a click count is a double-click: the second of two quick
/// clicks, or the fourth of four (the second pair).
pub fn is_double(clicks: usize) -> bool {
    clicks >= 2 && clicks.is_multiple_of(2)
}

/// Where a press starts in its gesture's [`levels`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// At its first level, whatever is selected.
    First,
    /// Past this level, the last press's, whose set is what is selected:
    /// the same gesture again widens.
    Past(usize),
}

/// The selection grammar's memory, one per place a click selects: what the
/// last gesture took, for the same one again to widen it, and what a
/// double-click's first click found, for the double-click to act on in its
/// place (its first click has already selected).
#[derive(Clone, Debug, PartialEq)]
pub struct Memory<T> {
    pub last: Option<Last<T>>,
    prior: Option<Prior<T>>,
}

impl<T> Default for Memory<T> {
    fn default() -> Self {
        Memory {
            last: None,
            prior: None,
        }
    }
}

/// What a click found before it acted.
#[derive(Clone, Debug, PartialEq)]
struct Prior<T> {
    on: T,
    selection: Vec<T>,
    last: Option<Last<T>>,
}

impl<T: Clone + Eq + Hash> Memory<T> {
    /// Click number `clicks` on `on`, before it acts. A double-click on what
    /// the click before it was on gets back the selection that click found,
    /// to act on in place of the one it left, and the memory as it was then
    /// (so Shift and a double-click adds the chain, never takes the one
    /// clicked out first, and a second double-click widens the first). Any
    /// other click is kept for the double-click that may follow.
    pub fn begin(&mut self, clicks: usize, on: &T, selection: &[T]) -> Option<Vec<T>> {
        if is_double(clicks) {
            let p = self.prior.take().filter(|p| p.on == *on)?;
            self.last = p.last;
            return Some(p.selection);
        }
        self.prior = Some(Prior {
            on: on.clone(),
            selection: selection.to_vec(),
            last: self.last.clone(),
        });
        None
    }

    /// Where `press` on `on` in `place` starts: past the last press's level
    /// where it is the same gesture, not adding, on something the last one
    /// took, while the selection is still exactly what it took. A tool's
    /// boxes never widen.
    pub fn start(&self, press: Press, place: Place, on: &T, selection: &[T]) -> Start {
        match &self.last {
            Some(last)
                if !press.adds
                    && place != Place::Tool
                    && last.gesture == press.gesture
                    && last.items.contains(on)
                    && same_set(&last.items, selection) =>
            {
                Start::Past(last.level)
            }
            _ => Start::First,
        }
    }

    /// What a press took, at the level it reached, for the same one again.
    pub fn took(&mut self, gesture: Gesture, level: usize, set: Vec<T>) {
        self.last = Some(Last {
            gesture,
            level,
            items: set,
        });
    }

    /// Nothing kept: the selection changed some other way.
    pub fn forget(&mut self) {
        self.last = None;
        self.prior = None;
    }
}

/// The level a press reaches and the set it takes there: from where it
/// starts, the first of `levels` whose set (`resolve`) is something and,
/// widening, not what is selected already, so a level that takes nothing (a
/// solid's edge's rim) or nothing more (a tube's rim, its run already) is
/// passed over. Past the widest there is nothing more: `None`, and the
/// selection stays. From the first level with every level empty, `on`
/// itself, so a click always takes what it was on.
pub fn walk<T: Clone + Eq + Hash>(
    levels: &[Takes],
    start: Start,
    on: &T,
    selection: &[T],
    mut resolve: impl FnMut(Takes) -> Vec<T>,
) -> Option<(usize, Vec<T>)> {
    match walk_known(levels, start, on, selection, |t| Some(resolve(t))) {
        Walked::Took(level, set) => Some((level, set)),
        Walked::Past | Walked::Unknown(_) => None,
    }
}

/// Where [`walk_known`] got to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Walked<T> {
    /// The level reached and the set it takes.
    Took(usize, Vec<T>),
    /// Past the widest: nothing more, the selection stays.
    Past,
    /// A level whose set is not known yet (the engine's, not answered):
    /// what the press takes waits on it.
    Unknown(Takes),
}

/// [`walk`] where a level's set may not be known yet (`resolve` says
/// `None`): the hover's, lighting what a click would take from what is at
/// hand, asking for the rest. It goes no further than the first level it
/// does not know, as the click would have to look at it first.
pub fn walk_known<T: Clone + Eq + Hash>(
    levels: &[Takes],
    start: Start,
    on: &T,
    selection: &[T],
    mut resolve: impl FnMut(Takes) -> Option<Vec<T>>,
) -> Walked<T> {
    let (from, widening) = match start {
        Start::First => (0, false),
        Start::Past(level) => (level + 1, true),
    };
    for (i, takes) in levels.iter().enumerate().skip(from) {
        let Some(set) = resolve(*takes) else {
            return Walked::Unknown(*takes);
        };
        if set.is_empty() || (widening && same_set(&set, selection)) {
            continue;
        }
        return Walked::Took(i, set);
    }
    if widening {
        Walked::Past
    } else {
        Walked::Took(0, vec![on.clone()])
    }
}

/// What a press would take now, read only (the memory left as it is): the
/// set the hover lights while keys are held, the one rule a click follows
/// ([`click`]) read without making it. `None` where the press would leave
/// the selection as it is (past the widest); [`Walked::Unknown`] where a
/// level it reaches is not known yet.
#[allow(clippy::too_many_arguments)]
pub fn would_take<T: Clone + Eq + Hash>(
    memory: &Memory<T>,
    press: Press,
    place: Place,
    thing: Thing,
    on: &T,
    selection: &[T],
    resolve: impl FnMut(Takes) -> Option<Vec<T>>,
) -> Walked<T> {
    let start = memory.start(press, place, on, selection);
    walk_known(levels(thing, press.gesture), start, on, selection, resolve)
}

/// A whole click where every set is at hand at once (a sketch's curves; the
/// model's, where the engine answers inside one job, follows the same steps
/// apart): the selection after it, the memory kept. `resolve` gives what
/// each level takes of `on`. In a tool's boxes a press always adds, or
/// takes out a set the box holds all of.
#[allow(clippy::too_many_arguments)]
pub fn click<T: Clone + Eq + Hash>(
    memory: &mut Memory<T>,
    press: Press,
    place: Place,
    thing: Thing,
    on: &T,
    clicks: usize,
    selection: &[T],
    resolve: impl FnMut(Takes) -> Vec<T>,
) -> Vec<T> {
    let restored = memory.begin(clicks, on, selection);
    let selection = restored.as_deref().unwrap_or(selection);
    let start = memory.start(press, place, on, selection);
    match walk(levels(thing, press.gesture), start, on, selection, resolve) {
        Some((level, set)) => {
            let out = apply(selection, &set, press.adds || place == Place::Tool);
            memory.took(press.gesture, level, set);
            out
        }
        None => selection.to_vec(),
    }
}

/// Whether two lists hold the same things, in any order.
pub fn same_set<T: Eq + Hash>(a: &[T], b: &[T]) -> bool {
    let a: HashSet<&T> = a.iter().collect();
    let b: HashSet<&T> = b.iter().collect();
    a == b
}

/// The selection after a gesture took `set`: `set` in its place; with
/// `adds`, `set` added to it, or taken out of it where all of it was in. The
/// one rule Shift follows everywhere.
pub fn apply<T: Clone + Eq + Hash>(selection: &[T], set: &[T], adds: bool) -> Vec<T> {
    if !adds {
        let mut seen = HashSet::new();
        return set.iter().filter(|t| seen.insert(*t)).cloned().collect();
    }
    let had: HashSet<&T> = selection.iter().collect();
    if !set.is_empty() && set.iter().all(|t| had.contains(t)) {
        let gone: HashSet<&T> = set.iter().collect();
        return selection
            .iter()
            .filter(|t| !gone.contains(t))
            .cloned()
            .collect();
    }
    let mut out = selection.to_vec();
    let mut seen: HashSet<T> = selection.iter().cloned().collect();
    for t in set {
        if seen.insert(t.clone()) {
            out.push(t.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hover's read: what a press would take, from where the memory
    /// says it starts, without changing it; a level not known yet stops it
    /// there, and the click that follows takes what the hover lit.
    #[test]
    fn would_take_is_what_the_click_takes_without_taking_it() {
        let levels_of = |t: Takes| -> Option<Vec<u32>> {
            match t {
                Takes::CurvesToFork => Some(vec![1, 2]),
                Takes::CurvesJoined => Some(vec![1, 2, 3]),
                _ => None,
            }
        };
        let chain = Press {
            gesture: Gesture::Chain,
            adds: false,
        };
        let mut memory = Memory::default();
        let lit = would_take(
            &memory,
            chain,
            Place::Sketch,
            Thing::Curve,
            &1,
            &[],
            levels_of,
        );
        assert_eq!(lit, Walked::Took(0, vec![1, 2]));
        assert!(memory.last.is_none(), "read only");
        let after = click(
            &mut memory,
            chain,
            Place::Sketch,
            Thing::Curve,
            &1,
            1,
            &[],
            |t| levels_of(t).unwrap_or_default(),
        );
        assert_eq!(after, vec![1, 2], "the click takes what the hover lit");
        // the same keys held again: it would widen
        let lit = would_take(
            &memory,
            chain,
            Place::Sketch,
            Thing::Curve,
            &1,
            &after,
            levels_of,
        );
        assert_eq!(lit, Walked::Took(1, vec![1, 2, 3]));
        // an edge's first level not answered yet: unknown, nothing guessed
        let lit = would_take(&memory, chain, Place::Model, Thing::Edge, &1, &[], |_| None);
        assert_eq!(lit, Walked::Unknown(Takes::EdgeRun));
        // past the widest: nothing more
        let after = click(
            &mut memory,
            chain,
            Place::Sketch,
            Thing::Curve,
            &1,
            1,
            &after,
            |t| levels_of(t).unwrap_or_default(),
        );
        let lit = would_take(
            &memory,
            chain,
            Place::Sketch,
            Thing::Curve,
            &1,
            &after,
            levels_of,
        );
        assert_eq!(lit, Walked::Past);
    }

    fn held(primary: bool, alt: bool, shift: bool) -> Keys {
        Keys {
            primary,
            alt,
            shift,
        }
    }

    #[test]
    fn each_modifier_makes_its_gesture() {
        assert_eq!(press(Keys::NONE), Press::ONE);
        assert_eq!(press(Keys::ALT).gesture, Gesture::Chain);
        assert_eq!(press(Keys::PRIMARY).gesture, Gesture::Whole);
        assert_eq!(press(Keys::PRIMARY_ALT).gesture, Gesture::Alike);
        for g in [Keys::NONE, Keys::ALT, Keys::PRIMARY, Keys::PRIMARY_ALT] {
            assert!(!press(g).adds, "{g:?} alone replaces");
        }
    }

    #[test]
    fn shift_adds_with_every_gesture_and_changes_none() {
        for (primary, alt) in [(false, false), (false, true), (true, false), (true, true)] {
            let without = press(held(primary, alt, false));
            let with = press(held(primary, alt, true));
            assert_eq!(with.gesture, without.gesture, "Shift keeps the gesture");
            assert!(with.adds, "Shift adds");
            assert!(adds(held(primary, alt, true)));
        }
        assert!(!adds(Keys::PRIMARY), "⌘ no longer adds");
    }

    #[test]
    fn the_bindings_are_one_each_and_never_shift() {
        let mut seen = HashSet::new();
        for (keys, g) in BINDINGS {
            assert!(seen.insert(*keys), "{keys:?} bound twice");
            assert!(
                !keys.covers(ADD) || ADD == Keys::NONE,
                "{keys:?} holds the add key"
            );
            assert_eq!(press(*keys).gesture, *g);
        }
        for g in Gesture::ALL {
            assert!(BINDINGS.iter().any(|(_, b)| *b == g), "{g:?} has keys");
            assert_eq!(Gesture::parse(g.id()), Some(g));
        }
    }

    #[test]
    fn a_double_click_chains_an_edge_and_a_sketched_curve_and_opens_the_rest() {
        use Place::*;
        use Thing::*;
        assert_eq!(double_click(Edge, Model), Double::Gesture(Gesture::Chain));
        assert_eq!(double_click(Edge, Tool), Double::Gesture(Gesture::Chain));
        assert_eq!(double_click(Curve, Sketch), Double::Gesture(Gesture::Chain));
        assert_eq!(double_click(Curve, Tool), Double::Gesture(Gesture::Chain));
        assert_eq!(double_click(Face, Model), Double::Open, "opens its feature");
        assert_eq!(double_click(Curve, Model), Double::Open, "opens its sketch");
        assert_eq!(double_click(Point, Model), Double::Open);
        assert_eq!(double_click(Other, Model), Double::Open);
        assert_eq!(double_click(Point, Sketch), Double::Gesture(Gesture::One));
        assert_eq!(double_click(Vertex, Model), Double::Gesture(Gesture::One));
    }

    #[test]
    fn a_click_count_reads_as_a_gesture_or_an_open() {
        use Place::*;
        use Thing::*;
        assert_eq!(read(Keys::NONE, 1, Edge, Model), Some(Press::ONE));
        let chain = read(Keys::NONE, 2, Edge, Model).unwrap();
        assert_eq!(chain.gesture, Gesture::Chain);
        assert!(!chain.adds);
        assert!(
            read(Keys::SHIFT, 2, Edge, Model).unwrap().adds,
            "Shift kept"
        );
        assert_eq!(read(Keys::NONE, 2, Face, Model), None, "opens");
        assert_eq!(
            read(Keys::NONE, 3, Edge, Model),
            Some(Press::ONE),
            "a quick third is a click"
        );
        assert_eq!(
            read(Keys::NONE, 4, Edge, Model).unwrap().gesture,
            Gesture::Chain
        );
        assert_eq!(
            read(Keys::ALT, 1, Face, Model).unwrap().gesture,
            Gesture::Chain
        );
    }

    #[test]
    fn the_table_says_what_each_gesture_takes() {
        use Takes::*;
        use Thing::*;
        for t in [Edge, Face, Vertex, Curve, Point, Other] {
            assert_eq!(levels(t, Gesture::One), &[Itself]);
        }
        assert_eq!(levels(Edge, Gesture::Chain), &[EdgeRun, Rim, FaceLoop]);
        assert_eq!(levels(Face, Gesture::Chain), &[SmoothFaces, FeatureFaces]);
        assert_eq!(levels(Curve, Gesture::Chain), &[CurvesToFork, CurvesJoined]);
        assert_eq!(levels(Edge, Gesture::Whole), &[Body]);
        assert_eq!(levels(Face, Gesture::Whole), &[Body]);
        assert_eq!(levels(Vertex, Gesture::Whole), &[Body]);
        assert_eq!(levels(Curve, Gesture::Whole), &[Sketch]);
        assert_eq!(levels(Point, Gesture::Whole), &[Sketch]);
        assert_eq!(levels(Edge, Gesture::Alike), &[AlikeEdges]);
        assert_eq!(levels(Face, Gesture::Alike), &[AlikeFaces]);
        assert_eq!(levels(Curve, Gesture::Alike), &[AlikeCurves]);
        assert_eq!(levels(Other, Gesture::Chain), &[Itself]);
        assert_eq!(levels(Vertex, Gesture::Chain), &[Itself]);
        for g in Gesture::ALL {
            for t in [Edge, Face, Vertex, Curve, Point, Other] {
                assert!(!levels(t, g).is_empty(), "{g:?} on {t:?} takes something");
            }
        }
        assert!(EdgeRun.engine() && FaceLoop.engine() && AlikeFaces.engine());
        assert!(!Body.engine() && !CurvesToFork.engine() && !FeatureFaces.engine());
    }

    /// A made-up body for the clicks: edges 1 to 4 a box's top (each its own
    /// run, on no rim, the four its face's loop), 5 to 7 a sheet's bent top
    /// (a run of three, the rim 5 to 12), 20 a lone edge whose every level is
    /// itself.
    fn sets(on: u32, takes: Takes) -> Vec<u32> {
        match (on, takes) {
            (1..=4, Takes::EdgeRun) => vec![on],
            (1..=4, Takes::Rim) => vec![],
            (1..=4, Takes::FaceLoop) => vec![1, 2, 3, 4],
            (5..=7, Takes::EdgeRun) => vec![5, 6, 7],
            (5..=7, Takes::Rim) => (5..=12).collect(),
            (5..=7, Takes::FaceLoop) => (5..=12).collect(),
            (_, Takes::AlikeEdges) => vec![on, on + 100],
            _ => vec![on],
        }
    }

    /// A click as the view reads it, on edge `on`.
    fn click_on(m: &mut Memory<u32>, sel: &[u32], keys: Keys, clicks: usize, on: u32) -> Vec<u32> {
        let p = read(keys, clicks, Thing::Edge, Place::Model).expect("an edge never opens");
        click(m, p, Place::Model, Thing::Edge, &on, clicks, sel, |t| {
            sets(on, t)
        })
    }

    fn sorted(mut v: Vec<u32>) -> Vec<u32> {
        v.sort();
        v
    }

    #[test]
    fn the_same_gesture_again_widens_passing_levels_that_take_nothing_more() {
        let mut m = Memory::default();
        let s = click_on(&mut m, &[], Keys::ALT, 1, 2);
        assert_eq!(s, vec![2], "a box's edge runs alone");
        let s = click_on(&mut m, &s, Keys::ALT, 1, 2);
        assert_eq!(
            sorted(s.clone()),
            vec![1, 2, 3, 4],
            "no rim: on to the face's loop"
        );
        assert_eq!(
            m.last.as_ref().map(|l| l.level),
            Some(2),
            "the level reached"
        );
        let s2 = click_on(&mut m, &s, Keys::ALT, 1, 3);
        assert_eq!(sorted(s2), vec![1, 2, 3, 4], "the widest stays");

        let mut m = Memory::default();
        let s = click_on(&mut m, &[], Keys::ALT, 1, 6);
        assert_eq!(s, vec![5, 6, 7]);
        let s = click_on(&mut m, &s, Keys::ALT, 1, 7);
        assert_eq!(s.len(), 8, "the rim");
        let s = click_on(&mut m, &s, Keys::ALT, 1, 5);
        assert_eq!(
            s.len(),
            8,
            "the loop is the rim again: nothing more, it stays"
        );
    }

    #[test]
    fn widening_needs_the_same_gesture_on_what_it_took_and_no_shift() {
        let mut m = Memory::default();
        let run = click_on(&mut m, &[], Keys::ALT, 1, 6);
        let with_shift = click_on(&mut m.clone(), &run, held(false, true, true), 1, 6);
        assert_eq!(
            with_shift,
            Vec::<u32>::new(),
            "Shift never widens: the run, all in, comes out"
        );
        let elsewhere = click_on(&mut m.clone(), &run, Keys::ALT, 1, 2);
        assert_eq!(elsewhere, vec![2], "on something it did not take: anew");
        let changed = [run.clone(), vec![40]].concat();
        let after = click_on(&mut m.clone(), &changed, Keys::ALT, 1, 6);
        assert_eq!(after, vec![5, 6, 7], "the selection changed: anew");
        let alike = click_on(&mut m.clone(), &run, Keys::PRIMARY_ALT, 1, 6);
        assert_eq!(alike, vec![6, 106], "another gesture: its own first level");
        let p = press(Keys::ALT);
        assert_eq!(
            m.start(p, Place::Tool, &6, &run),
            Start::First,
            "a box never widens"
        );
        m.forget();
        assert_eq!(m.start(p, Place::Model, &6, &run), Start::First);
    }

    #[test]
    fn a_double_click_acts_on_what_its_first_click_found() {
        // Shift and a double-click on an edge that runs alone: added, not
        // added by the first click and taken out by the second
        let mut m = Memory::default();
        let s = click_on(&mut m, &[9], Keys::SHIFT, 1, 2);
        assert_eq!(s, vec![9, 2]);
        let s = click_on(&mut m, &s, Keys::SHIFT, 2, 2);
        assert_eq!(s, vec![9, 2], "the chain added to what was there before");

        // a run all selected: Shift and a double-click takes it out, not the
        // one clicked out and then the run back in
        let mut m = Memory::default();
        let s = click_on(&mut m, &[5, 6, 7, 30], Keys::SHIFT, 1, 6);
        assert_eq!(s, vec![5, 7, 30]);
        let s = click_on(&mut m, &s, Keys::SHIFT, 2, 6);
        assert_eq!(s, vec![30]);

        // a double-click, then another on what it took: the second widens
        let mut m = Memory::default();
        let s = click_on(&mut m, &[], Keys::NONE, 1, 6);
        let s = click_on(&mut m, &s, Keys::NONE, 2, 6);
        assert_eq!(s, vec![5, 6, 7]);
        let s = click_on(&mut m, &s, Keys::NONE, 1, 6);
        assert_eq!(s, vec![6], "its first click selects as a click does");
        let s = click_on(&mut m, &s, Keys::NONE, 2, 6);
        assert_eq!(s.len(), 8, "the second double-click: the rim");
        // four quick clicks are two double-clicks
        let mut m = Memory::default();
        let mut s = vec![];
        for n in 1..=4 {
            s = click_on(&mut m, &s, Keys::NONE, n, 6);
        }
        assert_eq!(s.len(), 8);
        // a double-click whose first click was on something else acts as it is
        let mut m = Memory::default();
        let s = click_on(&mut m, &[], Keys::NONE, 1, 2);
        let s = click_on(&mut m, &s, Keys::NONE, 2, 6);
        assert_eq!(s, vec![5, 6, 7]);
    }

    #[test]
    fn a_box_takes_a_set_in_and_out_and_never_widens() {
        let mut m = Memory::default();
        let p = press(Keys::ALT);
        let s = click(&mut m, p, Place::Tool, Thing::Edge, &6, 1, &[1], |t| {
            sets(6, t)
        });
        assert_eq!(s, vec![1, 5, 6, 7], "added without Shift");
        let s = click(&mut m, p, Place::Tool, Thing::Edge, &6, 1, &s, |t| {
            sets(6, t)
        });
        assert_eq!(s, vec![1], "all of it held: taken out, never widened");
    }

    #[test]
    fn a_walk_from_the_first_level_always_takes_something() {
        let none = |_: Takes| Vec::<u32>::new();
        assert_eq!(
            walk(
                levels(Thing::Edge, Gesture::Chain),
                Start::First,
                &3,
                &[],
                none
            ),
            Some((0, vec![3])),
            "every level empty: the one clicked"
        );
        assert_eq!(
            walk(
                levels(Thing::Edge, Gesture::Chain),
                Start::Past(2),
                &3,
                &[],
                |t| sets(3, t)
            ),
            None,
            "past the widest: nothing"
        );
        assert!(is_double(2) && is_double(4) && !is_double(1) && !is_double(3));
    }

    #[test]
    fn shift_adds_a_set_or_takes_it_out_when_all_of_it_is_in() {
        assert_eq!(
            apply(&[1, 2], &[3, 4, 3], false),
            vec![3, 4],
            "in place, once each"
        );
        assert_eq!(apply(&[1, 2], &[2, 3], true), vec![1, 2, 3], "added");
        assert_eq!(
            apply(&[1, 2, 3, 4], &[2, 3], true),
            vec![1, 4],
            "all in: taken out"
        );
        assert_eq!(
            apply(&[1, 2], &[], true),
            vec![1, 2],
            "nothing: nothing changes"
        );
        assert_eq!(apply::<u32>(&[1, 2], &[], false), Vec::<u32>::new());
        assert!(same_set(&[1, 2, 3], &[3, 1, 2]));
        assert!(!same_set(&[1, 2], &[1, 2, 3]));
    }
}
