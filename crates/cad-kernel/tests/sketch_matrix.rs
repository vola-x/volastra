//! The sketcher's matrix: every kind of sketch
//! curve with every relation, every tool, Automode Dimension, every drawing tool
//! started on it, dragging, copying and what makes a profile, in every
//! arrangement and pick where that means something. Each scenario goes
//! through the real code: the relation's own picks and ops, the tool's own
//! events, `ops::apply` as both engines take them and the app's solver as
//! both engines call it, and the result is measured, not assumed: a tangent
//! is checked for touching and running the same way.
//!
//! What each scenario should do is said here ([`expect`]): `Yes` must work,
//! `No` must be refused, `Either` may be refused but must work if offered. So
//! this file is also the list of what the sketcher means to do. Run it with
//! `make sketch-matrix` (ignored in a plain `cargo test`: tens of thousands of
//! solves want a release build); it writes the whole matrix to
//! `target/sketch-matrix.md` and `.json`, and fails with every scenario that
//! does not do what is said. A new kind of curve, relation or tool goes in.

use cad_gcs as gcs;
use cad_protocol::sketch::*;
use cad_sketch::SketchModel;
use cad_sketch::autoconstrain::at as at_end;
use cad_sketch::clipboard::Clip;
use cad_sketch::dimension;
use cad_sketch::ellipse::Frame;
use cad_sketch::geometry as g;
use cad_sketch::items::SketchItem;
use cad_sketch::ops;
use cad_sketch::regions::Regions;
use cad_sketch::relations::{self, Relation, WhyNot};
use cad_sketch::snap::SnapSettings;
use cad_sketch::spline::{Nurbs, by_poles, interpolate};
use cad_sketch::tools::{self, SketchTool, ToolContext, ToolEvent, ToolOutput};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Mutex;

#[path = "sketch_matrix/audit.rs"]
mod audit;

// ---------------------------------------------------------------- the curves

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum K {
    Point,
    Line,
    Arc,
    Circle,
    Ellipse,
    EllArc,
    /// Through points, the Spline tool's.
    Spline,
    /// A plain B-spline by control points, not shown.
    Bezier,
    /// The Control Point Curve tool's: its control points shown.
    Cv,
    /// The Spline tool's closed on its first point.
    Closed,
}

const KINDS: [K; 10] = [
    K::Point,
    K::Line,
    K::Arc,
    K::Circle,
    K::Ellipse,
    K::EllArc,
    K::Spline,
    K::Bezier,
    K::Cv,
    K::Closed,
];

/// What the model's curves, projected, can be.
const THEIRS: [K; 6] = [K::Line, K::Arc, K::Circle, K::Ellipse, K::EllArc, K::Spline];

impl K {
    fn name(self) -> &'static str {
        match self {
            K::Point => "point",
            K::Line => "line",
            K::Arc => "arc",
            K::Circle => "circle",
            K::Ellipse => "ellipse",
            K::EllArc => "ell.arc",
            K::Spline => "spline",
            K::Bezier => "bezier",
            K::Cv => "cv",
            K::Closed => "closed",
        }
    }
    /// It has two ends a relation or a tool can name.
    fn ends(self) -> bool {
        matches!(
            self,
            K::Line | K::Arc | K::EllArc | K::Spline | K::Bezier | K::Cv
        )
    }
    fn round(self) -> bool {
        matches!(self, K::Arc | K::Circle)
    }
    fn elliptic(self) -> bool {
        matches!(self, K::Ellipse | K::EllArc)
    }
    fn spline(self) -> bool {
        matches!(self, K::Spline | K::Bezier | K::Cv | K::Closed)
    }
    fn curve(self) -> bool {
        self != K::Point
    }
    /// It has a centre.
    fn centred(self) -> bool {
        self.round() || self.elliptic()
    }
}

/// Starts at the origin running along +x (a closed one touches the origin).
fn shape(k: K) -> Geometry {
    match k {
        K::Point => Geometry::Point { at: [0.0, 0.0] },
        K::Line => Geometry::Line {
            start: [0.0, 0.0],
            end: [22.0, 0.0],
        },
        K::Arc => Geometry::Arc {
            center: [0.0, 15.0],
            radius: 15.0,
            start_angle: -FRAC_PI_2,
            end_angle: 0.4,
        },
        K::Circle => Geometry::Circle {
            center: [0.0, 12.0],
            radius: 12.0,
        },
        K::Ellipse => Geometry::Ellipse {
            center: [0.0, 8.0],
            major_radius: 15.0,
            minor_radius: 8.0,
            angle: 0.0,
        },
        K::EllArc => Geometry::EllipticalArc {
            center: [0.0, 8.0],
            major_radius: 15.0,
            minor_radius: 8.0,
            angle: 0.0,
            start_angle: -FRAC_PI_2,
            end_angle: 0.6,
        },
        K::Bezier | K::Cv => by_poles(&[[0.0, 0.0], [8.0, 0.0], [14.0, 6.0], [22.0, 9.0]])
            .expect("a curve by control points"),
        K::Spline => interpolate(&[[0.0, 0.0], [8.0, 1.0], [15.0, 5.0], [24.0, 7.0]])
            .expect("a curve through points"),
        K::Closed => interpolate(&[
            [0.0, 0.0],
            [14.0, 3.0],
            [15.0, 16.0],
            [-3.0, 15.0],
            [0.0, 0.0],
        ])
        .expect("a closed curve"),
    }
}

fn turned(p: Point2, a: f64) -> Point2 {
    [
        p[0] * a.cos() - p[1] * a.sin(),
        p[0] * a.sin() + p[1] * a.cos(),
    ]
}

/// Turned by `a` about the origin, then carried by `by`.
fn placed(geo: &Geometry, a: f64, by: Point2) -> Geometry {
    let m = |p: Point2| g::add(turned(p, a), by);
    match geo.clone() {
        Geometry::Point { at } => Geometry::Point { at: m(at) },
        Geometry::Line { start, end } => Geometry::Line {
            start: m(start),
            end: m(end),
        },
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => Geometry::Arc {
            center: m(center),
            radius,
            start_angle: start_angle + a,
            end_angle: end_angle + a,
        },
        Geometry::Circle { center, radius } => Geometry::Circle {
            center: m(center),
            radius,
        },
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } => Geometry::Ellipse {
            center: m(center),
            major_radius,
            minor_radius,
            angle: angle + a,
        },
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            start_angle,
            end_angle,
        } => Geometry::EllipticalArc {
            center: m(center),
            major_radius,
            minor_radius,
            angle: angle + a,
            start_angle,
            end_angle,
        },
        Geometry::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
            periodic,
        } => Geometry::BSpline {
            poles: poles.into_iter().map(m).collect(),
            weights,
            knots,
            multiplicities,
            degree,
            periodic,
        },
    }
}

// ------------------------------------------------------------- measuring them

/// A curve to follow, 0 to 1 along it.
struct Along {
    geo: Geometry,
    nurbs: Option<Nurbs>,
    frame: Option<(Frame, f64, f64)>,
}

impl Along {
    fn of(geo: &Geometry) -> Self {
        Self {
            geo: geo.clone(),
            nurbs: Nurbs::of(geo),
            frame: Frame::of(geo),
        }
    }

    fn eval(&self, t: f64) -> (Point2, Point2) {
        let t = if matches!(self.geo, Geometry::Circle { .. } | Geometry::Ellipse { .. }) {
            t.rem_euclid(1.0)
        } else {
            t.clamp(0.0, 1.0)
        };
        match &self.geo {
            Geometry::Point { at } => (*at, [1.0, 0.0]),
            Geometry::Line { start, end } => (
                g::add(*start, g::scale(g::sub(*end, *start), t)),
                g::sub(*end, *start),
            ),
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => {
                let a = start_angle + (end_angle - start_angle) * t;
                (
                    g::add(*center, [radius * a.cos(), radius * a.sin()]),
                    [-a.sin(), a.cos()],
                )
            }
            Geometry::Circle { center, radius } => {
                let a = TAU * t;
                (
                    g::add(*center, [radius * a.cos(), radius * a.sin()]),
                    [-a.sin(), a.cos()],
                )
            }
            Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
                let (f, t0, t1) = self.frame.as_ref().expect("an ellipse's frame");
                let u = t0 + (t1 - t0) * t;
                (f.point(u), f.tangent(u))
            }
            Geometry::BSpline { .. } => {
                let n = self.nurbs.as_ref().expect("a spline");
                let (a, b) = n.domain();
                let d = n.derivatives(a + (b - a) * t);
                (d[0], d[1])
            }
        }
    }

    fn point(&self, t: f64) -> Point2 {
        self.eval(t).0
    }

    /// The nearest place to `p`: its fraction, how far.
    fn foot(&self, p: Point2) -> (f64, f64) {
        let n = 120;
        let mut best = (0.0, f64::MAX);
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let d = g::distance(self.point(t), p);
            if d < best.1 {
                best = (t, d);
            }
        }
        let w = 1.5 / n as f64;
        // clamped by `eval` where it has ends, round where it closes
        let (mut lo, mut hi) = (best.0 - w, best.0 + w);
        let r = 0.618_033_988_75;
        for _ in 0..32 {
            let (x, y) = (hi - r * (hi - lo), lo + r * (hi - lo));
            if g::distance(self.point(x), p) < g::distance(self.point(y), p) {
                hi = y;
            } else {
                lo = x;
            }
        }
        let t = 0.5 * (lo + hi);
        (t, g::distance(self.point(t), p))
    }
}

/// A curve carried on as far as it goes: a line both ways, an arc round its
/// circle, an elliptical arc round its ellipse. What a relation holds.
fn carrier(geo: &Geometry) -> Geometry {
    match geo.clone() {
        Geometry::Line { start, end } => {
            let d = g::normalize(g::sub(end, start)).unwrap_or([1.0, 0.0]);
            Geometry::Line {
                start: g::sub(start, g::scale(d, 400.0)),
                end: g::add(end, g::scale(d, 400.0)),
            }
        }
        Geometry::Arc { center, radius, .. } => Geometry::Circle { center, radius },
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            ..
        } => Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        },
        other => other,
    }
}

fn angle_between(u: Point2, v: Point2) -> f64 {
    let a = g::signed_angle(u, v).abs();
    a.min(PI - a).to_degrees()
}

/// Where two curves come nearest, each carried on: how far, the angle between
/// them there (0 to 90), the point. `want` is the angle looked for: of places
/// about as near, the one nearest it.
fn contact(a: &Geometry, b: &Geometry, want: f64) -> (f64, f64, Point2) {
    // finer where it did not find them touching: two that touch run flat
    // together, and a coarse look can settle beside the place
    let found = contact_by(a, b, want, 60);
    if found.0 < 2e-3 {
        return found;
    }
    contact_by(a, b, want, 600)
}

fn contact_by(a: &Geometry, b: &Geometry, want: f64, n: usize) -> (f64, f64, Point2) {
    let (ca, cb) = (Along::of(&carrier(a)), Along::of(&carrier(b)));
    let mut out: Vec<(f64, f64, Point2)> = vec![];
    let (ea, eb) = (Along::of(a), Along::of(b));
    let mut from_end = |p: Point2, u: Point2, c: &Along| {
        let (t, d) = c.foot(p);
        out.push((d, angle_between(u, c.eval(t).1), p));
    };
    for t in [0.0, 1.0] {
        let (p, u) = ea.eval(t);
        from_end(p, u, &cb);
        let (p, u) = eb.eval(t);
        from_end(p, u, &ca);
    }
    // along them: the sample of one nearest the other, refined
    let mut best = (f64::MAX, 0.0);
    for i in 0..=n {
        let s = i as f64 / n as f64;
        let d = cb.foot(ca.point(s)).1;
        if d < best.0 {
            best = (d, s);
        }
    }
    let w = 1.5 / n as f64;
    let (mut lo, mut hi) = ((best.1 - w).max(0.0), (best.1 + w).min(1.0));
    let r = 0.618_033_988_75;
    for _ in 0..24 {
        let (x, y) = (hi - r * (hi - lo), lo + r * (hi - lo));
        if cb.foot(ca.point(x)).1 < cb.foot(ca.point(y)).1 {
            hi = y;
        } else {
            lo = x;
        }
    }
    let s = 0.5 * (lo + hi);
    let (p, u) = ca.eval(s);
    let (t, d) = cb.foot(p);
    out.push((d, angle_between(u, cb.eval(t).1), p));
    // the nearest, the angle wanted deciding between places that touch
    let near = |d: f64| d < 2e-3;
    out.sort_by(|x, y| match (near(x.0), near(y.0)) {
        (true, true) => (x.1 - want).abs().total_cmp(&(y.1 - want).abs()),
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => x.0.total_cmp(&y.0),
    });
    out[0]
}

fn curvature_at(geo: &Geometry, p: Point2) -> Option<f64> {
    match geo {
        Geometry::Line { .. } => Some(0.0),
        Geometry::Arc { radius, .. } | Geometry::Circle { radius, .. } => Some(1.0 / radius),
        Geometry::BSpline { .. } => {
            let n = Nurbs::of(geo)?;
            let (u, _) = n.closest(p);
            Some(n.curvature(u).abs())
        }
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            let (f, _, _) = Frame::of(geo)?;
            let t = f.closest(p);
            let (s, c) = t.sin_cos();
            Some(f.a * f.b / (f.a * f.a * s * s + f.b * f.b * c * c).powf(1.5))
        }
        _ => None,
    }
}

fn length_of(geo: &Geometry) -> f64 {
    let a = Along::of(geo);
    (0..200)
        .map(|i| g::distance(a.point(i as f64 / 200.0), a.point((i + 1) as f64 / 200.0)))
        .sum()
}

fn finite(geo: &Geometry) -> bool {
    let a = Along::of(geo);
    (0..=8).all(|i| {
        let p = a.point(i as f64 / 8.0);
        p[0].is_finite() && p[1].is_finite()
    })
}

/// How far `p` is from any of the sketch's own curves, not its construction.
fn off_all(state: &SketchState, p: Point2) -> f64 {
    let model = SketchModel::new(state.clone());
    state
        .geometry
        .iter()
        .filter(|i| !model.is_curve_part(i.id) && !i.construction)
        .filter(|i| !matches!(i.geometry, Geometry::Point { .. }))
        .map(|i| Along::of(&i.geometry).foot(p).1)
        .fold(f64::MAX, f64::min)
}

// ------------------------------------------------------------- driving them

/// What a batch added: its geometry, its constraints and the slots bound.
type Added = (Vec<GeoId>, Vec<ConstraintId>, Vec<(ConstraintId, RefSlot)>);

fn apply(state: &mut SketchState, batch: Vec<SketchOp>) -> Result<Added, String> {
    let mut journal = ops::NoJournal;
    let mut bind = |_: &mut SketchState, _: ConstraintId, _: Option<String>| Ok(());
    let mut ctx = ops::Ctx {
        journal: &mut journal,
        expression: &mut bind,
        links: ops::Refusal::NotBuilt(cad_words::Text::verbatim("links")),
        picked: vec![],
        plane: None,
    };
    let (geo, cons) = ops::apply(state, batch, &mut ctx).map_err(|e| e.to_string())?;
    let picked = std::mem::take(&mut ctx.picked);
    Ok((geo, cons, picked))
}

/// The editor's `give_way`: relations a new one holds part of go, dimensions
/// become references.
fn give_way(state: &mut SketchState, added: &[ConstraintId]) -> Result<(), String> {
    if state.solve.status != SolveStatus::Redundant {
        return Ok(());
    }
    if state.solve.redundant.iter().any(|id| added.contains(id)) {
        return Err("held already".into());
    }
    let mut gone: Vec<ConstraintId> = state.solve.redundant.clone();
    gone.sort_by(|a, b| b.cmp(a));
    let batch = gone
        .into_iter()
        .map(|id| {
            if state.constraints[id.0 as usize].kind.is_dimensional() {
                SketchOp::SetDriving {
                    constraint: id,
                    driving: false,
                }
            } else {
                SketchOp::DeleteConstraint { constraint: id }
            }
        })
        .collect();
    apply(state, batch)?;
    gcs::solve(state);
    Ok(())
}

/// A batch as the engines take it: applied, then solved.
fn commit(state: &mut SketchState, batch: Vec<SketchOp>) -> Result<Vec<GeoId>, String> {
    let (geo, cons, picked) = apply(state, batch)?;
    let mut solver = gcs::Solver::new();
    gcs::relate_with(&mut solver, state, None, &picked);
    give_way(state, &cons)?;
    Ok(geo)
}

fn sound(state: &SketchState) -> Result<(), String> {
    match state.solve.status {
        SolveStatus::Ok | SolveStatus::Redundant => {}
        other => {
            return Err(format!(
                "solve {other:?}{}",
                state
                    .solve
                    .message
                    .as_ref()
                    .map_or(String::new(), |m| format!(": {m}"))
            ));
        }
    }
    if !state.solve.redundant.is_empty() {
        return Err(format!("redundant {:?}", state.solve.redundant));
    }
    if state.geometry.iter().any(|i| !finite(&i.geometry)) {
        return Err("a curve went to no number".into());
    }
    Ok(())
}

struct Scene {
    s: SketchState,
}

impl Scene {
    fn new() -> Self {
        Self {
            s: SketchState::default(),
        }
    }

    /// A curve as the tools that draw it leave it.
    fn add(&mut self, k: K, geo: Geometry) -> GeoId {
        let mut batch = vec![SketchOp::AddGeometry {
            geometry: geo.clone(),
            construction: false,
        }];
        if k.elliptic()
            && let Some((f, _, _)) = Frame::of(&geo)
        {
            batch.extend(tools::ellipse::axes_ops(&f, 0));
        }
        if k == K::Cv {
            batch.push(SketchOp::ShowControlPoints {
                geo: pending_geo(0),
            });
        }
        if k == K::Closed {
            batch.push(SketchOp::AddConstraint {
                kind: ConstraintKind::Coincident,
                first: at_end(pending_geo(0), PointPos::End),
                second: Some(at_end(pending_geo(0), PointPos::Start)),
                third: None,
                value: None,
                driving: true,
                picked_first: None,
            });
        }
        let (new, _, _) = apply(&mut self.s, batch).expect("a curve goes in");
        new[0]
    }

    /// A curve of the model's, projected. Its id is the external's.
    fn add_theirs(&mut self, geo: Geometry) -> GeoId {
        let id = GeoId(-3 - self.s.external.len() as i32);
        self.s.external.push(GeometryItem {
            id,
            geometry: geo,
            construction: true,
        });
        id
    }

    fn join(&mut self, a: GeoRef, b: GeoRef) {
        apply(
            &mut self.s,
            vec![SketchOp::AddConstraint {
                kind: ConstraintKind::Coincident,
                first: a,
                second: Some(b),
                third: None,
                value: None,
                driving: true,
                picked_first: None,
            }],
        )
        .expect("joined");
    }

    fn settle(&mut self) {
        gcs::solve(&mut self.s);
    }

    fn tool(self, id: &str) -> Run {
        Run::new(self.s, id)
    }
}

/// A tool at work on a sketch, each commit taken as an engine takes it.
struct Run {
    state: SketchState,
    tool: Box<dyn SketchTool>,
    snap: SnapSettings,
    commits: usize,
    new: Vec<GeoId>,
    error: Option<String>,
}

impl Run {
    fn new(state: SketchState, id: &str) -> Self {
        Self {
            state,
            tool: tools::for_command(id).unwrap_or_else(|| panic!("no tool {id}")),
            snap: SnapSettings {
                alignment: false,
                ..SnapSettings::default()
            },
            commits: 0,
            new: vec![],
            error: None,
        }
    }

    fn drawn(mut self) -> Self {
        self.snap = SnapSettings::default();
        self
    }

    fn with_taken(&mut self, e: ToolEvent, taken: Option<SketchItem>) -> ToolOutput {
        let model = SketchModel::new(self.state.clone());
        let ctx = ToolContext {
            model: &model,
            snap: self.snap,
            infer: true,
            construction: false,
            taken,
            under: None,
            space: None,
        };
        let out = self.tool.handle(e, &ctx);
        if !out.commit.is_empty() {
            match commit(&mut self.state, out.commit.clone()) {
                Ok(new) => {
                    self.tool.committed(&new);
                    self.new.extend(new);
                    self.commits += 1;
                }
                Err(e) => self.error = Some(e),
            }
        }
        out
    }

    fn ev(&mut self, e: ToolEvent) -> ToolOutput {
        self.with_taken(e, None)
    }

    /// Pointed at, then clicked, as the app sends them.
    fn click(&mut self, p: Point2) -> ToolOutput {
        self.ev(ToolEvent::Move(p));
        self.ev(ToolEvent::Click(p))
    }

    fn drag_from(&mut self, a: Point2, b: Point2) -> ToolOutput {
        self.ev(ToolEvent::Move(a));
        let model = SketchModel::new(self.state.clone());
        let ctx = ToolContext {
            model: &model,
            snap: self.snap,
            infer: true,
            construction: false,
            taken: None,
            under: None,
            space: None,
        };
        self.tool.press_drag(b, &ctx);
        self.ev(ToolEvent::Click(b))
    }

    fn begin_with(&mut self, items: &[SketchItem]) {
        self.tool.begin_with(items);
    }

    fn done(self) -> Result<SketchState, String> {
        if let Some(e) = self.error {
            return Err(e);
        }
        if self.commits == 0 {
            return Err("the tool made nothing".into());
        }
        sound(&self.state)?;
        Ok(self.state)
    }
}

// ------------------------------------------------------------ the book of it

#[derive(Clone, Copy, PartialEq, Debug)]
enum Expect {
    Yes,
    No,
    Either,
}

#[derive(Clone, Debug)]
struct Row {
    section: String,
    a: String,
    b: String,
    case: String,
    expect: Expect,
    /// `None`: not offered. `Some(Ok)`: worked. `Some(Err)`: why it did not.
    got: Option<Result<(), String>>,
    /// For the relations' list (`audit::write_list`): the two picks as a
    /// person names them ("arc end", "H axis") and which of its tables.
    picks: Option<Picked>,
}

/// Where a relation's row goes in the list of every pick with every pick.
#[derive(Clone, Debug)]
struct Picked {
    table: audit::Table,
    a: String,
    b: String,
}

impl Row {
    fn failed(&self) -> Option<String> {
        match (&self.got, self.expect) {
            (None, Expect::Yes) => Some("REFUSED".into()),
            (Some(Err(e)), _) => Some(e.clone()),
            // what must be refused is: offered, it is a button that makes
            // something the sketcher does not mean
            (Some(Ok(())), Expect::No) => Some("OFFERED, though it should be refused".into()),
            _ => None,
        }
    }
    fn mark(&self) -> &'static str {
        match (&self.got, self.expect) {
            (Some(Ok(())), _) => "ok",
            (None, Expect::Yes) | (Some(Err(_)), _) => "FAIL",
            (None, _) => "-",
        }
    }
}

#[derive(Default)]
struct Book(Mutex<Vec<Row>>);

impl Book {
    #[allow(clippy::too_many_arguments)]
    fn put_picks(
        &self,
        section: &str,
        a: impl Into<String>,
        b: impl Into<String>,
        case: impl Into<String>,
        expect: Expect,
        got: Option<Result<(), String>>,
        picks: Option<Picked>,
    ) {
        self.0.lock().unwrap().push(Row {
            section: section.into(),
            a: a.into(),
            b: b.into(),
            case: case.into(),
            expect,
            got,
            picks,
        });
    }

    /// A scenario that says itself, a panic in it being its failure.
    fn run(
        &self,
        section: &str,
        a: impl Into<String>,
        b: impl Into<String>,
        case: impl Into<String>,
        expect: Expect,
        f: impl FnOnce() -> Option<Result<(), String>> + std::panic::UnwindSafe,
    ) {
        self.run_picks(section, a, b, case, expect, f, None);
    }

    /// [`Self::run`], the row a place in the relations' list too.
    #[allow(clippy::too_many_arguments)]
    fn run_picks(
        &self,
        section: &str,
        a: impl Into<String>,
        b: impl Into<String>,
        case: impl Into<String>,
        expect: Expect,
        f: impl FnOnce() -> Option<Result<(), String>> + std::panic::UnwindSafe,
        picks: Option<Picked>,
    ) {
        let got = std::panic::catch_unwind(f).unwrap_or_else(|p| {
            let why = p
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            Some(Err(format!("PANIC {why}")))
        });
        self.put_picks(section, a, b, case, expect, got, picks);
    }
}

// ----------------------------------------------------------------- relations

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lay {
    Apart,
    /// A's end on B's start, a coincident joining them.
    Joined,
    /// A's end on B's start, nothing joining them.
    Touching,
    /// A's end lying along B.
    OnMiddle,
}

const LAYS: [Lay; 4] = [Lay::Apart, Lay::Joined, Lay::Touching, Lay::OnMiddle];

impl Lay {
    fn name(self) -> &'static str {
        match self {
            Lay::Apart => "apart",
            Lay::Joined => "joined",
            Lay::Touching => "touching",
            Lay::OnMiddle => "end on it",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Form {
    Edge,
    /// The end that meets the other (A's end, B's start).
    Near,
    /// The other end.
    Far,
    Centre,
    /// A sketch point.
    Itself,
}

impl Form {
    fn name(self) -> &'static str {
        match self {
            Form::Edge => "edge",
            Form::Near => "end",
            Form::Far => "far end",
            Form::Centre => "centre",
            Form::Itself => "point",
        }
    }
}

fn forms(k: K, lay: Lay, near_too: bool) -> Vec<Form> {
    let mut out = vec![];
    if k == K::Point {
        out.push(Form::Itself);
        return out;
    }
    out.push(Form::Edge);
    if k.ends() {
        out.push(Form::Near);
        // far ends where it means something: not an end joined to its own
        // curve's other
        if near_too && matches!(lay, Lay::Apart | Lay::OnMiddle) {
            out.push(Form::Far);
        }
    }
    if k.centred() {
        out.push(Form::Centre);
    }
    out
}

fn item(geo: GeoId, form: Form, is_a: bool) -> SketchItem {
    let (near, far) = if is_a {
        (PointPos::End, PointPos::Start)
    } else {
        (PointPos::Start, PointPos::End)
    };
    match form {
        Form::Edge => SketchItem::Edge { geo },
        Form::Near => SketchItem::Point { geo, pos: near },
        Form::Far => SketchItem::Point { geo, pos: far },
        Form::Centre => SketchItem::Point {
            geo,
            pos: PointPos::Mid,
        },
        Form::Itself => SketchItem::Point {
            geo,
            pos: PointPos::Start,
        },
    }
}

/// `a` with its end `pos` at the origin carried to `by`, its direction there
/// as it leaves the end.
fn away(a: &Along, end: bool) -> Point2 {
    let (_, d) = a.eval(if end { 1.0 } else { 0.0 });
    let d = g::normalize(d).unwrap_or([1.0, 0.0]);
    if end { g::scale(d, -1.0) } else { d }
}

/// Everything clear of the origin and the axes.
const AT: Point2 = [60.0, 40.0];

/// The two curves as `lay` has them, or none where it has no meaning.
fn arrange(a: K, b: K, lay: Lay) -> Option<(Geometry, Geometry)> {
    let (sa, sb) = (shape(a), shape(b));
    match lay {
        Lay::Apart => Some((
            placed(&sa, 0.0, AT),
            placed(&sb, -0.35, g::add(AT, [8.0, 48.0])),
        )),
        Lay::Joined | Lay::Touching => {
            if !a.ends() || !b.ends() {
                return None;
            }
            let ga = Along::of(&sa);
            let (e, _) = ga.eval(1.0);
            let moved = placed(&sa, 0.0, g::sub(AT, e));
            // B leaves the corner 40 degrees off the way A runs into it
            let run = g::scale(away(&ga, true), -1.0);
            let t = run[1].atan2(run[0]) + 40f64.to_radians();
            Some((moved, placed(&sb, t, AT)))
        }
        Lay::OnMiddle => {
            if !a.ends() || !b.curve() {
                return None;
            }
            let ga = Along::of(&sa);
            let (e, _) = ga.eval(1.0);
            let moved = placed(&sa, 0.0, g::sub(AT, e));
            let run = g::scale(away(&ga, true), -1.0);
            let gb = Along::of(&sb);
            let (m, md) = gb.eval(0.35);
            let t = run[1].atan2(run[0]) + 40f64.to_radians() - md[1].atan2(md[0]);
            let turned_b = placed(&sb, t, [0.0, 0.0]);
            Some((moved, placed(&turned_b, 0.0, g::sub(AT, turned(m, t)))))
        }
    }
}

/// What a relation should do with these picks.
fn expect(rel: Relation, a: K, fa: Form, b: K, fb: Form, lay: Lay, theirs: bool) -> Expect {
    use Expect::*;
    use Form::*;
    let yes_if = |x: bool| if x { Yes } else { No };
    let end = |f: Form| matches!(f, Near | Far);
    let point_like = |f: Form| matches!(f, Near | Far | Centre | Itself);
    // the model's arc's or spline's ends need not be numbered as drawn: a
    // relation by them is the app's to refuse
    let untrusted = theirs && end(fb) && b != K::Line;
    if untrusted {
        return Either;
    }
    let lines = a == K::Line && b == K::Line;
    match rel {
        Relation::Coincident => match (point_like(fa), point_like(fb)) {
            (true, true) => Yes,
            (true, false) | (false, true) => Yes,
            _ => No,
        },
        Relation::Horizontal | Relation::Vertical => {
            if theirs && fa == Edge && fb == Edge {
                return Either;
            }
            yes_if((point_like(fa) && point_like(fb)) || (lines && fa == Edge && fb == Edge))
        }
        Relation::Parallel | Relation::Collinear => yes_if(lines && fa == Edge && fb == Edge),
        Relation::Perpendicular => {
            if !a.curve() || !b.curve() || fa == Centre || fb == Centre {
                return No;
            }
            if lines && (fa != Edge || fb != Edge) {
                return Either;
            }
            if theirs && b != K::Line && !a.ends() {
                return Either;
            }
            match (fa, fb) {
                // a closed spline has a seam, an end that can go on the other
                (Edge, Edge) if a == K::Closed || b == K::Closed => Either,
                (Edge, Edge) => yes_if(
                    lines
                        || (a == K::Line && b.round())
                        || (b == K::Line && a.round())
                        || a.ends()
                        || b.ends(),
                ),
                _ => Yes,
            }
        }
        Relation::Tangent => {
            if !a.curve() || !b.curve() || lines || fa == Centre || fb == Centre {
                return No;
            }
            Yes
        }
        Relation::Curvature => {
            if !a.curve() || !b.curve() || fa == Centre || fb == Centre {
                return No;
            }
            // a line has no curvature but a spline's can come to none
            if (a == K::Line && !b.spline()) || (b == K::Line && !a.spline()) {
                return No;
            }
            // two curves that always bend (an arc, an ellipse's) meeting
            // start to start or end to end run opposite ways: an S, which
            // no curvature makes one
            let fixed = |k: K| k.round() || k.elliptic();
            if fixed(a) && fixed(b) {
                let opposite = matches!((fa, fb), (Far, Near) | (Near, Far));
                if opposite {
                    return No;
                }
                if lay == Lay::Apart || (fa == Far && fb == Far) {
                    return Either;
                }
            }
            if !a.ends() && !b.ends() {
                return if a.spline() || b.spline() { Either } else { No };
            }
            // the model's curve stays as bent as it is, and its ends unnamed
            if theirs && (a == K::Line || (b != K::Line && !a.ends())) {
                return Either;
            }
            if fa == Edge && fb == Edge && !a.ends() {
                // closed: only the other's end can meet it
                return if b.ends() { Yes } else { No };
            }
            Yes
        }
        Relation::Equal => yes_if(
            fa == Edge
                && fb == Edge
                && (lines || (a.round() && b.round()) || (a.elliptic() && b.elliptic())),
        ),
        Relation::Concentric => {
            let about = |k: K, f: Form| k.centred() && matches!(f, Edge | Centre);
            match (about(a, fa), about(b, fb)) {
                (true, true) => {
                    if fa == Centre && fb == Centre {
                        Either
                    } else {
                        Yes
                    }
                }
                (true, false) if point_like(fb) => Yes,
                (false, true) if point_like(fa) => Yes,
                _ => No,
            }
        }
        Relation::Midpoint => {
            let on_line =
                |k: K, f: Form, other: Form| k == K::Line && f == Edge && point_like(other);
            yes_if(on_line(a, fa, fb) || on_line(b, fb, fa))
        }
        Relation::Fix => {
            if theirs {
                No
            } else {
                Yes
            }
        }
        // apart: their own sections
        Relation::Symmetric | Relation::Pierce => No,
        // a flow leaves from a spline's own end where
        // an equal curvature is: from no spline's end, refused; with any
        // other curve, as in a 3D sketch, it may be refused, but holds if
        // offered
        Relation::Flow => {
            let from = |k: K, f: Form| k.spline() && end(f);
            match expect(Relation::Curvature, a, fa, b, fb, lay, theirs) {
                No => No,
                _ if !from(a, fa) && !(from(b, fb) && !theirs) => No,
                Yes if a.spline() && b.spline() && !theirs => Yes,
                _ => Either,
            }
        }
    }
}

fn point_of(state: &SketchState, r: SketchItem) -> Option<Point2> {
    let model = SketchModel::new(state.clone());
    match r {
        SketchItem::Point { geo, pos } => model.point(geo, pos),
        _ => None,
    }
}

fn geometry_of(state: &SketchState, id: GeoId) -> Geometry {
    // the axes, as far as a relation with them is measured
    const FAR: f64 = 300.0;
    if id == GeoId::H_AXIS {
        Geometry::Line {
            start: [-FAR, 0.0],
            end: [FAR, 0.0],
        }
    } else if id == GeoId::V_AXIS {
        Geometry::Line {
            start: [0.0, -FAR],
            end: [0.0, FAR],
        }
    } else if id.0 >= 0 {
        state.geometry[id.0 as usize].geometry.clone()
    } else {
        state.external[(-3 - id.0) as usize].geometry.clone()
    }
}

/// Whether the relation holds of these picks now.
fn holds(
    state: &SketchState,
    rel: Relation,
    a: SketchItem,
    b: SketchItem,
    ids: (GeoId, GeoId),
) -> Result<(), String> {
    let (ga, gb) = (geometry_of(state, ids.0), geometry_of(state, ids.1));
    let (pa, pb) = (point_of(state, a), point_of(state, b));
    const CLOSE: f64 = 2e-3;
    match rel {
        Relation::Coincident => match (pa, pb) {
            (Some(p), Some(q)) => {
                let d = g::distance(p, q);
                (d < CLOSE)
                    .then_some(())
                    .ok_or(format!("{d:.3} between the points"))
            }
            (Some(p), None) => {
                let d = Along::of(&carrier(&gb)).foot(p).1;
                (d < CLOSE).then_some(()).ok_or(format!("{d:.3} off it"))
            }
            (None, Some(q)) => {
                let d = Along::of(&carrier(&ga)).foot(q).1;
                (d < CLOSE).then_some(()).ok_or(format!("{d:.3} off it"))
            }
            _ => Err("no points".into()),
        },
        Relation::Horizontal | Relation::Vertical => {
            let axis = usize::from(rel == Relation::Horizontal);
            let check = |p: Point2, q: Point2| (p[axis] - q[axis]).abs() < CLOSE;
            match (pa, pb, &ga, &gb) {
                (Some(p), Some(q), _, _) => check(p, q),
                (_, _, Geometry::Line { start, end }, Geometry::Line { start: s2, end: e2 }) => {
                    check(*start, *end) && (ids.1.0 < 0 || check(*s2, *e2))
                }
                _ => false,
            }
            .then_some(())
            .ok_or("not level".to_string())
        }
        Relation::Parallel | Relation::Collinear | Relation::Perpendicular
            if matches!(ga, Geometry::Line { .. }) && matches!(gb, Geometry::Line { .. }) =>
        {
            let (Geometry::Line { start: a0, end: a1 }, Geometry::Line { start: b0, end: b1 }) =
                (&ga, &gb)
            else {
                unreachable!()
            };
            let ang = angle_between(g::sub(*a1, *a0), g::sub(*b1, *b0));
            match rel {
                Relation::Perpendicular if (ang - 90.0).abs() < 0.2 => Ok(()),
                Relation::Parallel if ang < 0.2 => Ok(()),
                Relation::Collinear if ang < 0.2 => {
                    let d = g::distance_to_line(*b0, *a0, *a1);
                    (d < CLOSE).then_some(()).ok_or(format!("{d:.3} off line"))
                }
                _ => Err(format!("{ang:.2} degrees")),
            }
        }
        Relation::Parallel | Relation::Collinear => Err("not two lines".into()),
        Relation::Tangent | Relation::Perpendicular | Relation::Curvature => {
            let want = if rel == Relation::Perpendicular {
                90.0
            } else {
                0.0
            };
            let (d, ang, p) = contact(&ga, &gb, want);
            if d > CLOSE {
                return Err(format!("{d:.3} apart"));
            }
            if (ang - want).abs() > 0.5 {
                return Err(format!("{ang:.2} degrees where they touch"));
            }
            if rel == Relation::Curvature {
                let (ka, kb) = (curvature_at(&ga, p), curvature_at(&gb, p));
                if let (Some(x), Some(y)) = (ka, kb)
                    && (x - y).abs() > 0.02 * x.max(y).max(0.01)
                {
                    return Err(format!("curvature {x:.4} and {y:.4}"));
                }
            }
            Ok(())
        }
        Relation::Equal => {
            let size = |x: &Geometry| match x {
                Geometry::Line { start, end } => vec![g::distance(*start, *end)],
                Geometry::Arc { radius, .. } | Geometry::Circle { radius, .. } => vec![*radius],
                Geometry::Ellipse {
                    major_radius,
                    minor_radius,
                    ..
                }
                | Geometry::EllipticalArc {
                    major_radius,
                    minor_radius,
                    ..
                } => vec![*major_radius, *minor_radius],
                _ => vec![],
            };
            let (x, y) = (size(&ga), size(&gb));
            (x.len() == y.len() && x.iter().zip(&y).all(|(p, q)| (p - q).abs() < CLOSE))
                .then_some(())
                .ok_or(format!("{x:?} and {y:?}"))
        }
        Relation::Concentric => {
            let centre = |x: &Geometry, i: SketchItem, geo: GeoId| match i {
                SketchItem::Point { .. } => point_of(state, i),
                _ => g::point_of(x, PointPos::Mid).or_else(|| {
                    let _ = geo;
                    None
                }),
            };
            match (centre(&ga, a, ids.0), centre(&gb, b, ids.1)) {
                (Some(p), Some(q)) if g::distance(p, q) < CLOSE => Ok(()),
                (p, q) => Err(format!("centres {p:?} and {q:?}")),
            }
        }
        Relation::Midpoint => {
            let (p, line) = match (pa, pb, &ga, &gb) {
                (Some(p), None, _, l) => (p, l),
                (None, Some(p), l, _) => (p, l),
                _ => return Err("no point and line".into()),
            };
            let Geometry::Line { start, end } = line else {
                return Err("no line".into());
            };
            let d = g::distance(p, g::midpoint(*start, *end));
            (d < CLOSE)
                .then_some(())
                .ok_or(format!("{d:.3} off middle"))
        }
        Relation::Fix => Ok(()),
        Relation::Symmetric | Relation::Pierce | Relation::Flow => Ok(()),
    }
}

/// A curve kept about its size: a relation that shrinks one to nothing or
/// blows it up has met the letter of it only.
fn kept_size(before: &Geometry, after: &Geometry) -> bool {
    let (x, y) = (length_of(before), length_of(after));
    // a line's end goes where it is told, however far
    if matches!(before, Geometry::Line { .. }) {
        return y.is_finite() && y > 1e-3;
    }
    y.is_finite() && (x < 1e-9 || (y > 0.15 * x && y < 6.0 * x))
}

#[allow(clippy::too_many_arguments)]
fn one_relation(
    rel: Relation,
    a: K,
    fa: Form,
    b: K,
    fb: Form,
    lay: Lay,
    theirs: bool,
) -> Option<Option<Result<(), String>>> {
    let (ga, gb) = arrange(a, b, lay)?;
    let mut scene = Scene::new();
    let ia = scene.add(a, ga.clone());
    let ib = if theirs {
        scene.add_theirs(gb.clone())
    } else {
        scene.add(b, gb.clone())
    };
    if lay == Lay::Joined {
        scene.join(at_end(ia, PointPos::End), at_end(ib, PointPos::Start));
    }
    scene.settle();
    let (ka, kb) = (item(ia, fa, true), item(ib, fb, false));
    let drag = if a.ends() {
        (ia, PointPos::Start)
    } else {
        (ia, PointPos::None)
    };
    Some(try_relation(
        &scene.s,
        rel,
        [ka, kb],
        (ia, ib),
        Try {
            joined: lay == Lay::Joined,
            // a curve's far end sent somewhere may reshape it as far as it must
            sized: fa != Form::Far && fb != Form::Far,
            drag: Some(drag),
        },
    ))
}

/// How [`try_relation`] reads what it made.
#[derive(Clone, Copy)]
struct Try {
    /// The two meet end to end by a coincident: what says otherwise of that
    /// says so.
    joined: bool,
    /// Each curve keeps about its size.
    sized: bool,
    /// What is dragged after, to see it go on holding (a curve's point, or
    /// `PointPos::None` for its middle).
    drag: Option<(GeoId, PointPos)>,
}

/// The relation on two picks of `state` as the app offers and applies it:
/// `None` where it is not offered (as it should not be, else the matrix says
/// so); else applied, solved as the engine solves it, measured, and dragged.
/// Offered, it must be offered either way round and take each pick alone
/// first (the tool picked before the selection); refused, the dock must not
/// light it (two ends of one arc).
fn try_relation(
    state: &SketchState,
    rel: Relation,
    picks: [SketchItem; 2],
    ids: (GeoId, GeoId),
    t: Try,
) -> Option<Result<(), String>> {
    let [ka, kb] = picks;
    let model = SketchModel::new(state.clone());
    let made = match relations::fresh_ops(&model, rel, &[ka, kb]) {
        Ok(made) => made,
        Err(WhyNot::Already) => {
            // holds already: said so, and so it should
            return Some(holds(state, rel, ka, kb, ids));
        }
        Err(why) => {
            // two picked are all a relation but Symmetric takes: lit in the
            // dock, it would wait for a pick nothing can be
            if why == WhyNot::Needs
                && !matches!(rel, Relation::Symmetric | Relation::Pierce)
                && relations::why_not(&model, rel, &[ka, kb]).is_none()
            {
                return Some(Err(
                    "lit in the dock, yet it adds nothing: no further pick can finish it".into(),
                ));
            }
            return None;
        }
    };
    let (ga, gb) = (geometry_of(state, ids.0), geometry_of(state, ids.1));
    Some((|| {
        // what is offered can be picked either way round and one at a time
        if !relations::accepts(&model, rel, &[ka]) {
            return Err("offered, but the first pick alone is refused".to_string());
        }
        if !relations::accepts(&model, rel, &[kb]) {
            return Err("offered, but the second pick alone is refused".to_string());
        }
        if relations::fresh_ops(&model, rel, &[kb, ka]).is_err() {
            return Err("offered picked one way round, refused the other".to_string());
        }
        let mut after = state.clone();
        let (_, added, picked) = apply(&mut after, made)?;
        let mut solver = gcs::Solver::new();
        gcs::relate_with(&mut solver, &mut after, None, &picked);
        if let Err(e) = give_way(&mut after, &added) {
            return holds(&after, rel, ka, kb, ids).map_err(|_| e);
        }
        // what the sketch's relations say otherwise of, it says so of: two
        // ends joined can't also be apart, and the joined end of the model's
        // curve stays where it is
        if t.joined
            && !matches!(rel, Relation::Tangent | Relation::Curvature)
            && after.solve.status == SolveStatus::Conflicting
        {
            return Ok(());
        }
        sound(&after)?;
        holds(&after, rel, ka, kb, ids)?;
        // and the relation shows
        if matches!(
            rel,
            Relation::Tangent | Relation::Curvature | Relation::Perpendicular
        ) {
            let seen = cad_sketch::glyphs::layout(&SketchModel::new(after.clone()));
            let wanted = |k: ConstraintKind| {
                matches!(
                    k,
                    ConstraintKind::Tangent
                        | ConstraintKind::Curvature
                        | ConstraintKind::Perpendicular
                )
            };
            for c in after.constraints.iter().filter(|c| wanted(c.kind)) {
                if !seen.iter().any(|g| g.constraint == c.id) {
                    return Err(format!("no glyph shows {:?}", c.kind));
                }
            }
        }
        if t.sized
            && (!kept_size(&ga, &geometry_of(&after, ids.0))
                || !kept_size(&gb, &geometry_of(&after, ids.1)))
        {
            return Err("a curve collapsed or blew up".into());
        }
        // and it goes on holding as what it holds is dragged
        if rel != Relation::Fix
            && let Some((geo, pos)) = t.drag
        {
            let at = SketchModel::new(after.clone())
                .point(
                    geo,
                    if pos == PointPos::None {
                        PointPos::Mid
                    } else {
                        pos
                    },
                )
                .or_else(|| Some(Along::of(&geometry_of(&after, geo)).point(0.5)));
            if let Some(p) = at {
                let to = g::add(p, [1.5, 1.0]);
                gcs::drag_with(&mut solver, &mut after, geo, pos, to, &[], None);
                // a drag it cannot follow leaves it where it was, holding
                if after.solve.status != SolveStatus::Failed {
                    sound(&after).map_err(|e| format!("dragged: {e}"))?;
                }
                holds(&after, rel, ka, kb, ids).map_err(|e| format!("dragged: {e}"))?;
            }
        }
        Ok(())
    })())
}

fn relation_section(book: &Book) {
    const PAIRED: [Relation; 12] = [
        Relation::Coincident,
        Relation::Horizontal,
        Relation::Vertical,
        Relation::Parallel,
        Relation::Perpendicular,
        Relation::Tangent,
        Relation::Curvature,
        Relation::Equal,
        Relation::Collinear,
        Relation::Concentric,
        Relation::Midpoint,
        Relation::Fix,
    ];
    std::thread::scope(|scope| {
        for rel in PAIRED {
            scope.spawn(move || {
                for theirs in [false, true] {
                    let bs: &[K] = if theirs { &THEIRS } else { &KINDS };
                    for a in KINDS {
                        for &b in bs {
                            for lay in LAYS {
                                for fa in forms(a, lay, true) {
                                    for fb in forms(b, lay, true) {
                                        let e = expect(rel, a, fa, b, fb, lay, theirs);
                                        let r = std::panic::catch_unwind(|| {
                                            one_relation(rel, a, fa, b, fb, lay, theirs)
                                        })
                                        .unwrap_or_else(|p| {
                                            let why = p
                                                .downcast_ref::<String>()
                                                .cloned()
                                                .or_else(|| {
                                                    p.downcast_ref::<&str>().map(|s| s.to_string())
                                                })
                                                .unwrap_or_default();
                                            Some(Some(Err(format!("PANIC {why}"))))
                                        });
                                        let Some(got) = r else { continue };
                                        let whose = if theirs { "model " } else { "" };
                                        book.put_picks(
                                            &format!("Relation: {}", rel.title()),
                                            a.name(),
                                            format!("{whose}{}", b.name()),
                                            format!("{} / {}+{}", lay.name(), fa.name(), fb.name()),
                                            e,
                                            got,
                                            Some(Picked {
                                                table: audit::Table::Pairs(rel),
                                                a: audit::pick_name(a, fa),
                                                b: format!("{whose}{}", audit::pick_name(b, fb)),
                                            }),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            });
        }
    });
}

/// One thing selected: Horizontal, Vertical, Fix.
fn single_relations(book: &Book) {
    for rel in [Relation::Horizontal, Relation::Vertical, Relation::Fix] {
        for k in KINDS {
            let e = match rel {
                Relation::Fix => Expect::Yes,
                _ if k == K::Line => Expect::Yes,
                _ => Expect::No,
            };
            let form = if k == K::Point {
                Form::Itself
            } else {
                Form::Edge
            };
            book.run(
                &format!("Relation: {} (alone)", rel.title()),
                k.name(),
                "",
                "selected alone",
                e,
                move || {
                    let mut scene = Scene::new();
                    let shape_k = placed(&shape(k), 0.3, AT);
                    let id = scene.add(k, shape_k);
                    scene.settle();
                    let model = SketchModel::new(scene.s.clone());
                    let pick = item(id, form, true);
                    let made = match relations::fresh_ops(&model, rel, &[pick]) {
                        Ok(m) => m,
                        Err(_) => return None,
                    };
                    let mut s = scene.s;
                    Some(commit(&mut s, made).and_then(|_| sound(&s)).and_then(|_| {
                        if rel == Relation::Fix {
                            return Ok(());
                        }
                        holds(
                            &s,
                            rel,
                            SketchItem::Edge { geo: id },
                            SketchItem::Edge { geo: id },
                            (id, id),
                        )
                    }))
                },
            );
        }
    }
}

/// Symmetric: two points, or two curves of a kind, about a line.
fn symmetric_section(book: &Book) {
    let section = "Relation: Symmetric";
    let axis_shape = Geometry::Line {
        start: [40.0, -200.0],
        end: [40.0, 200.0],
    };
    for a in KINDS {
        for fa in forms(a, Lay::Apart, false) {
            for b in KINDS {
                for fb in forms(b, Lay::Apart, false) {
                    let point_like = |f: Form| !matches!(f, Form::Edge);
                    let edges = fa == Form::Edge && fb == Form::Edge;
                    let e = if (point_like(fa) && point_like(fb))
                        || (edges
                            && a == b
                            && matches!(a, K::Line | K::Arc | K::Circle | K::Ellipse | K::EllArc))
                    {
                        Expect::Yes
                    } else {
                        Expect::Either
                    };
                    let axis = axis_shape.clone();
                    book.run_picks(
                        section,
                        a.name(),
                        b.name(),
                        format!("{}+{} about a line", fa.name(), fb.name()),
                        e,
                        move || {
                            let mut scene = Scene::new();
                            let ia = scene.add(a, placed(&shape(a), 0.0, [60.0, 40.0]));
                            let ib = scene.add(b, placed(&shape(b), 0.2, [-5.0, 38.0]));
                            let ic = scene.add(K::Line, axis);
                            apply(
                                &mut scene.s,
                                vec![SketchOp::SetConstruction {
                                    geo: ic,
                                    construction: true,
                                }],
                            )
                            .ok();
                            scene.settle();
                            let model = SketchModel::new(scene.s.clone());
                            let picks = [
                                item(ia, fa, true),
                                item(ib, fb, false),
                                SketchItem::Edge { geo: ic },
                            ];
                            let made =
                                relations::fresh_ops(&model, Relation::Symmetric, &picks).ok()?;
                            let mut s = scene.s;
                            Some((|| {
                                commit(&mut s, made)?;
                                sound(&s)?;
                                // the two mirror each other: points, or the
                                // curves' own points
                                let m = SketchModel::new(s.clone());
                                let Geometry::Line { start, end } = geometry_of(&s, ic) else {
                                    return Err("no line".into());
                                };
                                let image =
                                    |p: Point2| cad_sketch::edit::mirror_point(p, start, end);
                                let check = |p: Point2, q: Point2| {
                                    let d = g::distance(image(p), q);
                                    (d < 2e-3)
                                        .then_some(())
                                        .ok_or(format!("{d:.3} off its image"))
                                };
                                match (picks[0], picks[1]) {
                                    (
                                        SketchItem::Point { geo: g0, pos: p0 },
                                        SketchItem::Point { geo: g1, pos: p1 },
                                    ) => check(
                                        m.point(g0, p0).ok_or("no point")?,
                                        m.point(g1, p1).ok_or("no point")?,
                                    ),
                                    _ => {
                                        let (x, y) = (geometry_of(&s, ia), geometry_of(&s, ib));
                                        let (cx, cy) = (Along::of(&x), Along::of(&y));
                                        for t in [0.0, 0.3, 0.7, 1.0] {
                                            let d = cy.foot(image(cx.point(t))).1;
                                            if d > 2e-3 {
                                                return Err(format!("{d:.3} off its image"));
                                            }
                                        }
                                        Ok(())
                                    }
                                }
                            })())
                        },
                        Some(Picked {
                            table: audit::Table::Symmetric("a line"),
                            a: audit::pick_name(a, fa),
                            b: audit::pick_name(b, fb),
                        }),
                    );
                }
            }
        }
    }
}

// --------------------------------------------------------------- arrangements

/// `b` turned and carried so its place `h` along lies on `target`'s place `f`
/// along, crossing at 70 degrees.
fn crossing(target: &Geometry, f: f64, b: K, h: f64) -> Geometry {
    let t = Along::of(target);
    let (p, d) = t.eval(f);
    let sb = shape(b);
    let gb = Along::of(&sb);
    let (m, md) = gb.eval(h);
    let a = d[1].atan2(d[0]) + 70f64.to_radians() - md[1].atan2(md[0]);
    placed(&sb, a, g::sub(p, turned(m, a)))
}

fn cutter_at(k: K) -> f64 {
    if k.ends() { 0.4 } else { 0.1 }
}

/// A's `pa` end and B's `pb` end at one place, B leaving `angle` degrees round
/// from the way A leaves it.
fn corner_of(a: K, end_a: bool, b: K, end_b: bool, angle: f64) -> (Geometry, Geometry) {
    let (sa, sb) = (shape(a), shape(b));
    let ga = Along::of(&sa);
    let e = ga.eval(if end_a { 1.0 } else { 0.0 }).0;
    let moved = placed(&sa, 0.0, g::sub(AT, e));
    let ua = away(&ga, end_a);
    let gb = Along::of(&sb);
    let ub0 = away(&gb, end_b);
    let want = ua[1].atan2(ua[0]) + angle.to_radians();
    let t = want - ub0[1].atan2(ub0[0]);
    let eb = turned(gb.eval(if end_b { 1.0 } else { 0.0 }).0, t);
    (moved, placed(&sb, t, g::sub(AT, eb)))
}

/// The second curve laid across the first's way on, past its end.
fn across_way_on(target: &Geometry, b: K) -> Geometry {
    let t = Along::of(target);
    let (p, d) = t.eval(1.0);
    let d = g::normalize(d).unwrap_or([1.0, 0.0]);
    let there = g::add(p, g::scale(d, 5.0));
    let sb = shape(b);
    let gb = Along::of(&sb);
    let (m, md) = gb.eval(if b.ends() { 0.4 } else { 0.1 });
    let a = d[1].atan2(d[0]) + FRAC_PI_2 - md[1].atan2(md[0]);
    placed(&sb, a, g::sub(there, turned(m, a)))
}

fn pos(end: bool) -> PointPos {
    if end { PointPos::End } else { PointPos::Start }
}

// ---------------------------------------------------------------- trim, etc.

fn trim_section(book: &Book) {
    let section = "Trim: Power (click)";
    for k in KINDS {
        let e = if k.curve() {
            Expect::Yes
        } else {
            Expect::Either
        };
        // nothing crosses it: it goes
        book.run(
            section,
            k.name(),
            "nothing",
            "click: it goes",
            e,
            move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                scene.add(k, geo.clone());
                scene.settle();
                let mut run = scene.tool("sketch.trim");
                let p = Along::of(&geo).point(0.3);
                run.click(p);
                if run.commits == 0 && run.error.is_none() {
                    return None;
                }
                Some(run.done().and_then(|s| {
                    let d = off_all(&s, p);
                    (d > 0.2 || s.geometry.is_empty())
                        .then_some(())
                        .ok_or(format!("still there, {d:.3} from the click"))
                }))
            },
        );
        for &(theirs, cuts) in &[(false, &KINDS[..]), (true, &THEIRS[..])] {
            for &c in cuts {
                let e = if !k.curve() || !c.curve() {
                    Expect::Either
                } else {
                    Expect::Yes
                };
                let label = if theirs {
                    format!("model {}", c.name())
                } else {
                    c.name().to_string()
                };
                book.run(
                    section,
                    k.name(),
                    label,
                    "cut where it crosses",
                    e,
                    move || {
                        let mut scene = Scene::new();
                        let geo = placed(&shape(k), 0.0, AT);
                        let along = Along::of(&geo);
                        let cg = crossing(&geo, 0.5, c, cutter_at(c));
                        scene.add(k, geo.clone());
                        if theirs {
                            scene.add_theirs(cg);
                        } else {
                            scene.add(c, cg);
                        }
                        scene.settle();
                        let mut run = scene.tool("sketch.trim");
                        let p = along.point(0.06);
                        run.click(p);
                        if run.commits == 0 && run.error.is_none() {
                            return None;
                        }
                        Some(run.done().and_then(|s| {
                            let d = off_all(&s, p);
                            if d < 0.1 {
                                return Err(format!("the piece clicked stayed, {d:.3} off"));
                            }
                            if k.ends() && c.curve() {
                                let far = off_all(&s, along.point(0.94));
                                if far > 1e-3 {
                                    return Err(format!("the far piece went too, {far:.3} off"));
                                }
                            }
                            Ok(())
                        }))
                    },
                );
            }
        }
    }
    // a stroke across curves
    for k in KINDS.iter().copied().filter(|k| k.curve()) {
        book.run(
            "Trim: Power (stroke)",
            k.name(),
            "line",
            "stroke across",
            Expect::Yes,
            move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                let along = Along::of(&geo);
                scene.add(k, geo.clone());
                scene.add(K::Line, crossing(&geo, 0.5, K::Line, 0.4));
                scene.settle();
                let mut run = scene.tool("sketch.trim");
                let (p, d) = along.eval(0.06);
                let n = g::normalize(g::perp(d)).unwrap_or([0.0, 1.0]);
                let (x, y) = (g::add(p, g::scale(n, 1.0)), g::sub(p, g::scale(n, 1.0)));
                run.drag_from(x, y);
                if run.commits == 0 && run.error.is_none() {
                    return None;
                }
                Some(run.done().and_then(|s| {
                    let d = off_all(&s, p);
                    (d > 0.1)
                        .then_some(())
                        .ok_or(format!("the piece stayed, {d:.3} off"))
                }))
            },
        );
    }
    // between and beyond two bounds
    for (mode, inside) in [("inside", true), ("outside", false)] {
        let section = if inside {
            "Trim: Away Inside"
        } else {
            "Trim: Away Outside"
        };
        for k in KINDS.iter().copied().filter(|k| k.curve()) {
            for b in KINDS.iter().copied().filter(|k| k.curve()) {
                book.run(
                    section,
                    k.name(),
                    b.name(),
                    "two bounds",
                    Expect::Yes,
                    move || {
                        let mut scene = Scene::new();
                        let geo = placed(&shape(k), 0.0, AT);
                        let along = Along::of(&geo);
                        let (f0, f1) = (0.3, 0.7);
                        let b0 = crossing(&geo, f0, b, cutter_at(b));
                        let b1 = crossing(&geo, f1, K::Line, 0.4);
                        let (c0, c1) = (Along::of(&b0), Along::of(&b1));
                        scene.add(k, geo.clone());
                        scene.add(b, b0);
                        scene.add(K::Line, b1);
                        scene.settle();
                        let mut run = scene.tool("sketch.trim");
                        let model = SketchModel::new(run.state.clone());
                        let ctx = ToolContext {
                            model: &model,
                            snap: run.snap,
                            infer: true,
                            construction: false,
                            taken: None,
                            under: None,
                            space: None,
                        };
                        let _ = ctx;
                        run.tool.option("mode", mode);
                        // on each bound well away from the target
                        let away_from = |c: &Along| {
                            (0..=20)
                                .map(|i| c.point(i as f64 / 20.0))
                                .max_by(|x, y| along.foot(*x).1.total_cmp(&along.foot(*y).1))
                                .unwrap_or([0.0, 0.0])
                        };
                        run.click(away_from(&c0));
                        run.click(away_from(&c1));
                        let p = along.point(0.5);
                        run.click(p);
                        if run.commits == 0 && run.error.is_none() {
                            return None;
                        }
                        Some(run.done().and_then(|s| {
                            let mid = off_all(&s, p);
                            if inside {
                                (mid > 0.1)
                                    .then_some(())
                                    .ok_or(format!("what lies between stayed, {mid:.3} off"))
                            } else {
                                // of a bound that crosses twice, the crossing
                                // nearest the click: what goes may be anywhere
                                let went = (0..=40)
                                    .any(|i| off_all(&s, along.point(i as f64 / 40.0)) > 0.1);
                                went.then_some(()).ok_or("nothing went".to_string())
                            }
                        }))
                    },
                );
            }
        }
    }
    // Corner: two curves, each kept on the side clicked
    let section = "Trim: Corner (they cross)";
    for a in KINDS.iter().copied().filter(|k| k.ends()) {
        for b in KINDS.iter().copied().filter(|k| k.ends()) {
            book.run(
                section,
                a.name(),
                b.name(),
                "keep the sides clicked",
                Expect::Yes,
                move || {
                    let mut scene = Scene::new();
                    let ga = placed(&shape(a), 0.0, AT);
                    let gb = crossing(&ga, 0.5, b, 0.5);
                    let (ca, cb) = (Along::of(&ga), Along::of(&gb));
                    let x = ca.point(0.5);
                    scene.add(a, ga);
                    scene.add(b, gb);
                    scene.settle();
                    let mut run = scene.tool("sketch.trim");
                    run.tool.option("mode", "corner");
                    run.click(ca.point(0.1));
                    run.click(cb.point(0.1));
                    if run.commits == 0 && run.error.is_none() {
                        return None;
                    }
                    Some(run.done().and_then(|s| {
                        for (c, name) in [(&ca, "first"), (&cb, "second")] {
                            let (kept, gone) =
                                (off_all(&s, c.point(0.1)), off_all(&s, c.point(0.9)));
                            if kept > 1e-3 {
                                return Err(format!(
                                    "the {name}'s side clicked went, {kept:.3} off"
                                ));
                            }
                            if gone < 0.1 {
                                return Err(format!("the {name}'s other side stayed"));
                            }
                        }
                        let d = off_all(&s, x);
                        (d < 1e-3).then_some(()).ok_or(format!("corner {d:.3} off"))
                    }))
                },
            );
        }
    }
    let section = "Trim: Corner (carried on)";
    for a in KINDS.iter().copied().filter(|k| k.ends()) {
        for b in KINDS.iter().copied().filter(|k| k.ends()) {
            book.run(
                section,
                a.name(),
                b.name(),
                "the first carried on to the second",
                Expect::Yes,
                move || {
                    let mut scene = Scene::new();
                    let ga = placed(&shape(a), 0.0, AT);
                    let gb = across_way_on(&ga, b);
                    let (ca, cb) = (Along::of(&ga), Along::of(&gb));
                    scene.add(a, ga);
                    scene.add(b, gb);
                    scene.settle();
                    let mut run = scene.tool("sketch.trim");
                    run.tool.option("mode", "corner");
                    run.click(ca.point(0.3));
                    run.click(cb.point(0.1));
                    if run.commits == 0 && run.error.is_none() {
                        return None;
                    }
                    Some(run.done().map(|_| ()))
                },
            );
        }
    }
}

fn extend_section(book: &Book) {
    let section = "Extend";
    for k in KINDS.iter().copied().filter(|k| k.ends()) {
        for &(theirs, list) in &[(false, &KINDS[1..]), (true, &THEIRS[..])] {
            for &b in list {
                let label = if theirs {
                    format!("model {}", b.name())
                } else {
                    b.name().to_string()
                };
                book.run(
                    section,
                    k.name(),
                    label,
                    "click: on to it",
                    Expect::Yes,
                    move || {
                        let mut scene = Scene::new();
                        let geo = placed(&shape(k), 0.0, AT);
                        let along = Along::of(&geo);
                        let start = along.point(0.0);
                        let other = across_way_on(&geo, b);
                        let id = scene.add(k, geo.clone());
                        if theirs {
                            scene.add_theirs(other.clone());
                        } else {
                            scene.add(b, other.clone());
                        }
                        scene.settle();
                        let mut run = scene.tool("sketch.extend");
                        run.click(along.point(0.95));
                        if run.commits == 0 && run.error.is_none() {
                            return None;
                        }
                        Some(run.done().and_then(|s| {
                            let now = geometry_of(&s, id);
                            let m = SketchModel::new(s.clone());
                            let end = m.point(id, PointPos::End).ok_or("no end")?;
                            let d = Along::of(&other).foot(end).1;
                            if d > 2e-3 {
                                return Err(format!("the end stopped {d:.3} short"));
                            }
                            let moved =
                                g::distance(m.point(id, PointPos::Start).ok_or("no start")?, start);
                            if moved > 1e-6 {
                                return Err(format!("its other end moved {moved:.3}"));
                            }
                            let off = Along::of(&now).foot(along.point(0.5)).1;
                            (off < 1e-3)
                                .then_some(())
                                .ok_or(format!("its shape changed, {off:.4} off"))
                        }))
                    },
                );
            }
        }
        book.run(
            "Extend (drag)",
            k.name(),
            "",
            "press the end, drag on",
            Expect::Yes,
            move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                let along = Along::of(&geo);
                let (end, d) = along.eval(1.0);
                let d = g::normalize(d).unwrap_or([1.0, 0.0]);
                let id = scene.add(k, geo.clone());
                scene.settle();
                let mut run = scene.tool("sketch.extend");
                run.drag_from(end, g::add(end, g::scale(d, 3.0)));
                if run.commits == 0 && run.error.is_none() {
                    return None;
                }
                Some(run.done().and_then(|s| {
                    let now = geometry_of(&s, id);
                    let (x, y) = (length_of(&geo), length_of(&now));
                    (y > x + 1.0)
                        .then_some(())
                        .ok_or(format!("{x:.2} to {y:.2} long"))
                }))
            },
        );
    }
}

fn split_section(book: &Book) {
    let section = "Split";
    for k in KINDS.iter().copied().filter(|k| k.curve()) {
        book.run(
            section,
            k.name(),
            "",
            "click in its middle",
            Expect::Yes,
            move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                let along = Along::of(&geo);
                scene.add(k, geo.clone());
                scene.settle();
                let mut run = scene.tool("sketch.split");
                let p = along.point(0.5);
                run.click(p);
                if run.commits == 0 && run.error.is_none() {
                    return None;
                }
                Some(run.done().and_then(|s| {
                    for t in [0.1, 0.5, 0.9] {
                        let d = off_all(&s, along.point(t));
                        if d > 1e-3 {
                            return Err(format!("{d:.4} off where it was, {t} along"));
                        }
                    }
                    Ok(())
                }))
            },
        );
    }
}

fn check_round(s: &SketchState, r: f64) -> Result<(), String> {
    let arcs: Vec<&Geometry> = s
        .geometry
        .iter()
        .filter(|i| !i.construction)
        .map(|i| &i.geometry)
        .filter(|g| matches!(g, Geometry::Arc { radius, .. } if (radius - r).abs() < 1e-3))
        .collect();
    let Some(arc) = arcs.last() else {
        return Err("no round of that radius".into());
    };
    let ca = Along::of(arc);
    for t in [0.0, 1.0] {
        let (p, u) = ca.eval(t);
        let model = SketchModel::new(s.clone());
        let mut met = false;
        for i in s
            .geometry
            .iter()
            .filter(|i| !i.construction && !model.is_curve_part(i.id))
        {
            if std::ptr::eq(&i.geometry, *arc) {
                continue;
            }
            let c = Along::of(&i.geometry);
            let (f, d) = c.foot(p);
            if d < 2e-3 && angle_between(u, c.eval(f).1) < 0.5 {
                met = true;
            }
        }
        if !met {
            return Err(format!("the round's end {t} meets nothing tangent"));
        }
    }
    Ok(())
}

fn check_chord(s: &SketchState) -> Result<(), String> {
    let model = SketchModel::new(s.clone());
    let chord = s
        .geometry
        .iter()
        .rev()
        .find(|i| !i.construction && matches!(i.geometry, Geometry::Line { .. }))
        .ok_or("no chord")?;
    let c = Along::of(&chord.geometry);
    for t in [0.0, 1.0] {
        let p = c.point(t);
        let met = s
            .geometry
            .iter()
            .filter(|i| i.id != chord.id && !i.construction && !model.is_curve_part(i.id))
            .any(|i| Along::of(&i.geometry).foot(p).1 < 2e-3);
        if !met {
            return Err(format!("the chord's end {t} meets nothing"));
        }
    }
    Ok(())
}

fn fillet_section(book: &Book) {
    for (chamfer, name) in [(false, "Fillet"), (true, "Chamfer")] {
        let tool = if chamfer {
            "sketch.chamfer"
        } else {
            "sketch.fillet"
        };
        let check = move |s: &SketchState| {
            if chamfer {
                check_chord(s)
            } else {
                check_round(s, 2.0)
            }
        };
        for a in KINDS.iter().copied().filter(|k| k.ends()) {
            for b in KINDS.iter().copied().filter(|k| k.ends()) {
                for (end_a, end_b, joined, angle, what) in [
                    (true, false, true, 100.0, "end to start, joined"),
                    (
                        true,
                        false,
                        true,
                        -100.0,
                        "end to start, joined, the other side",
                    ),
                    (false, false, true, 100.0, "start to start, joined"),
                    (true, true, true, 100.0, "end to end, joined"),
                    (
                        true,
                        false,
                        false,
                        100.0,
                        "meet at a point, nothing joining",
                    ),
                ] {
                    book.run(
                        &format!("{name}: at a corner"),
                        a.name(),
                        b.name(),
                        what,
                        Expect::Yes,
                        move || {
                            let mut scene = Scene::new();
                            let (ga, gb) = corner_of(a, end_a, b, end_b, angle);
                            let ia = scene.add(a, ga);
                            let ib = scene.add(b, gb);
                            if joined {
                                scene.join(at_end(ia, pos(end_a)), at_end(ib, pos(end_b)));
                            }
                            scene.settle();
                            let mut run = scene.tool(tool);
                            run.ev(ToolEvent::SetField {
                                index: 0,
                                value: Some(2.0),
                            });
                            run.click(AT);
                            if run.commits == 0 && run.error.is_none() {
                                return None;
                            }
                            Some(run.done().and_then(|s| check(&s)))
                        },
                    );
                }
                book.run(
                    &format!("{name}: two curves clicked"),
                    a.name(),
                    b.name(),
                    "they cross",
                    Expect::Yes,
                    move || {
                        let mut scene = Scene::new();
                        let ga = placed(&shape(a), 0.0, AT);
                        let gb = crossing(&ga, 0.5, b, 0.5);
                        let (ca, cb) = (Along::of(&ga), Along::of(&gb));
                        scene.add(a, ga);
                        scene.add(b, gb);
                        scene.settle();
                        let mut run = scene.tool(tool);
                        run.ev(ToolEvent::SetField {
                            index: 0,
                            value: Some(2.0),
                        });
                        run.click(ca.point(0.1));
                        run.click(cb.point(0.1));
                        if run.commits == 0 && run.error.is_none() {
                            return None;
                        }
                        Some(run.done().and_then(|s| check(&s)))
                    },
                );
                book.run(
                    &format!("{name}: two curves clicked"),
                    a.name(),
                    b.name(),
                    "apart, carried on",
                    Expect::Yes,
                    move || {
                        let mut scene = Scene::new();
                        let ga = placed(&shape(a), 0.0, AT);
                        let gb = across_way_on(&ga, b);
                        let (ca, cb) = (Along::of(&ga), Along::of(&gb));
                        scene.add(a, ga);
                        scene.add(b, gb);
                        scene.settle();
                        let mut run = scene.tool(tool);
                        run.ev(ToolEvent::SetField {
                            index: 0,
                            value: Some(2.0),
                        });
                        run.click(ca.point(0.3));
                        run.click(cb.point(0.1));
                        if run.commits == 0 && run.error.is_none() {
                            return None;
                        }
                        Some(run.done().and_then(|s| check(&s)))
                    },
                );
            }
        }
    }
}

fn offset_section(book: &Book) {
    let section = "Offset";
    for k in KINDS {
        let e = if k.curve() { Expect::Yes } else { Expect::No };
        book.run(section, k.name(), "", "alone", e, move || {
            let mut scene = Scene::new();
            let geo = placed(&shape(k), 0.0, AT);
            let along = Along::of(&geo);
            scene.add(k, geo.clone());
            scene.settle();
            let mut run = scene.tool("sketch.offset");
            let (p, d) = along.eval(0.5);
            let n = g::normalize(g::perp(d)).unwrap_or([0.0, 1.0]);
            let side = g::add(p, g::scale(n, 3.0));
            run.click(p);
            run.ev(ToolEvent::Move(side));
            run.ev(ToolEvent::SetField {
                index: 0,
                value: Some(2.0),
            });
            run.click(side);
            if run.commits == 0 && run.error.is_none() {
                return None;
            }
            let new = run.new.clone();
            Some(run.done().and_then(|s| {
                let copy = new.first().ok_or("nothing new")?;
                let now = geometry_of(&s, *copy);
                let c = Along::of(&now);
                for t in [0.1, 0.5, 0.9] {
                    let d = along.foot(c.point(t)).1;
                    if (d - 2.0).abs() > 0.02 {
                        return Err(format!("{d:.3} from it, {t} along"));
                    }
                }
                Ok(())
            }))
        });
        if !k.ends() {
            continue;
        }
        for b in KINDS.iter().copied().filter(|x| x.ends()) {
            for (angle, what) in [(100.0, "a chain with a corner"), (180.0, "a smooth chain")] {
                book.run(section, k.name(), b.name(), what, Expect::Yes, move || {
                    let mut scene = Scene::new();
                    let (ga, gb) = corner_of(k, true, b, false, angle);
                    let ca = Along::of(&ga);
                    let ia = scene.add(k, ga);
                    let ib = scene.add(b, gb);
                    scene.join(at_end(ia, PointPos::End), at_end(ib, PointPos::Start));
                    scene.settle();
                    let mut run = scene.tool("sketch.offset");
                    let (p, d) = ca.eval(0.5);
                    let n = g::normalize(g::perp(d)).unwrap_or([0.0, 1.0]);
                    let side = g::sub(p, g::scale(n, 2.0));
                    run.click(p);
                    run.ev(ToolEvent::Move(side));
                    run.ev(ToolEvent::SetField {
                        index: 0,
                        value: Some(1.0),
                    });
                    run.click(side);
                    if run.commits == 0 && run.error.is_none() {
                        return None;
                    }
                    Some(run.done().map(|_| ()))
                });
            }
        }
    }
}

fn transform_section(book: &Book) {
    // Mirror
    for k in KINDS {
        book.run(
            "Mirror",
            k.name(),
            "",
            "about a line",
            Expect::Yes,
            move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                let along = Along::of(&geo);
                scene.add(k, geo.clone());
                let axis = Geometry::Line {
                    start: [30.0, -200.0],
                    end: [30.0, 200.0],
                };
                scene.add(K::Line, axis);
                scene.settle();
                let mut run = scene.tool("sketch.mirror");
                run.click(along.point(0.5));
                run.ev(ToolEvent::Confirm);
                run.click([30.0, 100.0]);
                if run.commits == 0 && run.error.is_none() {
                    return None;
                }
                let new = run.new.clone();
                Some(run.done().and_then(|s| {
                    let copy = new.first().ok_or("nothing new")?;
                    let c = Along::of(&geometry_of(&s, *copy));
                    for t in [0.0, 0.3, 0.7, 1.0] {
                        let q = along.point(t);
                        let d = c.foot([60.0 - q[0], q[1]]).1;
                        if d > 1e-3 {
                            return Err(format!("{d:.4} off its image"));
                        }
                    }
                    Ok(())
                }))
            },
        );
    }
    // Move, Copy, Rotate, Scale
    for (id, name) in [
        ("sketch.move", "Move"),
        ("sketch.copy", "Copy"),
        ("sketch.rotate", "Rotate"),
        ("sketch.scale", "Scale"),
    ] {
        for k in KINDS {
            book.run(name, k.name(), "", "alone", Expect::Yes, move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                let along = Along::of(&geo);
                let id0 = scene.add(k, geo.clone());
                scene.settle();
                let mut run = scene.tool(id);
                let on = if k == K::Point {
                    along.point(0.0)
                } else {
                    along.point(0.5)
                };
                run.click(on);
                run.ev(ToolEvent::Confirm);
                let base = [10.0, 10.0];
                run.click(base);
                match name {
                    "Move" | "Copy" => {
                        run.click([17.0, 13.0]);
                    }
                    _ => {
                        run.click([20.0, 10.0]);
                        run.click(if name == "Rotate" {
                            [10.0, 20.0]
                        } else {
                            [25.0, 10.0]
                        });
                    }
                }
                if run.commits == 0 && run.error.is_none() {
                    return None;
                }
                let new = run.new.clone();
                Some(run.done().and_then(|s| {
                    let now = match name {
                        "Copy" => geometry_of(&s, *new.first().ok_or("nothing new")?),
                        _ => geometry_of(&s, id0),
                    };
                    let c = Along::of(&now);
                    let image = |p: Point2| -> Point2 {
                        match name {
                            "Move" | "Copy" => g::add(p, [7.0, 3.0]),
                            "Rotate" => g::add(base, turned(g::sub(p, base), FRAC_PI_2)),
                            _ => g::add(base, g::scale(g::sub(p, base), 1.5)),
                        }
                    };
                    for t in [0.0, 0.3, 0.7, 1.0] {
                        let d = c.foot(image(along.point(t))).1;
                        if d > 1e-3 {
                            return Err(format!("{d:.4} off where it should go"));
                        }
                    }
                    Ok(())
                }))
            });
        }
    }
    // Patterns
    for (id, name) in [
        ("sketch.linear_pattern", "Linear Pattern"),
        ("sketch.circular_pattern", "Circular Pattern"),
    ] {
        for k in KINDS {
            book.run(name, k.name(), "", "alone", Expect::Yes, move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                let id0 = scene.add(k, geo.clone());
                scene.settle();
                let before = scene.s.geometry.len();
                let mut run = scene.tool(id);
                if k == K::Point {
                    // into the pane's box: a selected point is a centre
                    run.with_taken(
                        ToolEvent::Click([0.0, 0.0]),
                        Some(SketchItem::Point {
                            geo: id0,
                            pos: PointPos::Start,
                        }),
                    );
                } else {
                    run.begin_with(&[SketchItem::Edge { geo: id0 }]);
                }
                run.ev(ToolEvent::Confirm);
                if run.commits == 0 && run.error.is_none() {
                    return None;
                }
                Some(run.done().and_then(|s| {
                    (s.geometry.len() > before)
                        .then_some(())
                        .ok_or("no copies".to_string())
                }))
            });
        }
    }
}

fn drag_section(book: &Book) {
    let section = "Drag";
    for k in KINDS {
        let mut grips = vec![("whole", PointPos::None)];
        if k.ends() {
            grips.push(("start", PointPos::Start));
            grips.push(("end", PointPos::End));
        }
        if k.centred() {
            grips.push(("centre", PointPos::Mid));
        }
        if k == K::Point {
            grips = vec![("point", PointPos::Start)];
        }
        for (name, grip) in grips {
            book.run(section, k.name(), "", name, Expect::Yes, move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                let id = scene.add(k, geo.clone());
                scene.settle();
                let mut s = scene.s;
                let model = SketchModel::new(s.clone());
                let from = model
                    .point(
                        id,
                        if grip == PointPos::None {
                            PointPos::Mid
                        } else {
                            grip
                        },
                    )
                    .unwrap_or_else(|| Along::of(&geo).point(0.5));
                let to = g::add(from, [3.0, 2.0]);
                let mut solver = gcs::Solver::new();
                gcs::solve_with(&mut solver, &mut s, None);
                gcs::drag_with(&mut solver, &mut s, id, grip, to, &[], None);
                Some(sound(&s).and_then(|_| {
                    let now = geometry_of(&s, id);
                    let moved = (0..=4).any(|i| {
                        let t = i as f64 / 4.0;
                        g::distance(Along::of(&now).point(t), Along::of(&geo).point(t)) > 0.5
                    });
                    moved.then_some(()).ok_or("it did not move".to_string())
                }))
            });
        }
    }
}

/// Copied with what relates them.
fn clipboard_section(book: &Book) {
    let section = "Copy and Paste";
    for a in KINDS.iter().copied().filter(|k| k.ends()) {
        for b in KINDS.iter().copied().filter(|k| k.ends()) {
            if a == K::Line && b == K::Line {
                continue;
            }
            book.run(
                section,
                a.name(),
                b.name(),
                "two curves tangent",
                Expect::Yes,
                move || {
                    let mut scene = Scene::new();
                    let (ga, gb) = arrange(a, b, Lay::Joined)?;
                    let ia = scene.add(a, ga);
                    let ib = scene.add(b, gb);
                    scene.join(at_end(ia, PointPos::End), at_end(ib, PointPos::Start));
                    scene.settle();
                    let model = SketchModel::new(scene.s.clone());
                    let items = [SketchItem::Edge { geo: ia }, SketchItem::Edge { geo: ib }];
                    let made = relations::fresh_ops(&model, Relation::Tangent, &items).ok()?;
                    let mut s = scene.s;
                    Some((|| {
                        commit(&mut s, made)?;
                        let model = SketchModel::new(s.clone());
                        let clip = Clip::of(&model, &[ia, ib]).ok_or("nothing to copy")?;
                        let tangents = |s: &SketchState| {
                            s.constraints
                                .iter()
                                .filter(|c| c.kind == ConstraintKind::Tangent)
                                .count()
                        };
                        let was = tangents(&s);
                        commit(&mut s, clip.paste_ops())?;
                        sound(&s)?;
                        (tangents(&s) == 2 * was)
                            .then_some(())
                            .ok_or(format!("{was} tangents became {}", tangents(&s)))
                    })())
                },
            );
        }
    }
}

/// A dimension Automode Dimension planned, added a little off what it
/// measured: solved, it measures what it was set to.
fn dimension_solved(mut s: SketchState, spec: dimension::DimSpec) -> Result<(), String> {
    let v = spec.value;
    let bump = if spec.is_angle() { v + 10.0 } else { v + 2.0 };
    commit(&mut s, vec![spec.op(bump)])?;
    sound(&s)?;
    let m = SketchModel::new(s.clone());
    let now = dimension::measure(&m, &spec).ok_or("no measure")?;
    ((now - bump).abs() < 1e-3)
        .then_some(())
        .ok_or(format!("{v:.3} set to {bump:.3}, measures {now:.3}"))
}

/// Automode Dimension.
fn dimension_section(book: &Book) {
    let works = |k: K, f: Form| match f {
        Form::Edge => k == K::Line || k.round(),
        _ => true,
    };
    let solved = dimension_solved;
    for k in KINDS {
        for f in forms(k, Lay::Apart, false) {
            let e = if works(k, f) {
                Expect::Yes
            } else {
                Expect::Either
            };
            book.run("Automode Dimension", k.name(), "", f.name(), e, move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.3, AT);
                let id = scene.add(k, geo);
                scene.settle();
                let model = SketchModel::new(scene.s.clone());
                let spec = dimension::plan(&model, &[item(id, f, true)], [0.0, 0.0]).ok()?;
                Some(solved(scene.s, spec))
            });
        }
        for b in KINDS {
            for fa in forms(k, Lay::Apart, false) {
                for fb in forms(b, Lay::Apart, false) {
                    let e = if works(k, fa) && works(b, fb) {
                        Expect::Yes
                    } else {
                        Expect::Either
                    };
                    book.run(
                        "Automode Dimension",
                        k.name(),
                        b.name(),
                        format!("{}+{}", fa.name(), fb.name()),
                        e,
                        move || {
                            let mut scene = Scene::new();
                            let (ga, gb) = arrange(k, b, Lay::Apart)?;
                            let ia = scene.add(k, ga);
                            let ib = scene.add(b, gb);
                            scene.settle();
                            let model = SketchModel::new(scene.s.clone());
                            let spec = dimension::plan(
                                &model,
                                &[item(ia, fa, true), item(ib, fb, false)],
                                [0.0, 0.0],
                            )
                            .ok()?;
                            Some(solved(scene.s, spec))
                        },
                    );
                }
            }
        }
    }
}

/// Every drawing tool started on every kind of curve.
fn drawing_section(book: &Book) {
    const TOOLS: [(&str, &str); 13] = [
        ("sketch.line", "Line"),
        ("sketch.rectangle", "Rectangle"),
        ("sketch.rectangle_center", "Centre Rectangle"),
        ("sketch.circle", "Circle"),
        ("sketch.arc_three_point", "3 Point Arc"),
        ("sketch.arc_center", "Centrepoint Arc"),
        ("sketch.slot", "Slot"),
        ("sketch.polygon", "Polygon"),
        ("sketch.spline", "Spline"),
        ("sketch.bezier", "Control Point Curve"),
        ("sketch.point", "Point"),
        ("sketch.ellipse", "Ellipse"),
        ("sketch.partial_ellipse", "Partial Ellipse"),
    ];
    fn clicks(id: &str, p: Point2) -> Vec<Point2> {
        let o = |x: f64, y: f64| g::add(p, [x, y]);
        match id {
            "sketch.line" => vec![p, o(-13.0, 23.0)],
            "sketch.rectangle" | "sketch.rectangle_center" => vec![p, o(-13.0, 23.0)],
            "sketch.circle" | "sketch.polygon" => vec![p, o(-6.0, 11.0)],
            "sketch.arc_three_point" => vec![p, o(-14.0, 20.0), o(-3.0, 12.0)],
            "sketch.arc_center" => vec![p, o(-6.0, 11.0), o(-11.0, 6.0)],
            "sketch.slot" => vec![p, o(-14.0, 21.0), o(-3.0, 14.0)],
            "sketch.spline" | "sketch.bezier" => vec![p, o(-8.0, 13.0), o(-16.0, 18.0)],
            "sketch.point" => vec![p],
            "sketch.ellipse" => vec![p, o(-10.0, 12.0), o(3.0, 6.0)],
            "sketch.partial_ellipse" => vec![p, o(-10.0, 12.0), o(3.0, 6.0), o(-12.0, 5.0)],
            _ => vec![],
        }
    }
    for (id, name) in TOOLS {
        let section = format!("Draw: {name}");
        for &(theirs, list) in &[(false, &KINDS[..]), (true, &THEIRS[..])] {
            for &k in list {
                for (where_, form) in [
                    ("started on its end", Form::Near),
                    ("started on its edge", Form::Edge),
                    ("started on its centre", Form::Centre),
                    ("started on the point", Form::Itself),
                ] {
                    let fits = match form {
                        Form::Near => k.ends(),
                        Form::Edge => k.curve(),
                        Form::Centre => k.centred(),
                        Form::Itself => k == K::Point,
                        Form::Far => false,
                    };
                    if !fits {
                        continue;
                    }
                    // the model's ends and edges are snapped to by the app
                    // through their links, which take the engine
                    let label = if theirs {
                        format!("model {}", k.name())
                    } else {
                        k.name().to_string()
                    };
                    book.run(&section, name, label, where_, Expect::Yes, move || {
                        let mut scene = Scene::new();
                        let geo = placed(&shape(k), 0.0, AT);
                        let along = Along::of(&geo);
                        let id0 = if theirs {
                            scene.add_theirs(geo.clone())
                        } else {
                            scene.add(k, geo.clone())
                        };
                        scene.settle();
                        let model = SketchModel::new(scene.s.clone());
                        let p = match form {
                            Form::Near => model.point(id0, PointPos::End)?,
                            Form::Centre => model.point(id0, PointPos::Mid)?,
                            Form::Itself => model.point(id0, PointPos::Start)?,
                            _ => along.point(0.37),
                        };
                        let before = scene.s.constraints.len();
                        let mut run = scene.tool(id).drawn();
                        for c in clicks(id, p) {
                            run.click(c);
                        }
                        if run.commits == 0 {
                            run.ev(ToolEvent::Confirm);
                        }
                        if run.commits == 0 && run.error.is_none() {
                            return None;
                        }
                        Some(run.done().and_then(|s| {
                            if s.constraints.len() == before {
                                return Err("nothing holds it to what it started on".into());
                            }
                            // still on it, where it may slide along it
                            let m = SketchModel::new(s.clone());
                            let now = Along::of(&geometry_of(&s, id0));
                            let on = s
                                .geometry
                                .iter()
                                .filter(|i| i.id != id0 && !m.is_curve_part(i.id));
                            let near = on
                                .flat_map(|i| {
                                    let a = Along::of(&i.geometry);
                                    [
                                        a.point(0.0),
                                        a.point(1.0),
                                        g::point_of(&i.geometry, PointPos::Mid)
                                            .unwrap_or(a.point(0.0)),
                                    ]
                                })
                                .map(|q| {
                                    if form == Form::Edge {
                                        now.foot(q).1
                                    } else {
                                        g::distance(q, p)
                                    }
                                })
                                .fold(f64::MAX, f64::min);
                            (near < 1e-2)
                                .then_some(())
                                .ok_or(format!("what was drawn left it, {near:.3} off"))
                        }))
                    });
                }
            }
        }
    }
}

/// Drawing tools that should leave a curve tangent where they leave it so.
fn inference_section(book: &Book) {
    let tangent_to = |s: &SketchState, new: GeoId, other: GeoId| -> Result<(), String> {
        let any = s.constraints.iter().any(|c| {
            c.kind == ConstraintKind::Tangent
                && [Some(c.first), c.second, c.third]
                    .iter()
                    .flatten()
                    .any(|r| r.geo == new)
                && [Some(c.first), c.second, c.third]
                    .iter()
                    .flatten()
                    .any(|r| r.geo == other)
        });
        if !any {
            return Err("no tangent relation".into());
        }
        let (d, ang, _) = contact(&geometry_of(s, new), &geometry_of(s, other), 0.0);
        (d < 2e-3 && ang < 0.5)
            .then_some(())
            .ok_or(format!("{d:.3} apart at {ang:.2} degrees"))
    };
    for k in KINDS.iter().copied().filter(|k| k.ends()) {
        // on from its end
        book.run(
            "Tangent as drawn: Line on from an end",
            "line",
            k.name(),
            "along its direction",
            if k == K::Line {
                Expect::Either
            } else {
                Expect::Yes
            },
            move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                let (e, d) = Along::of(&geo).eval(1.0);
                let d = g::normalize(d).unwrap_or([1.0, 0.0]);
                let id = scene.add(k, geo);
                scene.settle();
                let mut run = scene.tool("sketch.line");
                run.click(e);
                run.click(g::add(e, g::scale(d, 15.0)));
                // on along a line is a line in line, by its own snaps
                if run.commits == 0 || k == K::Line {
                    return None;
                }
                let new = *run.new.first()?;
                Some(run.done().and_then(|s| tangent_to(&s, new, id)))
            },
        );
        for (tool, name) in [
            ("sketch.arc_three_point", "3 Point Arc"),
            ("sketch.arc_center", "Centrepoint Arc"),
        ] {
            book.run(
                &format!("Tangent as drawn: {name} on from an end"),
                "arc",
                k.name(),
                "leaving along its direction",
                Expect::Yes,
                move || {
                    let mut scene = Scene::new();
                    let geo = placed(&shape(k), 0.0, AT);
                    let (e, d) = Along::of(&geo).eval(1.0);
                    let d = g::normalize(d).unwrap_or([1.0, 0.0]);
                    let n = g::perp(d);
                    let id = scene.add(k, geo);
                    scene.settle();
                    let mut run = scene.tool(tool);
                    // an arc of radius 12 leaving along it, a quarter round
                    let c = g::add(e, g::scale(n, 12.0));
                    let q = g::add(c, g::scale(d, 12.0));
                    let mid = g::add(
                        c,
                        g::scale(
                            g::sub(g::normalize(g::add(d, g::scale(n, -1.0)))?, [0.0, 0.0]),
                            12.0,
                        ),
                    );
                    if tool == "sketch.arc_three_point" {
                        run.click(e);
                        run.click(q);
                        run.click(mid);
                    } else {
                        run.click(c);
                        run.click(e);
                        run.ev(ToolEvent::Move(mid));
                        run.click(q);
                    }
                    if run.commits == 0 {
                        return None;
                    }
                    let new = *run.new.first()?;
                    Some(run.done().and_then(|s| tangent_to(&s, new, id)))
                },
            );
        }
        book.run(
            "Tangent as drawn: Control Point Curve on from an end",
            "cv",
            k.name(),
            "second point along its direction",
            Expect::Yes,
            move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                let (e, d) = Along::of(&geo).eval(1.0);
                let d = g::normalize(d).unwrap_or([1.0, 0.0]);
                let n = g::perp(d);
                let id = scene.add(k, geo);
                scene.settle();
                let mut run = scene.tool("sketch.bezier");
                run.click(e);
                run.click(g::add(e, g::scale(d, 8.0)));
                run.click(g::add(g::add(e, g::scale(d, 14.0)), g::scale(n, 7.0)));
                run.ev(ToolEvent::Confirm);
                if run.commits == 0 {
                    return None;
                }
                let new = *run.new.first()?;
                Some(run.done().and_then(|s| tangent_to(&s, new, id)))
            },
        );
    }
    // a line ended where it touches a curve, a circle's rim on one
    for k in KINDS.iter().copied().filter(|k| k.curve() && *k != K::Line) {
        book.run(
            "Tangent as drawn: Line ending on a curve",
            "line",
            k.name(),
            "touching it",
            Expect::Yes,
            move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                let (p, d) = Along::of(&geo).eval(0.4);
                let d = g::normalize(d).unwrap_or([1.0, 0.0]);
                let start = g::sub(p, g::scale(d, 20.0));
                let id = scene.add(k, geo);
                scene.settle();
                let mut run = scene.tool("sketch.line");
                run.click(start);
                run.click(p);
                if run.commits == 0 {
                    return None;
                }
                let new = *run.new.first()?;
                Some(run.done().and_then(|s| tangent_to(&s, new, id)))
            },
        );
    }
    for k in KINDS.iter().copied().filter(|k| k.curve()) {
        book.run(
            "Tangent as drawn: Circle's rim on a curve",
            "circle",
            k.name(),
            "rim dragged to it",
            Expect::Yes,
            move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                let (p, d) = Along::of(&geo).eval(0.4);
                let n = g::normalize(g::perp(d)).unwrap_or([0.0, 1.0]);
                let centre = g::add(p, g::scale(n, -9.0));
                let id = scene.add(k, geo);
                scene.settle();
                let mut run = scene.tool("sketch.circle");
                run.click(centre);
                run.click(p);
                if run.commits == 0 {
                    return None;
                }
                let new = *run.new.first()?;
                Some(run.done().and_then(|s| tangent_to(&s, new, id)))
            },
        );
    }
}

/// What the extrude takes: a closed curve, or a curve closed by a line.
fn region_section(book: &Book) {
    let section = "Makes a profile";
    for k in KINDS.iter().copied().filter(|k| k.curve()) {
        book.run(
            section,
            k.name(),
            "",
            "closed, with a line if it needs one",
            Expect::Yes,
            move || {
                let mut scene = Scene::new();
                let geo = placed(&shape(k), 0.0, AT);
                let along = Along::of(&geo);
                let id = scene.add(k, geo);
                if k.ends() {
                    if k == K::Line {
                        let (a, b) = (along.point(0.0), along.point(1.0));
                        let c = g::add(a, [5.0, 15.0]);
                        let (l1, l2) = (
                            scene.add(K::Line, Geometry::Line { start: b, end: c }),
                            scene.add(K::Line, Geometry::Line { start: c, end: a }),
                        );
                        scene.join(at_end(id, PointPos::End), at_end(l1, PointPos::Start));
                        scene.join(at_end(l1, PointPos::End), at_end(l2, PointPos::Start));
                        scene.join(at_end(l2, PointPos::End), at_end(id, PointPos::Start));
                    } else {
                        let l = scene.add(
                            K::Line,
                            Geometry::Line {
                                start: along.point(1.0),
                                end: along.point(0.0),
                            },
                        );
                        scene.join(at_end(id, PointPos::End), at_end(l, PointPos::Start));
                        scene.join(at_end(l, PointPos::End), at_end(id, PointPos::Start));
                    }
                }
                scene.settle();
                Some(if !Regions::find(&scene.s).is_empty() {
                    Ok(())
                } else {
                    Err("no region".to_string())
                })
            },
        );
    }
}

/// A curve's control points shown and worked on, with something tangent to it.
fn control_section(book: &Book) {
    let section = "Control points";
    for k in [K::Spline, K::Bezier] {
        book.run(section, k.name(), "", "shown", Expect::Yes, move || {
            let mut scene = Scene::new();
            let geo = placed(&shape(k), 0.0, AT);
            let id = scene.add(k, geo.clone());
            scene.settle();
            let mut s = scene.s;
            Some(
                commit(&mut s, vec![SketchOp::ShowControlPoints { geo: id }]).and_then(|_| {
                    sound(&s)?;
                    let d = Along::of(&geometry_of(&s, id))
                        .foot(Along::of(&geo).point(0.5))
                        .1;
                    (d < 1e-6).then_some(()).ok_or(format!("{d:.5} off"))
                }),
            )
        });
    }
    for other in [K::Line, K::Arc, K::Spline] {
        book.run(
            section,
            "cv",
            other.name(),
            "a control point dragged, tangent to it",
            Expect::Yes,
            move || {
                let mut scene = Scene::new();
                let (ga, gb) = arrange(K::Cv, other, Lay::Joined)?;
                let ia = scene.add(K::Cv, ga);
                let ib = scene.add(other, gb);
                scene.join(at_end(ia, PointPos::End), at_end(ib, PointPos::Start));
                scene.settle();
                let model = SketchModel::new(scene.s.clone());
                let items = [SketchItem::Edge { geo: ia }, SketchItem::Edge { geo: ib }];
                let made = relations::fresh_ops(&model, Relation::Tangent, &items).ok()?;
                let mut s = scene.s;
                Some((|| {
                    commit(&mut s, made)?;
                    let m = SketchModel::new(s.clone());
                    let poles = m
                        .control_points()
                        .into_iter()
                        .find(|(c, _)| *c == ia)
                        .ok_or("no control points")?
                        .1;
                    let mid = poles[1];
                    let p = m.point(mid, PointPos::Mid).ok_or("no point")?;
                    let mut solver = gcs::Solver::new();
                    gcs::solve_with(&mut solver, &mut s, None);
                    gcs::drag_with(
                        &mut solver,
                        &mut s,
                        mid,
                        PointPos::Mid,
                        g::add(p, [1.0, 2.0]),
                        &[],
                        None,
                    );
                    sound(&s)?;
                    let (d, ang, _) = contact(&geometry_of(&s, ia), &geometry_of(&s, ib), 0.0);
                    (d < 2e-3 && ang < 0.5)
                        .then_some(())
                        .ok_or(format!("{d:.3} apart at {ang:.2} degrees"))
                })())
            },
        );
    }
}

/// The relations with the model's curves under the sketch, not yet linked:
/// what the app links as it applies the relation, here as the engine then has
/// them, an external each.
fn underlay_section(book: &Book) {
    use cad_sketch::model::underlay_id;
    for rel in [
        Relation::Coincident,
        Relation::Tangent,
        Relation::Perpendicular,
        Relation::Curvature,
    ] {
        for a in KINDS.iter().copied().filter(|k| k.curve()) {
            for &b in &THEIRS {
                for lay in [Lay::Apart, Lay::OnMiddle] {
                    let e = match rel {
                        Relation::Coincident => Expect::No,
                        Relation::Tangent if a == K::Line && b == K::Line => Expect::No,
                        Relation::Tangent if a.ends() => Expect::Yes,
                        Relation::Perpendicular if a.ends() && b != K::Line => Expect::Yes,
                        _ => Expect::Either,
                    };
                    book.run(
                        &format!("With the model, not yet linked: {}", rel.title()),
                        a.name(),
                        format!("model {}", b.name()),
                        lay.name(),
                        e,
                        move || {
                            let (ga, gb) = arrange(a, b, lay)?;
                            let mut scene = Scene::new();
                            let ia = scene.add(a, ga);
                            scene.settle();
                            let mut model = SketchModel::new(scene.s.clone());
                            model.set_underlay(vec![UnderlayItem {
                                source: cad_protocol::methods::feature::ElementRef {
                                    object: "Pad".into(),
                                    element: cad_core::ids::ElementName::new(
                                        cad_core::ids::ElementKind::Edge,
                                        1,
                                    ),
                                },
                                geometry: gb.clone(),
                                in_plane: true,
                                crosses: false,
                                space: None,
                            }]);
                            let under = underlay_id(0);
                            let picks = [
                                SketchItem::Edge { geo: ia },
                                SketchItem::Edge { geo: under },
                            ];
                            let made = relations::fresh_ops(&model, rel, &picks).ok()?;
                            // linked: the external it becomes
                            let mut s = scene.s;
                            let ib = GeoId(-3);
                            s.external.push(GeometryItem {
                                id: ib,
                                geometry: gb,
                                construction: true,
                            });
                            let swap = |r: &mut GeoRef| {
                                if r.geo == under {
                                    r.geo = ib;
                                }
                            };
                            let made: Vec<SketchOp> = made
                                .into_iter()
                                .map(|mut op| {
                                    if let SketchOp::AddConstraint {
                                        first,
                                        second,
                                        third,
                                        ..
                                    } = &mut op
                                    {
                                        swap(first);
                                        second.iter_mut().for_each(swap);
                                        third.iter_mut().for_each(swap);
                                    }
                                    op
                                })
                                .collect();
                            Some((|| {
                                commit(&mut s, made)?;
                                sound(&s)?;
                                let (ka, kb) =
                                    (SketchItem::Edge { geo: ia }, SketchItem::Edge { geo: ib });
                                holds(&s, rel, ka, kb, (ia, ib))
                            })())
                        },
                    );
                }
            }
        }
    }
}

/// A 3D sketch: its own curves in space (what its tools draw), the same
/// relations, the engine's own solve.
fn space_section(book: &Book) {
    const IN_SPACE: [K; 5] = [K::Point, K::Line, K::Arc, K::Spline, K::Cv];
    for rel in [
        Relation::Coincident,
        Relation::Tangent,
        Relation::Curvature,
        Relation::Flow,
        Relation::Perpendicular,
    ] {
        for a in IN_SPACE {
            for b in IN_SPACE {
                for lay in [Lay::Apart, Lay::Joined] {
                    if arrange(a, b, lay).is_none() {
                        continue;
                    }
                    for fa in forms(a, lay, false) {
                        for fb in forms(b, lay, false) {
                            // a flow where an equal curvature
                            // is; an arc or a line cannot change how fast it bends,
                            // so with one it may be refused, but holds if offered
                            let flat = match rel {
                                Relation::Flow => {
                                    match expect(Relation::Curvature, a, fa, b, fb, lay, false) {
                                        Expect::Yes
                                            if [a, b]
                                                .iter()
                                                .any(|k| matches!(k, K::Arc | K::Line)) =>
                                        {
                                            Expect::Either
                                        }
                                        other => other,
                                    }
                                }
                                _ => expect(rel, a, fa, b, fb, lay, false),
                            };
                            // by their edges alone, nothing says where they
                            // meet on no plane
                            let by_edges = fa == Form::Edge && fb == Form::Edge;
                            let e = match flat {
                                Expect::Yes if by_edges && lay == Lay::Apart => Expect::Either,
                                other => other,
                            };
                            book.run(
                                &format!("3D sketch: {}", rel.title()),
                                a.name(),
                                b.name(),
                                format!("{} / {}+{}", lay.name(), fa.name(), fb.name()),
                                e,
                                move || {
                                    let (ga, gb) = arrange(a, b, lay)?;
                                    let z = if lay == Lay::Apart { 7.0 } else { 0.0 };
                                    let mut s = SketchState {
                                        space: Some(Box::new(Space {
                                            geometry: vec![],
                                            external: vec![],
                                            planes: vec![],
                                            relations: vec![],
                                            joined: vec![],
                                            drawn: vec![],
                                        })),
                                        ..Default::default()
                                    };
                                    let mut batch = vec![
                                        SketchOp::AddSpace {
                                            shape: SpaceShape::of_top(&ga, 0.0)?,
                                            construction: false,
                                        },
                                        SketchOp::AddSpace {
                                            shape: SpaceShape::of_top(&gb, z)?,
                                            construction: false,
                                        },
                                    ];
                                    if a == K::Cv {
                                        batch.push(SketchOp::ShowControlPoints {
                                            geo: pending_geo(0),
                                        });
                                    }
                                    if b == K::Cv {
                                        batch.push(SketchOp::ShowControlPoints {
                                            geo: pending_geo(1),
                                        });
                                    }
                                    let (new, _, _) = apply(&mut s, batch).ok()?;
                                    let (ia, ib) = (new[0], new[1]);
                                    if lay == Lay::Joined {
                                        apply(
                                            &mut s,
                                            vec![SketchOp::AddConstraint {
                                                kind: ConstraintKind::Coincident,
                                                first: at_end(ia, PointPos::End),
                                                second: Some(at_end(ib, PointPos::Start)),
                                                third: None,
                                                value: None,
                                                driving: true,
                                                picked_first: None,
                                            }],
                                        )
                                        .ok()?;
                                    }
                                    gcs::solve_space(&mut s, &gcs::NoFaces);
                                    let model = SketchModel::new(s.clone());
                                    let (ka, kb) = (item(ia, fa, true), item(ib, fb, false));
                                    let made = match relations::fresh_ops(&model, rel, &[ka, kb]) {
                                        Ok(m) => m,
                                        Err(WhyNot::Already) => return Some(Ok(())),
                                        Err(_) => return None,
                                    };
                                    Some((|| {
                                        let (_, _, picked) = apply(&mut s, made)?;
                                        gcs::relate_space(&mut s, &gcs::NoFaces, &picked);
                                        if lay == Lay::Joined
                                            && !matches!(
                                                rel,
                                                Relation::Tangent
                                                    | Relation::Curvature
                                                    | Relation::Flow
                                            )
                                            && s.solve.status == SolveStatus::Conflicting
                                        {
                                            return Ok(());
                                        }
                                        sound(&s)?;
                                        // two ends named meet, in space
                                        if let (
                                            SketchItem::Point { geo: g0, pos: p0 },
                                            SketchItem::Point { geo: g1, pos: p1 },
                                        ) = (ka, kb)
                                            && matches!(
                                                rel,
                                                Relation::Coincident
                                                    | Relation::Tangent
                                                    | Relation::Curvature
                                                    | Relation::Flow
                                                    | Relation::Perpendicular
                                            )
                                        {
                                            let x = gcs::point_now(&s, at_end(g0, p0))
                                                .ok_or("no point")?;
                                            let y = gcs::point_now(&s, at_end(g1, p1))
                                                .ok_or("no point")?;
                                            let d = ((x[0] - y[0]).powi(2)
                                                + (x[1] - y[1]).powi(2)
                                                + (x[2] - y[2]).powi(2))
                                            .sqrt();
                                            if d > 1e-3 {
                                                return Err(format!("{d:.3} apart in space"));
                                            }
                                        }
                                        Ok(())
                                    })())
                                },
                            );
                        }
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ the table

fn write_table(rows: &[Row]) -> String {
    let mut sections: Vec<String> = vec![];
    for r in rows {
        if !sections.contains(&r.section) {
            sections.push(r.section.clone());
        }
    }
    let mut out = String::new();
    out.push_str("# The sketcher's matrix\n\n");
    let fails = rows.iter().filter(|r| r.failed().is_some()).count();
    out.push_str(&format!(
        "{} scenarios, {} worked, {} refused as they should or may be, {} failed.\n\n",
        rows.len(),
        rows.iter().filter(|r| r.mark() == "ok").count(),
        rows.iter().filter(|r| r.mark() == "-").count(),
        fails
    ));
    for section in &sections {
        let these: Vec<&Row> = rows.iter().filter(|r| &r.section == section).collect();
        let mut cols: Vec<&str> = vec![];
        let mut lines: Vec<&str> = vec![];
        for r in &these {
            if !cols.contains(&r.b.as_str()) {
                cols.push(&r.b);
            }
            if !lines.contains(&r.a.as_str()) {
                lines.push(&r.a);
            }
        }
        out.push_str(&format!("\n## {section}\n\n| |"));
        for c in &cols {
            out.push_str(&format!(" {c} |"));
        }
        out.push_str("\n|---|");
        out.push_str(&"---|".repeat(cols.len()));
        out.push('\n');
        for l in &lines {
            out.push_str(&format!("| **{l}** |"));
            for c in &cols {
                let cell: Vec<&&Row> = these.iter().filter(|r| r.a == *l && r.b == *c).collect();
                let bad = cell.iter().filter(|r| r.failed().is_some()).count();
                let ok = cell.iter().filter(|r| r.mark() == "ok").count();
                out.push_str(&if cell.is_empty() {
                    "  |".to_string()
                } else if bad > 0 {
                    format!(" ✗ {bad}/{} |", cell.len())
                } else if ok == 0 {
                    " · |".to_string()
                } else {
                    format!(" ✓ {ok} |")
                });
            }
            out.push('\n');
        }
        let bad: Vec<&&Row> = these.iter().filter(|r| r.failed().is_some()).collect();
        if !bad.is_empty() {
            out.push_str("\nFailures:\n\n");
            for r in bad {
                out.push_str(&format!(
                    "- {} × {} ({}): {}\n",
                    r.a,
                    r.b,
                    r.case,
                    r.failed().unwrap_or_default()
                ));
            }
        }
    }
    out
}

/// One scenario told at length: `MATRIX_ONE=Tangent,cv,edge,cv,edge,apart`.
#[test]
fn one_relation_told() {
    let Ok(one) = std::env::var("MATRIX_ONE") else {
        return;
    };
    let w: Vec<&str> = one.split(',').collect();
    let rel = Relation::ALL
        .into_iter()
        .find(|r| r.title() == w[0])
        .unwrap();
    let kind = |n: &str| KINDS.into_iter().find(|k| k.name() == n).unwrap();
    let form = |n: &str| {
        [
            Form::Edge,
            Form::Near,
            Form::Far,
            Form::Centre,
            Form::Itself,
        ]
        .into_iter()
        .find(|f| f.name() == n)
        .unwrap()
    };
    let lay = LAYS.into_iter().find(|l| l.name() == w[5]).unwrap();
    let theirs = w.get(6).is_some();
    let (a, b) = (kind(w[1]), kind(w[3]));
    let (fa, fb) = (form(w[2]), form(w[4]));
    let (ga, gb) = arrange(a, b, lay).unwrap();
    let mut scene = Scene::new();
    let ia = scene.add(a, ga);
    let ib = if theirs {
        scene.add_theirs(gb)
    } else {
        scene.add(b, gb)
    };
    if lay == Lay::Joined {
        scene.join(at_end(ia, PointPos::End), at_end(ib, PointPos::Start));
    }
    scene.settle();
    let model = SketchModel::new(scene.s.clone());
    let items = [item(ia, fa, true), item(ib, fb, false)];
    let made = relations::fresh_ops(&model, rel, &items);
    println!("ops: {made:#?}");
    let mut s = scene.s;
    let (_, _, picked) = apply(&mut s, made.unwrap()).unwrap();
    println!("before {:#?}", s.geometry[ia.0 as usize]);
    let mut solver = gcs::Solver::new();
    gcs::relate_with(&mut solver, &mut s, None, &picked);
    println!("solve: {:#?}", s.solve);
    println!("after {:#?}", s.geometry[ia.0 as usize]);
    if ib.0 >= 0 {
        println!("after {:#?}", s.geometry[ib.0 as usize]);
    }
    println!("{:?}", holds(&s, rel, items[0], items[1], (ia, ib)));
    let far = if a.ends() {
        PointPos::Start
    } else {
        PointPos::None
    };
    let p = SketchModel::new(s.clone())
        .point(ia, if a.ends() { far } else { PointPos::Mid })
        .unwrap();
    gcs::drag_with(
        &mut solver,
        &mut s,
        ia,
        far,
        g::add(p, [1.5, 1.0]),
        &[],
        None,
    );
    println!("dragged solve: {:?}", s.solve.status);
    println!("dragged {:?}", holds(&s, rel, items[0], items[1], (ia, ib)));
}

#[test]
#[ignore = "tens of thousands of solves: make sketch-matrix, in release"]
fn every_curve_with_every_relation_and_tool() {
    std::panic::set_hook(Box::new(|_| {}));
    let book = Book::default();
    let wanted = std::env::var("MATRIX_ONLY").unwrap_or_default();
    let on = |name: &str| wanted.is_empty() || wanted.split(',').any(|w| w == name);
    std::thread::scope(|scope| {
        let b = &book;
        if on("relations") {
            scope.spawn(move || {
                relation_section(b);
                single_relations(b);
                symmetric_section(b);
            });
            // the audit's: one curve's own two picks, the
            // origin and the axes, three or more at once, Symmetric of one
            // curve's points and about the axes
            scope.spawn(move || audit::own_section(b));
            scope.spawn(move || audit::fixed_section(b));
            scope.spawn(move || audit::many_section(b));
            scope.spawn(move || audit::symmetric_more(b));
            scope.spawn(move || audit::own_dimension_section(b));
        }
        if on("trim") {
            scope.spawn(move || trim_section(b));
        }
        if on("extend") {
            scope.spawn(move || extend_section(b));
        }
        if on("split") {
            scope.spawn(move || split_section(b));
        }
        if on("fillet") {
            scope.spawn(move || fillet_section(b));
        }
        if on("offset") {
            scope.spawn(move || offset_section(b));
        }
        if on("transform") {
            scope.spawn(move || transform_section(b));
        }
        if on("drag") {
            scope.spawn(move || drag_section(b));
        }
        if on("clipboard") {
            scope.spawn(move || clipboard_section(b));
        }
        if on("dimension") {
            scope.spawn(move || dimension_section(b));
        }
        if on("drawing") {
            scope.spawn(move || drawing_section(b));
        }
        if on("inference") {
            scope.spawn(move || inference_section(b));
        }
        if on("regions") {
            scope.spawn(move || region_section(b));
        }
        if on("control") {
            scope.spawn(move || control_section(b));
        }
        if on("underlay") {
            scope.spawn(move || underlay_section(b));
        }
        if on("space") {
            scope.spawn(move || space_section(b));
        }
    });
    let _ = std::panic::take_hook();
    let mut rows = book.0.into_inner().unwrap();
    rows.sort_by(|x, y| (&x.section, &x.a, &x.b, &x.case).cmp(&(&y.section, &y.a, &y.b, &y.case)));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let name = std::env::var("MATRIX_OUT").unwrap_or_else(|_| "sketch-matrix".into());
    let table = write_table(&rows);
    std::fs::write(dir.join(format!("{name}.md")), &table).expect("the table written");
    // every pick with every pick, per relation: the relations' list
    if on("relations") {
        let list = audit::write_list(&rows);
        let list_name = std::env::var("MATRIX_LIST").unwrap_or_else(|_| "sketch-relations".into());
        std::fs::write(dir.join(format!("{list_name}.md")), &list).expect("the list written");
    }
    let json: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "section": r.section,
                "a": r.a,
                "b": r.b,
                "case": r.case,
                "expect": format!("{:?}", r.expect),
                "mark": r.mark(),
                "why": r.failed(),
            })
        })
        .collect();
    std::fs::write(
        dir.join(format!("{name}.json")),
        serde_json::to_string(&json).expect("json"),
    )
    .expect("the data written");
    let failed: Vec<&Row> = rows.iter().filter(|r| r.failed().is_some()).collect();
    assert!(
        failed.is_empty(),
        "{} of {} scenarios failed: see target/{name}.md",
        failed.len(),
        rows.len()
    );
}
