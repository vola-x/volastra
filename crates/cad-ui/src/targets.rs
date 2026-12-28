//! Named targets for the harness: what a script clicks,
//! by name rather than by window pixel.
//!
//! A script that clicks `[940, 690]` clicks whatever a layout puts there
//! today; a pane 24 px wider and it clicks something else, and may build
//! something else. So the things a script clicks report
//! where they are drawn: a view wraps an element in [`Named::named`] (a
//! button by its command, a tree row by what it shows, an island by its
//! place), and in a harness build the wrapper records the element's
//! rectangle each frame, clipped to what holds it, on its window's
//! [`Board`]. A step names its target (`{"click": {"on": "bar/sketch.line"}}`)
//! and the harness clicks the middle of it, or `by` pixels from there; a
//! name that is not drawn this frame, drawn twice, out of sight, outside the
//! window or of no size fails the step saying which.
//!
//! In other builds the wrapper is the element itself: nothing is recorded,
//! the name is never even made.
//!
//! The board is in paint order: an element is recorded before what it holds,
//! so the last one recorded under a point is the one on top there, as a
//! click finds it. Regions (an island, the view) are recorded as such: a
//! point in one names it only when nothing named of its own is under the
//! point (the recording run that names what each window pixel of a script
//! hit, `--names`).
//!
//! A cached view (`AnyView::cached`) reuses its last frame without running
//! what it holds, so it would record nothing; it is wrapped in
//! [`Named::scope`], and a scope reused keeps what it recorded when it was
//! last drawn, its rectangles unchanged as its bounds are.

use cad_words::ui::targets as words;
use std::cell::RefCell;
use std::collections::HashMap;

/// A rectangle in logical window pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    /// Where the two overlap; of no size where they do not.
    pub fn intersect(&self, o: &Rect) -> Rect {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = (self.x + self.w).min(o.x + o.w);
        let y1 = (self.y + self.h).min(o.y + o.h);
        Rect::new(x0, y0, (x1 - x0).max(0.), (y1 - y0).max(0.))
    }

    /// Less than a pixel either way: nothing a pointer can land on.
    pub fn is_empty(&self) -> bool {
        self.w < 1. || self.h < 1.
    }

    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[0] < self.x + self.w && p[1] >= self.y && p[1] < self.y + self.h
    }

    pub fn centre(&self) -> [f32; 2] {
        [self.x + self.w / 2., self.y + self.h / 2.]
    }
}

/// One named element as a frame drew it.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub name: String,
    /// Where it is laid out.
    pub bounds: Rect,
    /// The part of it not clipped away by what holds it (a list scrolled,
    /// a pane narrower than its content).
    pub shown: Rect,
    /// An island or the view: named by a point in it only when nothing
    /// named of its own is under the point.
    pub region: bool,
    /// Paint order in its frame: later is on top.
    order: u64,
}

/// What a cached view recorded when it was last drawn.
#[derive(Debug, Default)]
struct Scope {
    parent: Option<u64>,
    /// The frame it was last entered in, drawn or reused.
    seen: u64,
    /// The frame it last drew what it holds in (so recorded afresh).
    filled: u64,
    drawn: Vec<Drawn>,
}

/// Why a name gives no point to click.
#[derive(Clone, Debug, PartialEq)]
pub enum Miss {
    /// Nothing of the name was drawn this frame; names alike that were.
    NotDrawn(Vec<String>),
    /// More than one was: which is meant cannot be told.
    Twice(usize),
    /// Laid out with no size (`w` by `h`).
    NoSize(f32, f32),
    /// Clipped away by what holds it: scrolled out of sight, or under a
    /// pane's edge.
    OutOfSight,
    /// Outside the window.
    OutsideWindow,
}

impl Miss {
    /// The step's failure, naming the target.
    pub fn say(&self, name: &str) -> String {
        match self {
            Miss::NotDrawn(alike) if alike.is_empty() => {
                words::nothing_called_name_is_drawn(&name).to_string()
            }
            Miss::NotDrawn(alike) => words::nothing_called_name_is_drawn_drawn(
                &(alike
                    .iter()
                    .map(|n| format!("`{n}`"))
                    .collect::<Vec<_>>()
                    .join(", ")),
                &name,
            )
            .to_string(),
            Miss::Twice(n) => words::name_is_drawn_n_times_which(&n, &name).to_string(),
            Miss::NoSize(w, h) => words::name_is_drawn_w_by_h(&h, &name, &w).to_string(),
            Miss::OutOfSight => words::name_is_drawn_but_out_of(&name).to_string(),
            Miss::OutsideWindow => words::name_is_drawn_outside_the_window(&name).to_string(),
        }
    }
}

/// One window's named elements, as its last frame drew them.
#[derive(Debug, Default)]
pub struct Board {
    frame: u64,
    order: u64,
    direct: Vec<Drawn>,
    scopes: HashMap<u64, Scope>,
    stack: Vec<u64>,
}

impl Board {
    /// A frame starts: what the last one drew goes, but for cached views.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        self.order = 0;
        self.direct.clear();
        self.stack.clear();
    }

    /// A cached view `scope` is drawn or reused: what it records until
    /// [`Board::leave`] is its own.
    pub fn enter(&mut self, scope: u64) {
        let frame = self.frame;
        let parent = self.stack.last().copied();
        // a scope entered inside another means that one drew what it holds
        if let Some(p) = parent {
            self.fill(p);
        }
        let s = self.scopes.entry(scope).or_default();
        s.parent = parent;
        s.seen = frame;
        self.stack.push(scope);
    }

    pub fn leave(&mut self) {
        let Some(scope) = self.stack.pop() else {
            return;
        };
        // reused: what it recorded takes its place in this frame's paint
        // order, where it is drawn, its own order kept (a menu drawn after
        // it is still over it)
        if self
            .scopes
            .get(&scope)
            .is_some_and(|s| s.filled != self.frame)
        {
            let frame = self.frame;
            let held: Vec<u64> = self
                .scopes
                .keys()
                .copied()
                .filter(|id| {
                    let mut at = Some(*id);
                    for _ in 0..64 {
                        match at {
                            Some(a) if a == scope => return true,
                            Some(a) => {
                                let Some(s) = self.scopes.get(&a) else {
                                    return false;
                                };
                                // one entered this frame was renumbered as it left
                                if a != *id && s.seen == frame {
                                    return false;
                                }
                                at = s.parent;
                            }
                            None => return false,
                        }
                    }
                    false
                })
                .collect();
            let mut all: Vec<&mut Drawn> = self
                .scopes
                .iter_mut()
                .filter(|(id, _)| held.contains(id))
                .flat_map(|(_, s)| s.drawn.iter_mut())
                .collect();
            all.sort_by_key(|d| d.order);
            for d in all {
                self.order += 1;
                d.order = self.order;
            }
        }
    }

    /// The scope draws afresh this frame: what it recorded before goes.
    fn fill(&mut self, scope: u64) {
        let frame = self.frame;
        if let Some(s) = self.scopes.get_mut(&scope)
            && s.filled != frame
        {
            s.filled = frame;
            s.drawn.clear();
        }
    }

    /// An element named `name`, laid out at `bounds`, clipped to `mask`.
    pub fn record(&mut self, name: String, bounds: Rect, mask: Rect, region: bool) {
        self.order += 1;
        let drawn = Drawn {
            name,
            bounds,
            shown: bounds.intersect(&mask),
            region,
            order: self.order,
        };
        match self.stack.last().copied() {
            Some(scope) => {
                self.fill(scope);
                if let Some(s) = self.scopes.get_mut(&scope) {
                    s.drawn.push(drawn);
                }
            }
            None => self.direct.push(drawn),
        }
    }

    /// Whether a scope's last recording is on screen this frame: entered
    /// this frame, or held by a scope reused this frame (one drawn afresh
    /// entered those still there).
    fn live(&self, scope: u64) -> bool {
        let mut at = scope;
        for _ in 0..64 {
            let Some(s) = self.scopes.get(&at) else {
                return false;
            };
            if s.seen == self.frame {
                return true;
            }
            match s.parent.and_then(|p| self.scopes.get(&p).map(|ps| (p, ps))) {
                Some((p, ps)) if ps.filled != self.frame => at = p,
                _ => return false,
            }
        }
        false
    }

    /// Everything named on screen, in paint order (the last on top).
    pub fn drawn(&self) -> Vec<&Drawn> {
        let mut all: Vec<&Drawn> = self.direct.iter().collect();
        for (id, s) in &self.scopes {
            if self.live(*id) {
                all.extend(s.drawn.iter());
            }
        }
        // a reused scope keeps its old order numbers: where it sits among
        // this frame's is where it was, near enough for what is on top
        all.sort_by_key(|d| d.order);
        all
    }

    /// The part of `name` a pointer can land on, inside `window`.
    pub fn find(&self, name: &str, window: Rect) -> Result<Rect, Miss> {
        let all = self.drawn();
        let found: Vec<&&Drawn> = all.iter().filter(|d| d.name == name).collect();
        let d = match found.as_slice() {
            [] => return Err(Miss::NotDrawn(alike(name, &all))),
            [d] => *d,
            more => return Err(Miss::Twice(more.len())),
        };
        if d.bounds.is_empty() {
            return Err(Miss::NoSize(d.bounds.w, d.bounds.h));
        }
        if d.shown.is_empty() {
            return Err(Miss::OutOfSight);
        }
        let inside = d.shown.intersect(&window);
        if inside.is_empty() {
            return Err(Miss::OutsideWindow);
        }
        Ok(inside)
    }

    /// What names the point `p`: the topmost named element of its own under
    /// it whose name is drawn once, else the topmost region under it.
    /// `None` where nothing named is.
    pub fn under(&self, p: [f32; 2]) -> Option<&Drawn> {
        let all = self.drawn();
        let once = |name: &str| all.iter().filter(|d| d.name == name).count() == 1;
        all.iter()
            .rev()
            .filter(|d| d.shown.contains(p))
            .find(|d| d.region || once(&d.name))
            .copied()
    }
}

/// Up to six names drawn that share a part with `name`, for the failure.
fn alike(name: &str, all: &[&Drawn]) -> Vec<String> {
    let parts: Vec<&str> = name
        .split(['/', '.', ':', ' '])
        .filter(|p| p.len() > 2)
        .collect();
    let mut out: Vec<String> = all
        .iter()
        .filter(|d| parts.iter().any(|p| d.name.contains(p)))
        .map(|d| d.name.clone())
        .collect();
    out.sort();
    out.dedup();
    out.truncate(6);
    out
}

thread_local! {
    /// Each window's board, by its gpui id.
    static BOARDS: RefCell<HashMap<u64, Board>> = RefCell::new(HashMap::new());
}

/// Runs `f` on window `window`'s board.
pub fn with_board<R>(window: u64, f: impl FnOnce(&mut Board) -> R) -> R {
    BOARDS.with(|b| f(b.borrow_mut().entry(window).or_default()))
}

/// Names an element for the harness; see the module's header.
pub trait Named: gpui::IntoElement + Sized {
    /// Records this element as `name` each frame, in a harness build.
    fn named(self, name: impl FnOnce() -> String) -> NamedEl<Self> {
        NamedEl::new(self, name, false)
    }

    /// The same for an island or the view: a point in it is named by it
    /// only when nothing named of its own is there.
    fn region(self, name: impl FnOnce() -> String) -> NamedEl<Self> {
        NamedEl::new(self, name, true)
    }
}

impl<E: gpui::IntoElement> Named for E {}

/// An element named for the harness ([`Named`]).
pub struct NamedEl<E> {
    inner: E,
    #[cfg(feature = "harness")]
    name: String,
    #[cfg(feature = "harness")]
    region: bool,
}

impl<E: gpui::IntoElement> NamedEl<E> {
    #[cfg(feature = "harness")]
    fn new(inner: E, name: impl FnOnce() -> String, region: bool) -> Self {
        NamedEl {
            inner,
            name: name(),
            region,
        }
    }

    #[cfg(not(feature = "harness"))]
    #[inline]
    fn new(inner: E, _: impl FnOnce() -> String, _: bool) -> Self {
        NamedEl { inner }
    }
}

#[cfg(not(feature = "harness"))]
impl<E: gpui::IntoElement> gpui::IntoElement for NamedEl<E> {
    type Element = E::Element;

    #[inline]
    fn into_element(self) -> Self::Element {
        self.inner.into_element()
    }
}

/// A cached view (or any element) whose named elements are its own, kept
/// while it is reused: `scope(id, view.cached(style))`.
pub fn scope(id: u64, inner: impl gpui::IntoElement) -> gpui::AnyElement {
    #[cfg(feature = "harness")]
    {
        use gpui::IntoElement as _;
        el::Wrap {
            inner: inner.into_any_element(),
            what: el::What::Scope(id),
        }
        .into_any_element()
    }
    #[cfg(not(feature = "harness"))]
    {
        let _ = id;
        gpui::IntoElement::into_any_element(inner)
    }
}

/// Names the element it is a child of, for a builder whose callers go on
/// building the element (a `Div` returned, so [`Named::named`] would change
/// its type): `.children(targets::mark(|| ...))`, before its other
/// children so it is recorded before them (paint order). An absolute
/// canvas the size of its parent in a harness build, out of the flow (no
/// gap, no room taken); nothing at all in others.
pub fn mark(name: impl FnOnce() -> String) -> Option<gpui::AnyElement> {
    marker(name, false)
}

/// [`mark`] for a region.
pub fn mark_region(name: impl FnOnce() -> String) -> Option<gpui::AnyElement> {
    marker(name, true)
}

#[cfg(feature = "harness")]
fn marker(name: impl FnOnce() -> String, region: bool) -> Option<gpui::AnyElement> {
    use gpui::{IntoElement as _, Styled as _};
    let name = name();
    Some(
        gpui::canvas(
            move |bounds, window, _| {
                let mask = window.content_mask().bounds;
                let r = |b: gpui::Bounds<gpui::Pixels>| {
                    Rect::new(
                        f32::from(b.origin.x),
                        f32::from(b.origin.y),
                        f32::from(b.size.width),
                        f32::from(b.size.height),
                    )
                };
                with_board(window.window_handle().window_id().as_u64(), |b| {
                    b.record(name, r(bounds), r(mask), region)
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element(),
    )
}

#[cfg(not(feature = "harness"))]
#[inline]
fn marker(_: impl FnOnce() -> String, _: bool) -> Option<gpui::AnyElement> {
    None
}

/// A frame of window's starts: the root's first child, so it runs before
/// anything named in it.
pub fn frame_start() -> impl gpui::IntoElement {
    #[cfg(feature = "harness")]
    {
        use gpui::Styled as _;
        gpui::canvas(
            |_, window, _| {
                with_board(
                    window.window_handle().window_id().as_u64(),
                    Board::begin_frame,
                )
            },
            |_, _, _, _| {},
        )
        .absolute()
    }
    #[cfg(not(feature = "harness"))]
    {
        gpui::Empty
    }
}

#[cfg(feature = "harness")]
impl<E: gpui::IntoElement> gpui::IntoElement for NamedEl<E> {
    type Element = el::Wrap;

    fn into_element(self) -> Self::Element {
        el::Wrap {
            inner: self.inner.into_any_element(),
            what: el::What::Name(self.name, self.region),
        }
    }
}

/// The wrapper element: no layout of its own, its child's bounds recorded
/// before its child prepaints (paint order).
#[cfg(feature = "harness")]
pub mod el {
    use super::{Rect, with_board};
    use gpui::{
        AnyElement, App, Bounds, Element, GlobalElementId, InspectorElementId, IntoElement,
        LayoutId, Pixels, Window,
    };

    pub enum What {
        Name(String, bool),
        Scope(u64),
    }

    pub struct Wrap {
        pub(super) inner: AnyElement,
        pub(super) what: What,
    }

    fn rect(b: Bounds<Pixels>) -> Rect {
        Rect::new(
            f32::from(b.origin.x),
            f32::from(b.origin.y),
            f32::from(b.size.width),
            f32::from(b.size.height),
        )
    }

    impl IntoElement for Wrap {
        type Element = Self;

        fn into_element(self) -> Self {
            self
        }
    }

    impl Element for Wrap {
        type RequestLayoutState = ();
        type PrepaintState = ();

        fn id(&self) -> Option<gpui::ElementId> {
            None
        }

        fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
            None
        }

        fn request_layout(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            window: &mut Window,
            cx: &mut App,
        ) -> (LayoutId, ()) {
            (self.inner.request_layout(window, cx), ())
        }

        fn prepaint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            bounds: Bounds<Pixels>,
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            let id = window.window_handle().window_id().as_u64();
            match &self.what {
                What::Name(name, region) => {
                    let mask = rect(window.content_mask().bounds);
                    with_board(id, |b| b.record(name.clone(), rect(bounds), mask, *region));
                    self.inner.prepaint(window, cx);
                }
                What::Scope(scope) => {
                    with_board(id, |b| b.enter(*scope));
                    self.inner.prepaint(window, cx);
                    with_board(id, |b| b.leave());
                }
            }
        }

        fn paint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            self.inner.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Rect = Rect {
        x: 0.,
        y: 0.,
        w: 1920.,
        h: 1080.,
    };
    const ALL: Rect = WINDOW;

    fn board() -> Board {
        let mut b = Board::default();
        b.begin_frame();
        b
    }

    #[test]
    fn a_name_drawn_once_is_where_it_shows() {
        let mut b = board();
        b.record(
            "bar/sketch.line".into(),
            Rect::new(100., 10., 40., 40.),
            ALL,
            false,
        );
        assert_eq!(
            b.find("bar/sketch.line", WINDOW),
            Ok(Rect::new(100., 10., 40., 40.))
        );
    }

    #[test]
    fn a_name_not_drawn_this_frame_is_refused_with_those_alike() {
        let mut b = board();
        b.record(
            "bar/sketch.line".into(),
            Rect::new(100., 10., 40., 40.),
            ALL,
            false,
        );
        b.record(
            "bar/sketch.arc".into(),
            Rect::new(140., 10., 40., 40.),
            ALL,
            false,
        );
        b.begin_frame();
        b.record(
            "bar/sketch.arc".into(),
            Rect::new(140., 10., 40., 40.),
            ALL,
            false,
        );
        let miss = b.find("bar/sketch.line", WINDOW).unwrap_err();
        assert_eq!(miss, Miss::NotDrawn(vec!["bar/sketch.arc".into()]));
        assert!(miss.say("bar/sketch.line").contains("`bar/sketch.arc`"));
        assert_eq!(b.find("nothing", WINDOW), Err(Miss::NotDrawn(vec![])));
    }

    #[test]
    fn a_name_drawn_twice_cannot_be_told_apart() {
        let mut b = board();
        b.record(
            "row/Sketch1".into(),
            Rect::new(0., 100., 200., 24.),
            ALL,
            false,
        );
        b.record(
            "row/Sketch1".into(),
            Rect::new(0., 124., 200., 24.),
            ALL,
            false,
        );
        assert_eq!(b.find("row/Sketch1", WINDOW), Err(Miss::Twice(2)));
    }

    #[test]
    fn clipped_out_of_sight_of_no_size_or_outside_the_window_is_refused() {
        let mut b = board();
        let list = Rect::new(0., 100., 200., 300.);
        b.record(
            "row/far".into(),
            Rect::new(0., 500., 200., 24.),
            list,
            false,
        );
        b.record(
            "row/flat".into(),
            Rect::new(0., 120., 200., 0.),
            list,
            false,
        );
        b.record(
            "row/half".into(),
            Rect::new(0., 390., 200., 24.),
            list,
            false,
        );
        b.record(
            "off".into(),
            Rect::new(2000., 10., 40., 40.),
            Rect::new(0., 0., 4000., 4000.),
            false,
        );
        assert_eq!(b.find("row/far", WINDOW), Err(Miss::OutOfSight));
        assert_eq!(b.find("row/flat", WINDOW), Err(Miss::NoSize(200., 0.)));
        assert_eq!(b.find("off", WINDOW), Err(Miss::OutsideWindow));
        // only the part showing is clicked
        assert_eq!(
            b.find("row/half", WINDOW),
            Ok(Rect::new(0., 390., 200., 10.))
        );
    }

    #[test]
    fn a_point_is_named_by_what_is_on_top_there() {
        let mut b = board();
        b.record(
            "left-pane".into(),
            Rect::new(0., 40., 300., 1000.),
            ALL,
            true,
        );
        b.record(
            "row/Sketch1".into(),
            Rect::new(0., 100., 300., 24.),
            ALL,
            false,
        );
        b.record("view".into(), Rect::new(300., 40., 1620., 1000.), ALL, true);
        // a menu over the tree, its own region, a row of it
        b.record("menu".into(), Rect::new(10., 90., 200., 120.), ALL, true);
        b.record(
            "menu/feature.edit".into(),
            Rect::new(10., 140., 200., 24.),
            ALL,
            false,
        );
        let name = |p| b.under(p).map(|d| d.name.as_str());
        assert_eq!(name([250., 110.]), Some("row/Sketch1"));
        assert_eq!(name([100., 110.]), Some("menu"), "the menu is over the row");
        assert_eq!(name([100., 150.]), Some("menu/feature.edit"));
        assert_eq!(name([150., 600.]), Some("left-pane"));
        assert_eq!(name([900., 600.]), Some("view"));
        assert_eq!(name([900., 10.]), None);
    }

    #[test]
    fn a_point_on_a_name_drawn_twice_goes_to_what_holds_it() {
        let mut b = board();
        b.record(
            "left-pane".into(),
            Rect::new(0., 40., 300., 1000.),
            ALL,
            true,
        );
        b.record(
            "row/Sketch1".into(),
            Rect::new(0., 100., 300., 24.),
            ALL,
            false,
        );
        b.record(
            "row/Sketch1".into(),
            Rect::new(0., 124., 300., 24.),
            ALL,
            false,
        );
        assert_eq!(
            b.under([10., 110.]).map(|d| d.name.as_str()),
            Some("left-pane")
        );
    }

    #[test]
    fn a_cached_view_reused_keeps_what_it_recorded() {
        let mut b = board();
        b.enter(7);
        b.record(
            "row/Sketch1".into(),
            Rect::new(0., 100., 300., 24.),
            ALL,
            false,
        );
        b.leave();
        // reused: entered, nothing recorded inside
        b.begin_frame();
        b.enter(7);
        b.leave();
        assert!(b.find("row/Sketch1", WINDOW).is_ok());
        // drawn afresh with other rows: the old ones go
        b.begin_frame();
        b.enter(7);
        b.record(
            "row/Extrude1".into(),
            Rect::new(0., 100., 300., 24.),
            ALL,
            false,
        );
        b.leave();
        assert!(b.find("row/Sketch1", WINDOW).is_err());
        assert!(b.find("row/Extrude1", WINDOW).is_ok());
        // not drawn at all: gone
        b.begin_frame();
        assert!(b.find("row/Extrude1", WINDOW).is_err());
    }

    #[test]
    fn what_is_drawn_after_a_reused_cached_view_is_over_it() {
        let mut b = board();
        b.record("view".into(), Rect::new(300., 40., 1620., 1000.), ALL, true);
        b.enter(7);
        b.record(
            "panel/features".into(),
            Rect::new(0., 40., 300., 1000.),
            ALL,
            true,
        );
        b.record(
            "tree/Sketch1".into(),
            Rect::new(0., 100., 300., 24.),
            ALL,
            false,
        );
        b.leave();
        // next frame: the menu is drawn this time, after the reused pane,
        // whose rows were recorded later in their frame than the menu now
        b.begin_frame();
        b.enter(7);
        b.leave();
        b.record(
            "menu/away".into(),
            Rect::new(0., 0., 1920., 1080.),
            ALL,
            true,
        );
        b.record(
            "menu/Edit".into(),
            Rect::new(10., 100., 200., 24.),
            ALL,
            false,
        );
        let name = |b: &Board, p| b.under(p).map(|d| d.name.clone());
        assert_eq!(name(&b, [100., 110.]).as_deref(), Some("menu/Edit"));
        assert_eq!(
            name(&b, [250., 110.]).as_deref(),
            Some("menu/away"),
            "the menu's layer is over the rows"
        );
        // and a row of the reused pane is over the pane
        b.begin_frame();
        b.enter(7);
        b.leave();
        assert_eq!(name(&b, [250., 110.]).as_deref(), Some("tree/Sketch1"));
    }

    #[test]
    fn a_scope_inside_a_reused_one_stays_and_inside_a_redrawn_one_must_be_entered() {
        let mut b = board();
        b.enter(1);
        b.record("dock".into(), Rect::new(0., 40., 300., 1000.), ALL, true);
        b.enter(2);
        b.record(
            "row/Sketch1".into(),
            Rect::new(0., 100., 300., 24.),
            ALL,
            false,
        );
        b.leave();
        b.leave();
        // the outer reused: the inner's recording stays with it
        b.begin_frame();
        b.enter(1);
        b.leave();
        assert!(b.find("row/Sketch1", WINDOW).is_ok());
        assert!(b.find("dock", WINDOW).is_ok());
        // the outer drawn afresh without the inner: the inner went
        b.begin_frame();
        b.enter(1);
        b.record("dock".into(), Rect::new(0., 40., 300., 1000.), ALL, true);
        b.leave();
        assert!(b.find("row/Sketch1", WINDOW).is_err());
    }
}
