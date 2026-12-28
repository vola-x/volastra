//! Show Me How in the app: the plan an agent sent
//! (`cad_script::show_me`), which step the user is on, and the
//! agent's questions waiting on it.
//!
//! Which step is current is worked out from what the app holds, after
//! every command and every tick ([`Guide::update`] of a [`Seen`]), never
//! asked of the agent: the tool open, what its boxes hold, its values and
//! options, a feature made. A step already done is passed over, so the
//! centre line clicked before the cube moves the guide past both. Cancel
//! the tool and the steps in it are undone with it: the guide goes back
//! to the step that opens it. Only Next, a command run and a tool's OK
//! are kept as they happened.
//!
//! GPUI-free; `app_show_me` feeds it and answers the agent.

use cad_core::ids::{DocId, ElementRef, ObjectName};
use cad_script::show_me::{Aim, Choice, Plan, Step};
use cad_words::ui::show_me as words;
use glam::DVec3;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// How the card shows the plan: one step, or the whole list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Step,
    List,
}

/// Where the user is.
#[derive(Clone, Debug, PartialEq)]
pub enum Now {
    /// The agent said a plan is coming (`guide.begin`): none yet.
    Planning,
    /// On step `i`, counted from 0.
    Step(usize),
    /// On step `i`, with another tool open than the step's: the title of
    /// the tool open.
    Off(usize, String),
    /// On step `i`, which needs something deleted since: its name.
    Lost(usize, String),
    /// Every step done.
    Done,
}

impl Now {
    /// The word the agent reads (`guide.wait`).
    pub fn word(&self) -> &'static str {
        match self {
            Now::Planning => "planning",
            Now::Step(_) => "step",
            Now::Off(..) => "off",
            Now::Lost(..) => "lost",
            Now::Done => "done",
        }
    }

    /// The step it is on, counted from 0; none planning or done.
    pub fn step(&self) -> Option<usize> {
        match self {
            Now::Step(i) | Now::Off(i, _) | Now::Lost(i, _) => Some(*i),
            Now::Planning | Now::Done => None,
        }
    }

    /// Why, for the agent: what is open or gone.
    pub fn why(&self) -> String {
        match self {
            Now::Off(_, open) => words::open_is_open_instead_of_the(&open).to_string(),
            Now::Lost(_, what) => words::what_was_deleted_and_the_plan(&what).to_string(),
            _ => String::new(),
        }
    }
}

/// What the app holds that the steps are done by, as one look sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// The tool open on its contract, by its id.
    pub tool: Option<&'static str>,
    /// Its title, or the title of a tool open that is on none.
    pub tool_title: Option<String>,
    /// Its boxes holding what they need.
    pub filled: BTreeSet<&'static str>,
    /// Its values, by their ids.
    pub params: BTreeMap<String, f64>,
    /// The values the user entered (typed, or dragged), by their ids, where
    /// the tool says so: Reference Image, whose edges move when its picture
    /// comes, which is no value entered.
    pub entered: BTreeSet<String>,
    /// Its options: a choice by its id, a switch "true" or "false".
    pub options: BTreeMap<String, String>,
    /// The part's features in order, by name, with what the tree calls
    /// them.
    pub features: Vec<(ObjectName, String)>,
    /// Everything the part has a name for: itself, its features and
    /// sketches, bodies, planes, axes, points.
    pub objects: BTreeSet<ObjectName>,
    /// Every kept sketch's curves, in the model, the open sketch's not:
    /// only while the plan has an outline.
    pub curves: Vec<Curve>,
    /// The sketch open, as drawn now: only while the plan has an outline.
    pub sketch: Option<OpenSketch>,
    /// What is selected whole (a plane, a feature): no face or edge of one.
    pub selected: BTreeSet<ObjectName>,
}

/// The sketch open, as an outline step leads the user through it.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenSketch {
    /// Its name, once the engine has made it: what an outline step passed
    /// by Next while it is open made.
    pub name: Option<ObjectName>,
    /// `[origin, x, y, normal]`, world.
    pub frame: [DVec3; 4],
    /// The drawing tool active, by its command.
    pub tool: Option<&'static str>,
    /// How many ways it can still move (the solver's degrees of freedom).
    pub dof: i32,
    /// Its curves, in the model.
    pub curves: Vec<Curve>,
    /// It as drawn now, its relations and dimensions with it.
    pub state: cad_protocol::sketch::SketchState,
}

/// A sketch's curve in the model (mm), of any kind, to tell whether one lies
/// on another: compared by points along each. Cheap to
/// make, as every kept sketch's curves are made on every look; the points
/// are worked out only for two curves whose boxes meet.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    geometry: cad_protocol::sketch::Geometry,
    frame: [DVec3; 4],
    /// A box round it in the model, loose where that is cheaper: an arc's
    /// circle's, an ellipse's major radius', a spline's control points'.
    lo: DVec3,
    hi: DVec3,
}

/// How near one curve lies on another, mm.
pub const ON: f64 = 0.1;

/// How many pieces a curve but a line or a point is compared in.
const ALONG: usize = 64;

impl Curve {
    /// `g` on a sketch's `frame` ([origin, x, y, normal]); none for what
    /// cannot be evaluated (knots that do not fit a spline's poles).
    pub fn of(g: &cad_protocol::sketch::Geometry, frame: &[DVec3; 4]) -> Option<Curve> {
        use cad_protocol::sketch::Geometry as G;
        if !matches!(g, G::Point { .. }) && cad_sketch::edit::point_at(g, 0.0).is_none() {
            return None;
        }
        let round = |c: &[f64; 2], r: f64| ([c[0] - r, c[1] - r], [c[0] + r, c[1] + r]);
        let (lo, hi) = match g {
            G::Point { at } => (*at, *at),
            G::Line { start, end } => (
                [start[0].min(end[0]), start[1].min(end[1])],
                [start[0].max(end[0]), start[1].max(end[1])],
            ),
            G::Circle { center, radius } | G::Arc { center, radius, .. } => round(center, *radius),
            G::Ellipse {
                center,
                major_radius,
                ..
            }
            | G::EllipticalArc {
                center,
                major_radius,
                ..
            } => round(center, *major_radius),
            G::BSpline { poles, .. } => poles.iter().fold(
                ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
                |(lo, hi), p| {
                    (
                        [lo[0].min(p[0]), lo[1].min(p[1])],
                        [hi[0].max(p[0]), hi[1].max(p[1])],
                    )
                },
            ),
        };
        let [o, x, y, _] = *frame;
        let corners = [
            [lo[0], lo[1]],
            [hi[0], lo[1]],
            [lo[0], hi[1]],
            [hi[0], hi[1]],
        ]
        .map(|p| o + x * p[0] + y * p[1]);
        Some(Curve {
            geometry: g.clone(),
            frame: *frame,
            lo: corners.iter().fold(DVec3::INFINITY, |a, b| a.min(*b)),
            hi: corners.iter().fold(DVec3::NEG_INFINITY, |a, b| a.max(*b)),
        })
    }

    fn at(&self, p: [f64; 2]) -> DVec3 {
        let [o, x, y, _] = self.frame;
        o + x * p[0] + y * p[1]
    }

    fn is_point(&self) -> bool {
        matches!(self.geometry, cad_protocol::sketch::Geometry::Point { .. })
    }

    /// Points along it, end to end: one for a point, two for a line.
    fn points(&self) -> Vec<DVec3> {
        use cad_protocol::sketch::Geometry as G;
        use cad_sketch::edit;
        match &self.geometry {
            G::Point { at } => vec![self.at(*at)],
            G::Line { start, end } => vec![self.at(*start), self.at(*end)],
            g => {
                // an arc across 0° runs on round, never back
                let mut span = edit::span(g);
                if span <= 0.0 {
                    span += std::f64::consts::TAU;
                }
                (0..=ALONG)
                    .filter_map(|k| edit::point_at(g, span * k as f64 / ALONG as f64))
                    .map(|p| self.at(p))
                    .collect()
            }
        }
    }

    /// Where it starts and ends, where it has ends.
    pub fn ends(&self) -> Option<[DVec3; 2]> {
        use cad_protocol::sketch::PointPos;
        if !cad_sketch::edit::has_ends(&self.geometry) {
            return None;
        }
        let end = |pos| cad_sketch::geometry::point_of(&self.geometry, pos).map(|p| self.at(p));
        Some([end(PointPos::Start)?, end(PointPos::End)?])
    }

    /// Whether this lies on `want`, within [`ON`].
    pub fn lies_on(&self, want: &Curve) -> bool {
        self.lies_near(want, ON)
    }

    /// Whether this lies on `want`, within `tol` (mm): every point along
    /// each within `tol` of the other, so a whole circle never passes for an
    /// arc of it, nor a short line for a long one. A point lies only on a
    /// point.
    pub fn lies_near(&self, want: &Curve, tol: f64) -> bool {
        if self.is_point() != want.is_point() {
            return false;
        }
        let grow = DVec3::splat(tol);
        if (self.lo - grow).cmpgt(want.hi).any() || (want.lo - grow).cmpgt(self.hi).any() {
            return false;
        }
        let (a, b) = (self.points(), want.points());
        !a.is_empty() && !b.is_empty() && furthest(&a, &b) <= tol && furthest(&b, &a) <= tol
    }

    /// The drawing tool a curve of its kind is drawn with, by its command.
    pub fn tool(&self) -> &'static str {
        use cad_protocol::sketch::Geometry as G;
        match self.geometry {
            G::Point { .. } => "sketch.point",
            G::Line { .. } => "sketch.line",
            G::Circle { .. } => "sketch.circle",
            G::Arc { .. } => "sketch.arc_three_point",
            G::Ellipse { .. } => "sketch.ellipse",
            G::EllipticalArc { .. } => "sketch.partial_ellipse",
            G::BSpline { .. } => "sketch.bezier",
        }
    }
}

/// How far the furthest of `a` is from the pieces joining `b`'s points.
fn furthest(a: &[DVec3], b: &[DVec3]) -> f64 {
    let off = |p: DVec3| match b {
        [q] => p.distance(*q),
        _ => b
            .windows(2)
            .map(|s| {
                let d = s[1] - s[0];
                let t = match d.length_squared() {
                    l if l > 0.0 => ((p - s[0]).dot(d) / l).clamp(0.0, 1.0),
                    _ => 0.0,
                };
                p.distance(s[0] + d * t)
            })
            .fold(f64::INFINITY, f64::min),
    };
    a.iter().map(|p| off(*p)).fold(0.0, f64::max)
}

/// An outline to draw over, placed: its plane's frame, its curves on it,
/// and where to click, in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    /// The plane it is on, and what the tree calls it.
    pub plane: ObjectName,
    pub plane_label: String,
    pub frame: [DVec3; 4],
    pub geometry: Vec<(cad_protocol::sketch::Geometry, bool)>,
    /// It as a sketch, with the relations and dimensions the plan gave:
    /// drawn faint as a sketch's own are.
    pub state: cad_protocol::sketch::SketchState,
    /// The plan gave relations or dimensions: the user is asked to define
    /// the sketch fully before it is kept.
    pub defines: bool,
    /// The relations and dimensions drawn faint (a coincidence of two ends
    /// that meet is not): once the sketch holds them all, it is defined as
    /// the plan asked.
    pub shown: BTreeSet<cad_protocol::sketch::ConstraintId>,
    /// Each shape's drawing tool, by its command, and how many of its
    /// curves it makes, in order (`show_me::tools_of`).
    pub tools: Vec<(&'static str, usize)>,
    /// How near a curve drawn by hand lies to count as drawn over, mm: a
    /// tenth of its size, as the user draws it roughly and its dimensions
    /// then make it exact.
    pub tol: f64,
    pub clicks: Vec<DVec3>,
}

impl Outline {
    /// Each of its curves has one of `curves` lying on it, within
    /// [`Outline::tol`].
    pub fn drawn(&self, curves: &[Curve]) -> bool {
        let want = self.wanted();
        !want.is_empty()
            && want
                .iter()
                .all(|w| curves.iter().any(|c| c.lies_near(w, self.tol)))
    }

    /// Its curves to draw over: not its construction curves (a polygon's
    /// circle), which its tool makes or not as it does.
    fn wanted(&self) -> Vec<Curve> {
        self.geometry
            .iter()
            .filter(|(_, construction)| !construction)
            .filter_map(|(g, _)| Curve::of(g, &self.frame))
            .collect()
    }

    /// Whether a sketch on `frame` is on its plane: the same plane, either
    /// way up.
    pub fn on(&self, frame: &[DVec3; 4]) -> bool {
        let n = self.frame[3].normalize_or_zero();
        n.dot(frame[3].normalize_or_zero()).abs() > 1. - 1e-9
            && (frame[0] - self.frame[0]).dot(n).abs() <= ON
    }

    /// The drawing tool its first shape not yet drawn over is drawn with,
    /// by its command.
    pub fn tool(&self, curves: &[Curve]) -> &'static str {
        let done = |(g, construction): &(cad_protocol::sketch::Geometry, bool)| {
            *construction
                || Curve::of(g, &self.frame)
                    .is_none_or(|w| curves.iter().any(|c| c.lies_near(&w, self.tol)))
        };
        let mut at = 0;
        for (tool, n) in &self.tools {
            let shape = self.geometry.get(at..at + n).unwrap_or_default();
            at += n;
            if !shape.iter().all(done) {
                return tool;
            }
        }
        self.wanted()
            .into_iter()
            .find(|w| !curves.iter().any(|c| c.lies_near(w, self.tol)))
            .map_or("sketch.line", |w| w.tool())
    }
}

/// The outline's relations and dimensions that the sketch `state`, on
/// `frame`, holds already: each of the same kind, between the curves lying
/// on the outline's (the origin and axes as themselves). They are drawn no
/// more, so what is left faint is what is still to add.
pub fn held(
    o: &Outline,
    state: &cad_protocol::sketch::SketchState,
    frame: &[DVec3; 4],
) -> BTreeSet<cad_protocol::sketch::ConstraintId> {
    use cad_protocol::sketch::{GeoId, GeoRef, PointPos};
    if !o.on(frame) {
        return BTreeSet::new();
    }
    let theirs: Vec<(GeoId, Curve)> = state
        .geometry
        .iter()
        .filter_map(|g| Some((g.id, Curve::of(&g.geometry, frame)?)))
        .collect();
    // each of the outline's curves: the user's lying on it, and whether it
    // runs the other way (its start at the outline's end)
    let mut map: BTreeMap<i32, (GeoId, bool)> = BTreeMap::new();
    for g in &o.state.geometry {
        let Some(want) = Curve::of(&g.geometry, &o.frame) else {
            continue;
        };
        if let Some((id, c)) = theirs.iter().find(|(_, c)| c.lies_near(&want, o.tol)) {
            let flipped = match (c.ends(), want.ends()) {
                (Some([a, b]), Some([s, e])) => {
                    a.distance(e) + b.distance(s) < a.distance(s) + b.distance(e)
                }
                _ => false,
            };
            map.insert(g.id.0, (*id, flipped));
        }
    }
    let mapped = |r: &GeoRef| -> Option<(i32, PointPos)> {
        if r.geo.0 < 0 {
            return Some((r.geo.0, r.pos));
        }
        let (id, flipped) = map.get(&r.geo.0)?;
        let pos = match (r.pos, flipped) {
            (PointPos::Start, true) => PointPos::End,
            (PointPos::End, true) => PointPos::Start,
            (p, _) => p,
        };
        Some((id.0, pos))
    };
    let refs = |c: &cad_protocol::sketch::Constraint| {
        let mut v: Vec<(i32, PointPos)> = [Some(&c.first), c.second.as_ref(), c.third.as_ref()]
            .into_iter()
            .flatten()
            .map(|r| (r.geo.0, r.pos))
            .collect();
        v.sort_by_key(|(g, p)| (*g, *p as i32));
        v
    };
    o.state
        .constraints
        .iter()
        .filter(|c| {
            let Some(mut want) = [Some(&c.first), c.second.as_ref(), c.third.as_ref()]
                .into_iter()
                .flatten()
                .map(mapped)
                .collect::<Option<Vec<_>>>()
            else {
                return false;
            };
            want.sort_by_key(|(g, p)| (*g, *p as i32));
            state
                .constraints
                .iter()
                .any(|u| u.kind == c.kind && refs(u) == want)
        })
        .map(|c| c.id)
        .collect()
}

/// Where an outline step is, as the user goes through the sketch: the
/// app leads them through it, the plan saying only what to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// No sketch open, the plane not selected: click it.
    Plane,
    /// The plane selected: New Sketch.
    NewSketch,
    /// A sketch open on the plane, the outline not all drawn over: the
    /// drawing tool its next curve is drawn with, by its command.
    Draw(&'static str),
    /// Drawn over, and the plan gave relations or dimensions the sketch
    /// does not hold yet: it can still move this many ways. Exit Sketch
    /// still keeps it.
    Define(i32),
    /// Drawn over: Exit Sketch keeps it.
    Exit,
    /// A sketch open on another plane: Exit Sketch first.
    Elsewhere,
}

/// The plan showing, and where the user is in it.
#[derive(Clone, Debug)]
pub struct Guide {
    /// The document it is of: it shows while that one does.
    pub doc: DocId,
    /// None while a plan is coming.
    pub plan: Option<Plan>,
    /// A new plan was asked for (Ask for a New Plan): the card says one is
    /// being made.
    pub asked: bool,
    pub view: View,
    /// Each step's elements as the part names them: lit in the view, and
    /// what Do This Step for Me clicks. Empty for a step with none.
    pub refs: Vec<Vec<ElementRef>>,
    /// Steps passed with Next, and command steps run while current.
    pub acked: Vec<bool>,
    /// Tool steps whose tool the user finished with OK.
    pub finished: Vec<bool>,
    /// The tool open as the guide last looked.
    pub opened: Option<&'static str>,
    /// The values the tool had as it opened: a value step is done once one
    /// is entered.
    pub opened_with: BTreeMap<String, f64>,
    /// The feature the last tool step's OK made.
    pub made: Option<ObjectName>,
    /// What each step made, by step: the feature a tool step's OK made, the
    /// sketch an outline step's was kept as. A pick of what a step makes
    /// (`{"step": n}`) is found from it.
    pub made_of: BTreeMap<usize, ObjectName>,
    /// What the tree called each object the steps name as the plan came:
    /// what is said of one deleted since.
    pub called: BTreeMap<ObjectName, String>,
    /// Each outline step's outline, placed as the plan came.
    pub outlines: BTreeMap<usize, Outline>,
    /// Do This Step for Me was refused on step `i`, and why: the card says
    /// so under the step until the user is on another.
    pub refused: Option<(usize, cad_words::Text)>,
    /// A step before the one the user is on, gone back to with Back: the
    /// card shows it done, and it is the one ringed and lit, until Next goes
    /// on past it or where the user is changes.
    pub looking: Option<usize>,
    /// What the last look saw.
    pub seen: Seen,
    pub now: Now,
    /// When the plan came.
    pub since: Option<Instant>,
    /// Everything the part had a name for as the plan came: a sketch made
    /// since on an outline's plane is what that outline step made, when Next
    /// passed it.
    pub had: BTreeSet<ObjectName>,
}

impl Guide {
    /// A guide for `doc` whose plan is coming.
    pub fn planning(doc: DocId) -> Guide {
        Guide {
            doc,
            plan: None,
            asked: false,
            view: View::Step,
            refs: vec![],
            acked: vec![],
            finished: vec![],
            opened: None,
            opened_with: BTreeMap::new(),
            made: None,
            made_of: BTreeMap::new(),
            called: BTreeMap::new(),
            refused: None,
            outlines: BTreeMap::new(),
            looking: None,
            seen: Seen::default(),
            now: Now::Planning,
            since: None,
            had: BTreeSet::new(),
        }
    }

    /// The plan `plan` shown, its steps' elements `refs`, from what the app
    /// holds now, `seen`. The view the user chose stays.
    pub fn show(
        &mut self,
        plan: Plan,
        refs: Vec<Vec<ElementRef>>,
        called: BTreeMap<ObjectName, String>,
        seen: Seen,
    ) {
        let n = plan.steps.len();
        self.plan = Some(plan);
        self.asked = false;
        self.refs = refs;
        self.acked = vec![false; n];
        self.finished = vec![false; n];
        self.made = None;
        self.made_of = BTreeMap::new();
        self.called = called;
        self.refused = None;
        self.looking = None;
        self.opened = seen.tool;
        self.opened_with = seen.params.clone();
        self.seen = seen.clone();
        self.since = Some(Instant::now());
        self.had = seen.objects.clone();
        self.now = Now::Planning;
        self.update(seen);
    }

    /// The tool step whose tool step `i` is in.
    fn scope(plan: &Plan, i: usize) -> Option<usize> {
        let tool = plan.steps.get(i)?.tool?;
        (0..=i)
            .rev()
            .find(|&k| matches!(plan.steps[k].aim, Aim::Tool(_, t) if t.id == tool.id))
    }

    /// Takes in what the app holds now; whether where the user is changed.
    pub fn update(&mut self, seen: Seen) -> bool {
        let Some(plan) = &self.plan else {
            self.seen = seen;
            return false;
        };
        // a tool opened: its values as it starts
        if seen.tool != self.opened {
            self.opened = seen.tool;
            self.opened_with = seen.params.clone();
        }
        let mut done = vec![false; plan.steps.len()];
        for (i, st) in plan.steps.iter().enumerate() {
            let scope_done = Self::scope(plan, i).is_some_and(|k| self.finished[k]);
            let open = !scope_done && st.tool.is_some_and(|t| seen.tool == Some(t.id));
            // Next passes any step
            done[i] = self.acked[i]
                || match &st.aim {
                    Aim::Tool(_, t) => scope_done || seen.tool == Some(t.id),
                    Aim::Command(_) | Aim::Note | Aim::Option { to: None, .. } => self.acked[i],
                    Aim::Pick { input, .. } => scope_done || (open && seen.filled.contains(input)),
                    Aim::Value { param, to } => {
                        scope_done
                            || (open && seen.entered.contains(*param))
                            || (open
                                && seen.params.get(*param).is_some_and(|v| {
                                    to.is_some_and(|to| close(*v, to))
                                        || self
                                            .opened_with
                                            .get(*param)
                                            .is_some_and(|w| !close(*v, *w))
                                }))
                    }
                    Aim::Option {
                        option,
                        to: Some(c),
                    } => {
                        let want = match c {
                            Choice::On(b) => b.to_string(),
                            Choice::Is(id) => (*id).to_owned(),
                        };
                        scope_done || (open && seen.options.get(*option) == Some(&want))
                    }
                    Aim::Ok => scope_done,
                    Aim::Outline { .. } => {
                        self.outlines.get(&i).is_some_and(|o| o.drawn(&seen.curves))
                    }
                };
        }
        let now = match done.iter().position(|d| !d) {
            None => Now::Done,
            Some(i) => {
                let wanted = plan.steps[i].tool.map(|t| t.id);
                let lost = (i..plan.steps.len()).find_map(|k| {
                    self.refs.get(k)?.iter().find_map(|r| {
                        (!seen.objects.contains(&r.object)).then(|| {
                            self.called
                                .get(&r.object)
                                .cloned()
                                .unwrap_or_else(|| r.object.to_string())
                        })
                    })
                });
                match (seen.tool, lost) {
                    (_, Some(what)) => Now::Lost(i, what),
                    (Some(open), _) if Some(open) != wanted => Now::Off(
                        i,
                        seen.tool_title.clone().unwrap_or_else(|| open.to_owned()),
                    ),
                    _ => Now::Step(i),
                }
            }
        };
        // Done waits for the feature OK made to be in the tree (its reply
        // comes a tick after the tool closes), so the card and the agent
        // name it as the tree does
        if now == Now::Done
            && let Some(made) = &self.made
            && !seen.features.iter().any(|f| &f.0 == made)
        {
            self.seen = seen;
            return false;
        }
        self.seen = seen;
        let changed = now != self.now;
        self.now = now;
        if changed {
            self.looking = None;
        }
        changed
    }

    /// The tool `tool` closed, its feature `made` kept (OK) or not: OK
    /// finishes the first tool step of it not finished, and the steps in
    /// it. Any other close leaves them to be done again, those Next passed
    /// too: Cancel takes back what was done in the tool.
    pub fn closed(&mut self, tool: &str, kept: bool, made: Option<ObjectName>) {
        self.opened = None;
        let Some(plan) = &self.plan else { return };
        let first = (0..plan.steps.len()).find(|&k| {
            matches!(plan.steps[k].aim, Aim::Tool(_, t) if t.id == tool) && !self.finished[k]
        });
        if !kept {
            let passed: Vec<usize> = first
                .map(|k| {
                    (0..plan.steps.len())
                        .filter(|&i| i == k || Self::scope(plan, i) == Some(k))
                        .collect()
                })
                .unwrap_or_default();
            for i in passed {
                self.acked[i] = false;
            }
            return;
        }
        if let Some(k) = first {
            self.finished[k] = true;
            if let Some(m) = &made {
                self.made_of.insert(k, m.clone());
            }
            self.made = made;
            self.fill();
        }
    }

    /// Outline step `i`'s sketch was kept as `sketch`, which the tree calls
    /// `label`.
    pub fn kept(&mut self, i: usize, sketch: ObjectName, label: String) {
        self.called.insert(sketch.clone(), label);
        self.made_of.insert(i, sketch);
        self.fill();
    }

    /// The picks of what an earlier step makes, once it has made it.
    fn fill(&mut self) {
        let Some(plan) = &self.plan else { return };
        for (k, s) in plan.steps.iter().enumerate() {
            let Aim::Pick {
                made_by: Some(j), ..
            } = s.aim
            else {
                continue;
            };
            if let (Some(made), Some(refs)) = (self.made_of.get(&j), self.refs.get_mut(k)) {
                let want = vec![ElementRef {
                    object: made.clone(),
                    element: Default::default(),
                }];
                if *refs != want {
                    *refs = want;
                }
            }
        }
    }

    /// What the tree calls the feature the last OK made, once it is there.
    pub fn made_label(&self) -> Option<String> {
        let made = self.made.as_ref()?;
        Some(
            self.seen
                .features
                .iter()
                .find(|f| &f.0 == made)
                .map_or_else(|| made.to_string(), |f| f.1.clone()),
        )
    }

    /// The step the user is on, counted from 0, every step's count once all
    /// are done; none planning, off the plan or missing what it needs.
    fn at(&self) -> Option<usize> {
        match self.now {
            Now::Step(i) => Some(i),
            Now::Done => Some(self.plan.as_ref()?.steps.len()),
            _ => None,
        }
    }

    /// Whether Back has a step before to show.
    pub fn can_back(&self) -> bool {
        self.looking.or_else(|| self.at()).is_some_and(|k| k > 0)
    }

    /// Back: the step before the one showing, shown done; whether it went.
    pub fn back(&mut self) -> bool {
        if !self.can_back() {
            return false;
        }
        self.looking = self.looking.or_else(|| self.at()).map(|k| k - 1);
        true
    }

    /// Next: on a step gone back to, on to the one after it; else the step
    /// the user is on passed, whatever it is and whether or not the app saw
    /// it done. An outline passed with a
    /// sketch open on its plane made that sketch. Whether it moved on.
    pub fn next(&mut self) -> bool {
        if let Some(k) = self.looking {
            self.looking = self.at().filter(|&at| k + 1 < at).map(|_| k + 1);
            return true;
        }
        let Some(i) = self.now.step() else {
            return false;
        };
        if let (Some(o), Some(s)) = (self.outlines.get(&i), &self.seen.sketch)
            && let Some(name) = &s.name
            && !self.made_of.contains_key(&i)
            && o.on(&s.frame)
        {
            self.made_of.insert(i, name.clone());
            self.fill();
        }
        self.acked[i] = true;
        let seen = self.seen.clone();
        self.update(seen);
        true
    }

    /// The command `id` ran: a command step waiting for it is done.
    pub fn ran(&mut self, id: &str) -> bool {
        let Some(i) = self.now.step() else {
            return false;
        };
        let hit = self
            .plan
            .as_ref()
            .and_then(|p| p.steps.get(i))
            .is_some_and(|s| matches!(s.aim, Aim::Command(c) if c == id));
        if !hit {
            return false;
        }
        self.acked[i] = true;
        let seen = self.seen.clone();
        self.update(seen)
    }

    /// The step the user is on (off the plan included).
    pub fn step(&self) -> Option<(usize, &Step)> {
        let i = self.now.step()?;
        Some((i, self.plan.as_ref()?.steps.get(i)?))
    }

    /// The outline of the step showing, if it is one.
    pub fn outline(&self) -> Option<&Outline> {
        let (i, _) = self.shown()?;
        self.outlines.get(&i)
    }

    /// Where the outline step the user is on stands; none on any other
    /// step, gone back to one, or with the sketch kept.
    pub fn phase(&self) -> Option<Phase> {
        if self.looking.is_some() {
            return None;
        }
        let (i, step) = self.live()?;
        if !matches!(step.aim, Aim::Outline { .. }) {
            return None;
        }
        let o = self.outlines.get(&i)?;
        Some(match &self.seen.sketch {
            Some(s) if !o.on(&s.frame) => Phase::Elsewhere,
            Some(s) if !o.drawn(&s.curves) => Phase::Draw(o.tool(&s.curves)),
            // until it holds every relation and dimension shown, or can
            // move no more (the user's own way of defining it)
            Some(s)
                if o.defines && s.dof > 0 && !o.shown.is_subset(&held(o, &s.state, &s.frame)) =>
            {
                Phase::Define(s.dof)
            }
            Some(_) => Phase::Exit,
            None if self.seen.selected.contains(&o.plane) => Phase::NewSketch,
            None => Phase::Plane,
        })
    }

    /// The step gone back to with Back, if one is.
    pub fn looked(&self) -> Option<(usize, &Step)> {
        let k = self.looking?;
        Some((k, self.plan.as_ref()?.steps.get(k)?))
    }

    /// The step whose target is ringed and lit and whose words the card
    /// says: the one gone back to, else the one the user is on (`live`).
    pub fn shown(&self) -> Option<(usize, &Step)> {
        self.looked().or_else(|| self.live())
    }

    /// The step the user is on, neither off the plan nor missing what it
    /// needs: what Do This Step for Me does.
    pub fn live(&self) -> Option<(usize, &Step)> {
        match self.now {
            Now::Step(_) => self.step(),
            _ => None,
        }
    }
}

/// Two values the same, near enough for a typed one.
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(1.0)
}

/// The agent's `guide.wait`, held until where the user is changes.
pub struct Wait {
    /// The script's request, answered once.
    pub answer: crossbeam_channel::Sender<cad_script::Answer>,
    pub id: u64,
    pub doc: DocId,
    /// Where the user was as it was asked.
    pub from: Now,
    pub until: Instant,
}

/// What the user did that the agent hears from `guide.wait`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// Ask for a New Plan, and why: where the plan stopped fitting.
    Asked(String),
    /// The user ended the guide (×, Close), or its document closed.
    Ended,
}

/// Show Me How's state in the app: the guide showing, and the agent's
/// questions held on it.
#[derive(Default)]
pub struct ShowMe {
    pub guide: Option<Guide>,
    /// The agent that last spoke to the guide, as the card names it
    /// ("Claude Code is making a plan.").
    pub agent: Option<&'static str>,
    pub waits: Vec<Wait>,
    /// What the user did that no wait has heard yet, by document.
    pub told: Vec<(DocId, Told)>,
}

/// How a step stands, for its dot and its row in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Done,
    Now,
    Next,
}

/// One step's row in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub n: usize,
    pub text: String,
    pub mark: Mark,
}

/// What the card says now, worked out apart from drawing it
/// (`show_me_view` draws it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub title: String,
    /// A plan is being made: who makes it, as the card says it.
    pub planning: Option<String>,
    /// "Step 2 of 6".
    pub step_line: String,
    pub marks: Vec<Mark>,
    pub view: View,
    /// The step's words and tip (Step).
    pub text: String,
    pub tip: String,
    /// Every step (List).
    pub rows: Vec<Row>,
    /// Off the plan or something lost: what happened, and what to do.
    pub warn: Option<(String, String)>,
    /// Every step done: what was made, and how it is changed.
    pub done: Option<(String, String)>,
    /// What Do This Step for Me does, for its tooltip; none where the step
    /// cannot be done for the user.
    pub can_do: Option<String>,
    /// Do This Step for Me shows, greyed, saying why it waits.
    pub do_waits: Option<String>,
    /// Ask for a New Plan, and its tooltip: off the plan or something lost.
    pub ask: Option<String>,
    /// Do This Step for Me was refused on this step: why.
    pub refused: Option<cad_words::Text>,
    /// The step showing is one done, gone back to with Back.
    pub looked: bool,
    /// What to click now inside the step, where the app leads the user
    /// through it (an outline's sketch).
    pub how: Option<String>,
    /// Back shows (Step): there is a step before the one showing.
    pub back: bool,
    /// Next shows: on every step.
    pub next: bool,
    /// Next is the card's main button: the step has nothing to click, or it
    /// is a step gone back to.
    pub next_main: bool,
    pub close: bool,
}

/// A value as Do This Step for Me types it.
pub fn typed(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// What the guide rings now: each control drawn for one of these asks
/// whether it is it (`AppState::guide_ringed`) and draws the ring itself,
/// so the ring follows the control wherever this user's layout puts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A command's button on the bar (its tab first, or More, where it is
    /// not showing).
    Command(&'static str),
    /// A tool's pick box, by its input's id.
    Input(&'static str),
    /// A tool's value field, by its param's id.
    Param(&'static str),
    /// A tool's option control, by its id.
    Option(&'static str),
    /// The tray's OK.
    Ok,
    /// The tray's Cancel: the way back from another tool.
    Cancel,
    /// A row of the Features panel: what the guide made.
    Feature(ObjectName),
}

/// Where a ring's words go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Below,
    Right,
}

/// A ring: the step's number on it, and words beside it where the control
/// says nothing itself (a small bar button's name, "Double-click to edit").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ring {
    pub n: Option<usize>,
    pub words: Option<(String, Side)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_commands::CommandRegistry;
    use cad_protocol::sketch::{ConstraintId, ConstraintKind, Geometry, SketchState};
    use serde_json::{Value, json};
    use std::f64::consts::FRAC_PI_2;

    const PATTERN: &str = "feature.circular_pattern";

    /// A plan of `steps`, read as the app reads one.
    fn plan(steps: Value) -> Plan {
        let reg = CommandRegistry::with_builtins();
        cad_script::show_me::read(&json!({"title": "A plan", "steps": steps}), &|c| {
            reg.get(c).map(|s| s.id.0)
        })
        .expect("the plan reads")
    }

    /// The pattern of `help show`'s example: the tool opened, its two boxes,
    /// a value, a tip about an option, OK.
    fn pattern() -> Plan {
        plan(json!([
            {"say": "Open Circular Pattern.", "command": "circular_pattern"},
            {"say": "Click the cube.", "pick": "features"},
            {"say": "Click the centre line.", "pick": "axis"},
            {"say": "Type 6 in Instances.", "value": "count", "to": 6},
            {"say": "Leave Equal spacing on.", "option": "equal"},
            {"say": "Click OK.", "ok": true}]))
    }

    /// `plan` shown from `seen`, its steps naming nothing on the part.
    fn guide(plan: Plan, seen: Seen) -> Guide {
        let n = plan.steps.len();
        let mut g = Guide::planning(DocId(1));
        g.show(plan, vec![vec![]; n], BTreeMap::new(), seen);
        g
    }

    /// Circular Pattern open, its boxes holding `filled`, its values
    /// `params`.
    fn open(filled: &[&'static str], params: &[(&str, f64)]) -> Seen {
        Seen {
            tool: Some(PATTERN),
            tool_title: Some("Circular Pattern".into()),
            filled: filled.iter().copied().collect(),
            params: params.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect(),
            ..Seen::default()
        }
    }

    /// Its values as it opens.
    const AS_OPENED: &[(&str, f64)] = &[("count", 4.0), ("angle", 360.0)];

    fn whole(name: &str) -> ElementRef {
        ElementRef {
            object: ObjectName::from(name),
            element: Default::default(),
        }
    }

    /// The user goes through the plan as it says: each step done is passed
    /// over, whatever order its clicks come in; a value is done once one
    /// is entered; a tip is passed by Next; OK is done once its feature is
    /// in the tree, which the card and the agent then name.
    #[test]
    fn the_guide_follows_the_user_through_the_plan() {
        let mut g = guide(pattern(), Seen::default());
        assert_eq!(g.now, Now::Step(0));
        g.update(open(&[], AS_OPENED));
        assert_eq!(g.now, Now::Step(1));
        // the centre line first: still on the cube
        g.update(open(&["axis"], AS_OPENED));
        assert_eq!(g.now, Now::Step(1));
        // the cube then: past both
        g.update(open(&["axis", "features"], AS_OPENED));
        assert_eq!(g.now, Now::Step(3), "the value as it opened is not entered");
        g.update(open(
            &["axis", "features"],
            &[("count", 5.0), ("angle", 360.0)],
        ));
        assert_eq!(g.now, Now::Step(4), "any value entered does it");
        assert!(g.next(), "a tip is passed by Next");
        assert_eq!(g.now, Now::Step(5));
        let made = ObjectName::from("CircularPattern1");
        g.closed(PATTERN, true, Some(made.clone()));
        assert!(
            !g.update(Seen::default()),
            "done once its feature is in the tree"
        );
        assert_eq!(g.now, Now::Step(5));
        let tree = Seen {
            features: vec![(made, "Circular Pattern1".into())],
            ..Seen::default()
        };
        assert!(g.update(tree));
        assert_eq!(g.now, Now::Done);
        assert_eq!(g.made_label().as_deref(), Some("Circular Pattern1"));
    }

    /// A value typed as the step says does it too, even when the tool
    /// opened with it.
    #[test]
    fn a_value_at_what_the_step_types_is_done() {
        let mut g = guide(pattern(), Seen::default());
        g.update(open(
            &["features", "axis"],
            &[("count", 6.0), ("angle", 360.0)],
        ));
        assert_eq!(g.now, Now::Step(4));
    }

    /// Cancel undoes what was done in the tool: the guide goes back to the
    /// step that opens it, and the tool opened again starts its steps
    /// again.
    #[test]
    fn cancel_goes_back_to_the_step_that_opens_the_tool() {
        let mut g = guide(pattern(), open(&["features", "axis"], AS_OPENED));
        assert_eq!(
            g.now,
            Now::Step(3),
            "what was done before the plan came counts"
        );
        g.closed(PATTERN, false, None);
        g.update(Seen::default());
        assert_eq!(g.now, Now::Step(0));
        g.update(open(&[], AS_OPENED));
        assert_eq!(g.now, Now::Step(1));
    }

    /// Another tool open is off the plan, saying which; nothing is done for
    /// the user there, and closing it is back on the plan.
    #[test]
    fn another_tool_open_is_off_the_plan() {
        let mut g = guide(pattern(), Seen::default());
        g.update(Seen {
            tool: Some("feature.fillet"),
            tool_title: Some("Fillet".into()),
            ..Seen::default()
        });
        assert_eq!(g.now, Now::Off(0, "Fillet".into()));
        assert_eq!(g.now.word(), "off");
        assert_eq!(
            g.now.why(),
            "Fillet is open, but this step needs a different tool"
        );
        assert!(g.live().is_none(), "Do This Step for Me waits");
        assert_eq!(
            g.step().map(|s| s.0),
            Some(0),
            "the step is still the one it was on"
        );
        g.update(Seen::default());
        assert_eq!(g.now, Now::Step(0));
    }

    /// Something a step from here on needs, deleted, is lost, named as the
    /// tree called it when the plan came; Undo bringing it back is back on
    /// the plan.
    #[test]
    fn something_a_step_needs_deleted_is_lost() {
        let p = pattern();
        let mut refs = vec![vec![]; p.steps.len()];
        refs[1] = vec![whole("Extrude1")];
        let called = BTreeMap::from([(ObjectName::from("Extrude1"), "Cube".to_owned())]);
        let with = Seen {
            objects: BTreeSet::from([ObjectName::from("Extrude1")]),
            ..Seen::default()
        };
        let mut g = Guide::planning(DocId(1));
        g.show(p, refs, called, with.clone());
        assert_eq!(g.now, Now::Step(0));
        g.update(Seen::default());
        assert_eq!(g.now, Now::Lost(0, "Cube".into()));
        assert_eq!(g.now.why(), "Cube was deleted, and the plan needs it");
        g.update(with);
        assert_eq!(g.now, Now::Step(0));
    }

    /// An option the step sets is done once it is so, a switch as a choice;
    /// it is not passed by Next.
    #[test]
    fn an_option_the_step_sets_is_done_once_set() {
        let mut g = guide(
            plan(json!([
                {"say": "Open it.", "command": "circular_pattern"},
                {"say": "Click Bodies.", "option": "of", "to": "bodies"},
                {"say": "Turn Equal spacing off.", "option": "equal", "to": false},
                {"say": "Click OK.", "ok": true}])),
            Seen::default(),
        );
        let with = |of: &str, equal: &str| Seen {
            options: BTreeMap::from([("of".into(), of.into()), ("equal".into(), equal.into())]),
            ..open(&[], AS_OPENED)
        };
        g.update(with("features", "true"));
        assert_eq!(g.now, Now::Step(1));
        g.update(with("bodies", "true"));
        assert_eq!(g.now, Now::Step(2));
        g.update(with("bodies", "false"));
        assert_eq!(g.now, Now::Step(3));
    }

    /// A command step is done when its command runs while it is the step,
    /// and a note by Next.
    #[test]
    fn a_command_step_is_done_when_it_runs() {
        let mut g = guide(
            plan(json!([{"say": "Fit the view.", "command": "view.fit"}, {"say": "Look at it."}])),
            Seen::default(),
        );
        assert!(!g.ran("view.zoom_in"));
        assert_eq!(g.now, Now::Step(0));
        assert!(g.ran("view.fit"));
        assert_eq!(g.now, Now::Step(1));
        assert!(!g.ran("view.fit"), "on a note, a command does nothing");
        assert!(g.next());
        assert_eq!(g.now, Now::Done);
    }

    /// Back shows the step before, done, ringed in place of the one the
    /// user is on, which Do This Step for Me still does; Next goes on to
    /// the step the user is on, and so does any change to where they are.
    #[test]
    fn back_shows_a_step_done_until_next_or_a_change() {
        assert!(
            !guide(pattern(), Seen::default()).can_back(),
            "nothing before the first"
        );
        let mut g = guide(pattern(), open(&["features", "axis"], AS_OPENED));
        assert!(g.back());
        assert_eq!(g.looked().map(|s| s.0), Some(2));
        assert_eq!(g.shown().map(|s| s.0), Some(2));
        assert_eq!(g.live().map(|s| s.0), Some(3));
        assert!(g.back() && g.back());
        assert_eq!(g.looked().map(|s| s.0), Some(0));
        assert!(!g.can_back() && !g.back());
        assert!(g.next());
        assert_eq!(g.looking, Some(1));
        assert!(g.next() && g.next());
        assert_eq!(g.looking, None);
        assert_eq!(g.shown().map(|s| s.0), Some(3));
        g.back();
        g.update(open(
            &["features", "axis"],
            &[("count", 6.0), ("angle", 360.0)],
        ));
        assert_eq!(g.now, Now::Step(4));
        assert_eq!(g.looking, None);
        // every step done: Back shows the last
        let mut done = guide(
            plan(json!([{"say": "Look."}, {"say": "And here."}])),
            Seen::default(),
        );
        done.next();
        done.next();
        assert_eq!(done.now, Now::Done);
        assert!(done.back());
        assert_eq!(done.looked().map(|s| s.0), Some(1));
    }

    /// A pick of what an earlier step makes names it once it is made: the
    /// feature a tool step's OK made, the sketch an outline step kept.
    #[test]
    fn a_pick_of_what_a_step_makes_names_it_once_made() {
        let mut g = guide(
            plan(json!([
                {"say": "Draw a square.", "outline": {"on": "Top Plane",
                    "shapes": [{"rectangle": [[0, 0], [20, 20]]}]}},
                {"say": "Open Extrude.", "command": "extrude"},
                {"say": "Click the sketch.", "pick": "profile", "elements": {"step": 1}},
                {"say": "Click OK.", "ok": true},
                {"say": "Open Circular Pattern.", "command": "circular_pattern"},
                {"say": "Click the block.", "pick": "features", "elements": {"step": 2}},
                {"say": "Click OK.", "ok": true}])),
            Seen::default(),
        );
        assert!(
            g.refs[2].is_empty() && g.refs[5].is_empty(),
            "nothing made yet"
        );
        g.kept(0, ObjectName::from("Sketch1"), "Square".into());
        assert_eq!(g.refs[2], vec![whole("Sketch1")]);
        assert_eq!(
            g.called
                .get(&ObjectName::from("Sketch1"))
                .map(String::as_str),
            Some("Square")
        );
        g.closed("feature.extrude", true, Some(ObjectName::from("Extrude1")));
        assert_eq!(g.refs[5], vec![whole("Extrude1")]);
        assert_eq!(g.made_of.get(&1), Some(&ObjectName::from("Extrude1")));
        // a second OK of the same tool finishes the next step of it
        g.closed("feature.extrude", true, Some(ObjectName::from("Extrude2")));
        assert_eq!(
            g.refs[5],
            vec![whole("Extrude1")],
            "only a step of its plan"
        );
    }

    /// Top Plane's frame: [origin, x, y, normal].
    const TOP: [DVec3; 4] = [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z];

    fn on_top(g: Geometry) -> Curve {
        Curve::of(&g, &TOP).expect("a curve")
    }

    fn line(a: [f64; 2], b: [f64; 2]) -> Curve {
        on_top(Geometry::Line { start: a, end: b })
    }

    fn arc(radius: f64, from: f64, to: f64) -> Curve {
        on_top(Geometry::Arc {
            center: [0.0, 0.0],
            radius,
            start_angle: from.to_radians(),
            end_angle: to.to_radians(),
        })
    }

    /// A curve lies on another where every point along each is within the
    /// tolerance of the other: a line either way round, a circle on another
    /// plane or a whole circle over an arc of it never.
    #[test]
    fn a_curve_lies_on_another_near_it() {
        let a = line([0.0, 0.0], [40.0, 0.0]);
        assert!(
            line([40.0, 0.05], [0.05, 0.0]).lies_on(&a),
            "either way round"
        );
        assert!(!line([0.0, 0.0], [40.0, 0.5]).lies_on(&a));
        assert!(line([0.0, 0.0], [40.0, 0.5]).lies_near(&a, 1.0));
        assert!(
            !line([0.0, 0.0], [20.0, 0.0]).lies_near(&a, 1.0),
            "half of it"
        );
        let point = on_top(Geometry::Point { at: [0.0, 0.0] });
        assert!(
            !point.lies_near(&a, 1.0) && !a.lies_near(&point, 1.0),
            "a point is a point"
        );
        assert!(point.lies_on(&on_top(Geometry::Point { at: [0.05, 0.0] })));
        let circle = |r: f64| Geometry::Circle {
            center: [0.0, 0.0],
            radius: r,
        };
        let flipped = [DVec3::ZERO, DVec3::Y, DVec3::X, -DVec3::Z];
        assert!(on_top(circle(5.0)).lies_on(&Curve::of(&circle(5.05), &flipped).unwrap()));
        let upright = [DVec3::ZERO, DVec3::X, DVec3::Z, -DVec3::Y];
        assert!(!on_top(circle(5.0)).lies_near(&Curve::of(&circle(5.0), &upright).unwrap(), 1.0));
        // an arc across 0°, as either end says it
        assert!(arc(5.0, 330.0, 30.0).lies_on(&arc(5.0, -30.0, 30.0)));
        assert!(!arc(5.0, 0.0, 90.0).lies_near(&arc(5.0, 0.0, 180.0), 0.5));
        assert!(
            !on_top(circle(5.0)).lies_near(&arc(5.0, 0.0, 270.0), 0.5),
            "a circle is no arc"
        );
        assert!(!arc(5.0, 0.0, 270.0).lies_near(&on_top(circle(5.0)), 0.5));
        // an ellipse, and a spline by its control points as the Bezier tool
        // makes one
        let ellipse = |a: f64| Geometry::Ellipse {
            center: [10.0, 0.0],
            major_radius: 8.0,
            minor_radius: 3.0,
            angle: a,
        };
        assert!(on_top(ellipse(0.0)).lies_near(&on_top(ellipse(0.02)), 0.5));
        assert!(!on_top(ellipse(0.0)).lies_near(&on_top(ellipse(FRAC_PI_2)), 0.5));
        let bezier = |p: [[f64; 2]; 4]| {
            on_top(cad_sketch::spline::by_poles_of_degree(&p, 3).expect("a spline"))
        };
        let s = bezier([[0.0, 0.0], [10.0, 10.0], [20.0, -10.0], [30.0, 0.0]]);
        assert!(s.lies_near(
            &bezier([[0.3, 0.0], [10.0, 10.5], [20.0, -10.0], [30.0, 0.2]]),
            1.0
        ));
        assert!(!s.lies_near(
            &bezier([[0.0, 0.0], [10.0, -10.0], [20.0, 10.0], [30.0, 0.0]]),
            1.0
        ));
        assert!(
            !s.lies_near(&line([0.0, 0.0], [30.0, 0.0]), 1.0),
            "its ends alone"
        );
        // a spline the sketch cannot evaluate is no curve at all
        let broken = Geometry::BSpline {
            poles: vec![[0.0, 0.0], [1.0, 1.0]],
            weights: vec![],
            knots: vec![0.0],
            multiplicities: vec![1],
            degree: 3,
            periodic: false,
        };
        assert!(Curve::of(&broken, &TOP).is_none());
    }

    /// Comparing what is drawn is quick on a big part: every kept curve made
    /// again, as each look makes them, a few hundred splines among them, and
    /// an outline of a dozen curves compared against the four thousand, most
    /// far away, within a quarter of the click budget.
    #[test]
    fn a_big_part_is_compared_within_the_budget() {
        let o = ell();
        let mut kept: Vec<Geometry> = (0..4000)
            .map(|k| {
                let (x, y) = ((k % 60) as f64 * 50.0 + 200.0, (k / 60) as f64 * 50.0);
                match k % 8 {
                    0 => cad_sketch::spline::by_poles_of_degree(
                        &[
                            [x, y],
                            [x + 10.0, y + 20.0],
                            [x + 25.0, y - 10.0],
                            [x + 40.0, y + 5.0],
                        ],
                        3,
                    )
                    .expect("a spline"),
                    1 | 2 => Geometry::Circle {
                        center: [x, y],
                        radius: 12.0,
                    },
                    3 => Geometry::Ellipse {
                        center: [x, y],
                        major_radius: 15.0,
                        minor_radius: 5.0,
                        angle: 0.3,
                    },
                    _ => Geometry::Line {
                        start: [x, y],
                        end: [x + 30.0, y + 10.0],
                    },
                }
            })
            .collect();
        // a few near it, not on it
        kept.extend((0..40).map(|k| Geometry::Line {
            start: [k as f64, 1.0],
            end: [k as f64 + 20.0, 15.0],
        }));
        let start = std::time::Instant::now();
        for _ in 0..10 {
            let curves: Vec<Curve> = kept.iter().filter_map(|g| Curve::of(g, &TOP)).collect();
            assert!(!o.drawn(&curves));
            o.tool(&curves);
        }
        let each = start.elapsed() / 10;
        assert!(each < crate::perf::TEST_BUDGET / 4, "{each:?} a look");
    }

    /// A sketch of `ops` as the sketcher applies them, unsolved.
    fn sketch(ops: Value) -> SketchState {
        use cad_sketch::ops;
        let mut state = SketchState::default();
        let mut expression = |_: &mut SketchState, _, _| Ok(());
        let mut ctx = ops::Ctx {
            journal: &mut ops::NoJournal,
            expression: &mut expression,
            links: ops::Refusal::NotBuilt(cad_words::Text::verbatim("Nothing linked")),
            picked: vec![],
            plane: None,
        };
        ops::apply(&mut state, serde_json::from_value(ops).unwrap(), &mut ctx).unwrap();
        state
    }

    fn add_line(a: [f64; 2], b: [f64; 2]) -> Value {
        json!({"op": "add_geometry", "geometry": {"type": "line", "start": a, "end": b}})
    }

    fn relate(
        kind: &str,
        first: (i32, &str),
        second: Option<(i32, &str)>,
        value: Option<f64>,
    ) -> Value {
        let end = |(geo, pos): (i32, &str)| json!({"geo": geo, "pos": pos});
        let mut r = json!({"op": "add_constraint", "kind": kind, "first": end(first)});
        if let Some(s) = second {
            r["second"] = end(s);
        }
        if let Some(v) = value {
            r["value"] = json!(v);
        }
        r
    }

    /// An L on Top Plane, 40 along and 20 up from the origin: a horizontal
    /// and a vertical line, their ends joined, each dimensioned; drawn by
    /// Line, a tenth of its size near enough.
    fn ell() -> Outline {
        let state = sketch(json!([
            add_line([0.0, 0.0], [40.0, 0.0]),
            add_line([40.0, 0.0], [40.0, 20.0]),
            relate("horizontal", (0, "none"), None, None),
            relate("vertical", (1, "none"), None, None),
            relate("coincident", (0, "end"), Some((1, "start")), None),
            relate("distance", (0, "none"), None, Some(40.0)),
            relate("distance", (1, "none"), None, Some(20.0)),
        ]));
        let geometry = state
            .geometry
            .iter()
            .map(|g| (g.geometry.clone(), false))
            .collect();
        let shown = state.constraints.iter().map(|c| c.id).collect();
        Outline {
            plane: ObjectName::from("XY_Plane"),
            plane_label: "Top Plane".into(),
            frame: TOP,
            geometry,
            state,
            defines: true,
            shown,
            tools: vec![("sketch.line", 1), ("sketch.line", 1)],
            tol: 4.0,
            clicks: vec![],
        }
    }

    /// Drawn over once a curve lies near each of its curves, roughly: its
    /// dimensions make it exact. The tool asked for is the next shape's.
    #[test]
    fn an_outline_is_drawn_over_roughly_shape_by_shape() {
        let o = ell();
        let rough = [
            line([0.5, 0.0], [41.0, 1.0]),
            line([41.0, 1.0], [39.0, 22.0]),
        ];
        assert!(!o.drawn(&[]));
        assert!(!o.drawn(&rough[..1]));
        assert!(o.drawn(&rough));
        assert!(
            !o.drawn(&[line([0.0, 0.0], [30.0, 0.0]), rough[1].clone()]),
            "too far"
        );
        // the tool of the first shape not drawn over yet
        let two_tools = Outline {
            tools: vec![("sketch.line", 1), ("sketch.circle", 1)],
            ..o.clone()
        };
        assert_eq!(two_tools.tool(&[]), "sketch.line");
        assert_eq!(two_tools.tool(&rough[..1]), "sketch.circle");
        assert!(
            o.on(&[DVec3::new(9.0, 9.0, 0.05), DVec3::Y, DVec3::X, -DVec3::Z]),
            "either way up"
        );
        assert!(!o.on(&[DVec3::new(0.0, 0.0, 1.0), DVec3::X, DVec3::Y, DVec3::Z]));
        assert!(!o.on(&[DVec3::ZERO, DVec3::X, DVec3::Z, DVec3::Y]));
    }

    /// The relations and dimensions a sketch holds of the outline's: the
    /// same kind between the curves drawn over its curves, a line drawn the
    /// other way round with its ends swapped.
    #[test]
    fn what_a_sketch_holds_of_the_outlines_relations_is_known() {
        let o = ell();
        // the vertical line drawn first and downwards
        let user = sketch(json!([
            add_line([40.0, 21.0], [40.5, 0.0]),
            add_line([0.0, 0.0], [40.5, 0.0]),
            relate("vertical", (0, "none"), None, None),
            relate("coincident", (1, "end"), Some((0, "end")), None),
            relate("distance", (0, "none"), None, Some(20.0)),
        ]));
        let id = |kind: ConstraintKind, geo: i32| -> ConstraintId {
            o.state
                .constraints
                .iter()
                .find(|c| c.kind == kind && c.first.geo.0 == geo)
                .map(|c| c.id)
                .expect("the outline has it")
        };
        let has = held(&o, &user, &TOP);
        let want = BTreeSet::from([
            id(ConstraintKind::Vertical, 1),
            id(ConstraintKind::Coincident, 0),
            id(ConstraintKind::Distance, 1),
        ]);
        assert_eq!(has, want);
        assert!(
            held(&o, &user, &[DVec3::Z, DVec3::X, DVec3::Y, DVec3::Z]).is_empty(),
            "another plane"
        );
    }

    /// An outline step's sketch, as the app leads the user through it.
    fn sketching(curves: Vec<Curve>, dof: i32, frame: [DVec3; 4]) -> Seen {
        Seen {
            sketch: Some(OpenSketch {
                name: Some(ObjectName::from("Sketch9")),
                frame,
                tool: None,
                dof,
                curves,
                state: SketchState::default(),
            }),
            ..Seen::default()
        }
    }

    /// The app leads an outline step through its sketch: the plane, New
    /// Sketch, the drawing tool, its relations and dimensions until it is
    /// fully defined (or held as the plan has them), Exit Sketch.
    #[test]
    fn an_outline_step_is_led_through_its_sketch() {
        let o = ell();
        let p = plan(json!([
            {"say": "Draw an L.", "outline": {"on": "Top Plane",
                "shapes": [{"line": [[0, 0], [40, 0]]}, {"line": [[40, 0], [40, 20]]}]}},
            {"say": "Look at it."}]));
        let mut g = guide(p, Seen::default());
        g.outlines.insert(0, o.clone());
        g.update(Seen::default());
        assert_eq!(g.phase(), Some(Phase::Plane));
        g.update(Seen {
            selected: BTreeSet::from([o.plane.clone()]),
            ..Seen::default()
        });
        assert_eq!(g.phase(), Some(Phase::NewSketch));
        g.update(sketching(
            vec![],
            4,
            [DVec3::Z, DVec3::X, DVec3::Y, DVec3::Z],
        ));
        assert_eq!(g.phase(), Some(Phase::Elsewhere));
        g.update(sketching(vec![], 4, TOP));
        assert_eq!(g.phase(), Some(Phase::Draw("sketch.line")));
        let drawn = vec![
            line([0.0, 0.0], [40.0, 0.0]),
            line([40.0, 0.0], [40.0, 20.0]),
        ];
        g.update(sketching(drawn.clone(), 3, TOP));
        assert_eq!(g.phase(), Some(Phase::Define(3)));
        g.update(sketching(drawn.clone(), 0, TOP));
        assert_eq!(
            g.phase(),
            Some(Phase::Exit),
            "fully defined the user's own way"
        );
        let loose = Outline {
            defines: false,
            ..o.clone()
        };
        g.outlines.insert(0, loose);
        g.update(sketching(drawn.clone(), 3, TOP));
        assert_eq!(
            g.phase(),
            Some(Phase::Exit),
            "nothing asked of it but its curves"
        );
        assert_eq!(g.now, Now::Step(0), "done only once it is kept");
        // kept: its curves are the part's, and the step is done
        g.update(Seen {
            curves: drawn,
            ..Seen::default()
        });
        assert_eq!(g.now, Now::Step(1));
        assert_eq!(g.phase(), None, "a note has no sketch to lead");
        // Next passes it before the sketch starts
        let mut g = guide(
            plan(json!([{"say": "Draw it.", "outline": {"on": "Top Plane",
                "shapes": [{"line": [[0, 0], [40, 0]]}]}}])),
            Seen::default(),
        );
        g.outlines.insert(0, o);
        g.update(Seen::default());
        assert_eq!(g.phase(), Some(Phase::Plane));
        assert!(g.next());
        assert_eq!(g.now, Now::Done);
    }

    /// Next passes any step, whether or not the app sees it done: a box, a
    /// value, a tool never opened; off the plan, the step that is off.
    /// Cancel takes back what was done in its tool, Next's passes with it.
    #[test]
    fn next_passes_any_step_and_cancel_takes_it_back() {
        let mut g = guide(pattern(), open(&[], AS_OPENED));
        assert_eq!(g.now, Now::Step(1));
        assert!(g.next() && g.next());
        assert_eq!(g.now, Now::Step(3), "both boxes passed, nothing in them");
        assert!(g.next());
        assert_eq!(g.now, Now::Step(4), "the value passed as it opened");
        g.closed(PATTERN, false, None);
        g.update(Seen::default());
        assert_eq!(
            g.now,
            Now::Step(0),
            "Cancel takes back the steps in its tool"
        );
        // a tool step passed without its tool: its box is next, the tool shut
        assert!(g.next());
        assert_eq!(g.now, Now::Step(1));
        // off the plan, Next passes the step that is off
        let mut g = guide(pattern(), Seen::default());
        g.update(Seen {
            tool: Some("feature.fillet"),
            tool_title: Some("Fillet".into()),
            ..Seen::default()
        });
        assert_eq!(g.now, Now::Off(0, "Fillet".into()));
        assert!(g.next());
        assert_eq!(g.now, Now::Off(1, "Fillet".into()));
        // nothing left to pass
        let mut done = guide(plan(json!([{"say": "Look."}])), Seen::default());
        assert!(done.next());
        assert_eq!(done.now, Now::Done);
        assert!(!done.next());
    }

    /// An outline passed by Next with a sketch open on its plane made that
    /// sketch, drawn as it is: a later pick of what it makes names it.
    #[test]
    fn an_outline_passed_mid_sketch_made_the_sketch_open() {
        let mut g = guide(
            plan(json!([
                {"say": "Draw an L.", "outline": {"on": "Top Plane",
                    "shapes": [{"line": [[0, 0], [40, 0]]}, {"line": [[40, 0], [40, 20]]}]}},
                {"say": "Open Extrude.", "command": "extrude"},
                {"say": "Click the sketch.", "pick": "profile", "elements": {"step": 1}}])),
            Seen::default(),
        );
        g.outlines.insert(0, ell());
        // drawn otherwise: a circle where the L goes
        let circle = Curve::of(
            &cad_protocol::sketch::Geometry::Circle {
                center: [20.0, 10.0],
                radius: 8.0,
            },
            &TOP,
        );
        // the sketch open is the part's, as the app sees it
        let mut seen = sketching(circle.into_iter().collect(), 3, TOP);
        seen.objects.insert(ObjectName::from("Sketch9"));
        g.update(seen);
        assert_eq!(g.phase(), Some(Phase::Draw("sketch.line")));
        assert!(g.next());
        assert_eq!(g.now, Now::Step(1));
        assert_eq!(g.made_of.get(&0), Some(&ObjectName::from("Sketch9")));
        assert_eq!(g.refs[2], vec![whole("Sketch9")]);
        // one on another plane makes nothing
        let mut g = guide(
            plan(json!([{"say": "Draw an L.", "outline": {"on": "Top Plane",
                "shapes": [{"line": [[0, 0], [40, 0]]}]}}])),
            Seen::default(),
        );
        g.outlines.insert(0, ell());
        g.update(sketching(
            vec![],
            3,
            [DVec3::Z, DVec3::X, DVec3::Y, DVec3::Z],
        ));
        assert!(g.next());
        assert!(g.made_of.is_empty());
    }

    #[test]
    fn a_value_is_typed_as_short_as_it_reads() {
        assert_eq!(typed(6.0), "6");
        assert_eq!(typed(2.5), "2.5");
        assert_eq!(typed(0.1 + 0.2), "0.3");
        assert_eq!(typed(-12.75), "-12.75");
    }
}
