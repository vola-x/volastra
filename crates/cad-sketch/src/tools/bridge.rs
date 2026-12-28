//! The sketch's Bridge. Two clicks, each end where it lands on a curve of the sketch, another
//! sketch's or the model's (in a 3D sketch an edge, a curve or a face). Then the curve is shaped on
//! itself: a diamond slides an end along what it lies on, an arrow sets its G1 tension and a dot on
//! a short track each of its G2 and G3 tensions, a curled arrow turns the way it leaves, and the G
//! badge by each end turns how it meets (Contact, Tangent, Curvature, Flow: G0 to G3; Tab while an
//! end is to be placed). Its pane, bottom left, has all of it per end: what it lies on (a click on
//! the box places it again), how it meets, where along, its direction and its tensions. Enter or a
//! right-click keeps it: a control point curve of the sketch whose ends the sketch's own relations
//! hold on what it bridges, so it follows what it bridges as the model changes and a relation
//! deleted frees its end. ⌘ held as it is kept: none. Its shape is [`crate::bridge`]'s; a sketch on
//! a plane is read as space at height 0 ([`bridge::plane_lens`]).

use super::{
    Field, FieldKind, HandleKind, LabelTone, Pane, PaneBox, PaneGroup, PaneOneOf, PaneOption,
    PaneSwitch, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput,
};
use crate::bridge::{self, End, Meet, NotBridged, Read, TENSION_G1, TENSION_MORE, TENSIONS};
use crate::items::SketchItem;
use crate::model::underlay_index;
use crate::space::Lens;
use cad_protocol::methods::feature::ElementRef;
use cad_protocol::sketch::{
    Constraint, ConstraintKind, GeoId, GeoRef, Geometry, Point2, Point3, PointPos, SketchOp,
    SketchState, SpaceShape, pending_external, pending_geo,
};
use cad_tools::Picks;
use cad_words::sketch::tools_bridge as words;

/// A sketch on a plane, as the Bridge reads it: space at height 0.
static PLANE: std::sync::LazyLock<Lens> = std::sync::LazyLock::new(bridge::plane_lens);

/// How the tool sees the sketch: a 3D sketch's lens, else its plane's.
fn lens<'a>(ctx: &ToolContext<'a>) -> &'a Lens {
    match ctx.space {
        Some(sp) => sp.lens,
        None => &PLANE,
    }
}

/// The ends' names, as the pane's boxes, choices and switches say them.
const ENDS: [&str; 2] = ["start", "end"];
const MEETS: [&str; 2] = ["meet:start", "meet:end"];
const REVERSES: [&str; 2] = ["reverse:start", "reverse:end"];

/// What an end lies on.
#[derive(Clone, Debug, PartialEq)]
enum On {
    /// A curve of the sketch, another sketch's or the model's edge: `geo` as
    /// the sketch names it, `shape` where it is (in space; on a plane at
    /// height 0), `u` where along.
    Curve {
        geo: GeoId,
        shape: SpaceShape,
        u: f64,
    },
    /// A face of the model, at `p`, its normal there `n` (as the view sees
    /// the part: the engine's solve makes it exact). A 3D sketch's alone.
    Face {
        face: ElementRef,
        p: Point3,
        n: Point3,
    },
}

impl On {
    fn read(&self) -> Option<Read> {
        match self {
            On::Curve { shape, u, .. } => bridge::read_curve(shape, *u),
            On::Face { p, n, .. } => Some(Read {
                p: *p,
                curve: None,
                face: Some((*n, None)),
            }),
        }
    }

    fn on_face(&self) -> bool {
        matches!(self, On::Face { .. })
    }
}

/// How an end meets and is shaped: its own before it is placed, and kept
/// while it is placed again.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shaping {
    meet: Meet,
    tension: [f64; 3],
    flip: bool,
    /// A contact end's way out, read from the bridge being edited
    /// ([`End::lead`]); gone once the end is placed again.
    lead: Option<Point3>,
}

impl Default for Shaping {
    fn default() -> Self {
        Self {
            meet: Meet::Tangent,
            tension: TENSIONS,
            flip: false,
            lead: None,
        }
    }
}

/// A handle of the bridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    Slide,
    /// G1 to G3: `0` to `2`.
    Tension(usize),
    Flip,
    /// The G badge.
    Meet,
}

/// A value of the pane: where along an end is, or one of its tensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Val {
    Along(usize),
    Tension(usize, usize),
}

/// The bridge as it stands: its poles and what each handle is where.
struct Shaped {
    poles: Vec<Point3>,
    /// Per end: its point, as seen.
    at: [Point2; 2],
    /// Per end, each tension's handle: G1's arrow tip, G2's and G3's dots.
    tips: [[Option<Point2>; 3]; 2],
    /// Per end, its first leg as seen: a G2 or G3 dot moves along it, one
    /// leg a tension of 1.
    legs: [Point2; 2],
    /// Per end on a curve, its flip's place.
    flips: [Option<Point2>; 2],
}

pub struct BridgeTool {
    ends: [Option<On>; 2],
    shaping: [Shaping; 2],
    /// The end the next click places: the first not placed, or one whose box
    /// was clicked to place it again.
    placing: Option<usize>,
    /// The handle held, of which end.
    grab: Option<(usize, Grip)>,
    /// The handle under the pointer, and the end nearest it (Tab's).
    hot: Option<(usize, Grip)>,
    near: Option<usize>,
    cursor: Option<Point2>,
    /// Why the last click placed nothing, said until the pointer moves.
    said: Option<cad_words::Text>,
    /// The sketch is a 3D one, as the last event said: what the pane's boxes
    /// ask for.
    in_space: bool,
    /// The kept bridge being edited (Edit Bridge): OK
    /// puts this one in its place.
    editing: Option<GeoId>,
    /// It is still to be read: on the first event, which knows the sketch.
    unread: bool,
}

impl Default for BridgeTool {
    fn default() -> Self {
        Self::new()
    }
}

impl BridgeTool {
    pub fn new() -> Self {
        Self {
            ends: [None, None],
            shaping: [Shaping::default(); 2],
            placing: Some(0),
            grab: None,
            hot: None,
            near: None,
            cursor: None,
            said: None,
            in_space: false,
            editing: None,
            unread: false,
        }
    }

    /// Kept bridge `geo` opened again to be edited (Edit Bridge): its ends, how each meets, which way it leaves
    /// and its tensions read from it as the tool starts ([`kept`] says
    /// whether it is one).
    pub fn editing(geo: GeoId) -> Self {
        Self {
            placing: None,
            editing: Some(geo),
            unread: true,
            ..Self::new()
        }
    }

    /// The curve being edited: its own shape, in space (on a plane at
    /// height 0).
    fn own_shape(ctx: &ToolContext<'_>, geo: GeoId) -> Option<SpaceShape> {
        match ctx.space {
            Some(sp) => crate::space::shape_of(sp.truth, geo).cloned(),
            None => bridge::lifted(&ctx.model.geometry(geo)?.geometry).ok(),
        }
    }

    /// Reads the bridge being edited: each end on what it is held on, where
    /// along, how it meets, which way it leaves and its tensions. False where
    /// any of it cannot be read, or what is read does not make the curve
    /// again as it is (a control point the ends do not place dragged, a
    /// tension past its range): OK would then change a curve not touched.
    fn open(&mut self, ctx: &ToolContext<'_>) -> bool {
        let Some(geo) = self.editing else {
            return false;
        };
        let state = ctx.space.map_or(&*ctx.model.state, |sp| sp.truth);
        let Ok(held) = kept(state, geo) else {
            return false;
        };
        let Some(own) = Self::own_shape(ctx, geo) else {
            return false;
        };
        let Some((lo, hi)) = bridge::range(&own) else {
            return false;
        };
        let span = hi - lo;
        let scale = |v: Point3, k: f64| [v[0] * k, v[1] * k, v[2] * k];
        let dot = |a: Point3, b: Point3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        // its derivatives leaving each end, by its parameter run 0 to 1
        // (`C(t) = B(1 - t)` at its end)
        let leaving = |i: usize| -> Option<[Point3; 4]> {
            let [p, a, b, c] = bridge::derivatives(&own, if i == 0 { lo } else { hi })?;
            let s = if i == 0 { span } else { -span };
            Some([
                p,
                scale(a, s),
                scale(b, span * span),
                scale(c, s * span * span),
            ])
        };
        let mut ends = [None, None];
        for (i, (on, meet)) in held.into_iter().enumerate() {
            let (Ok(shape), Some([p, ..])) = (Self::shape_for(ctx, on), leaving(i)) else {
                return false;
            };
            let Some(u) = bridge::nearest(&shape, p) else {
                return false;
            };
            ends[i] = Some(On::Curve { geo: on, shape, u });
            self.shaping[i] = Shaping {
                meet,
                ..Shaping::default()
            };
        }
        self.ends = ends;
        self.placing = None;
        // the way each leaves, then the tensions, which the speed of both
        // ways' turn scales
        for i in 0..2 {
            if let (Some(e), Some(o), Some(d)) = (self.end(i), self.end(1 - i), leaving(i))
                && let Some(w) = bridge::way(&e, o.read.p)
                && dot(d[1], w) < 0.0
            {
                self.shaping[i].flip = true;
            }
        }
        let (Some(a), Some(b)) = (self.end(0), self.end(1)) else {
            return false;
        };
        let (speed, n) = (bridge::speed(&a, &b), bridge::degree(&a, &b));
        for i in 0..2 {
            if let (Some(e), Some(o), Some([_, d1, d2, d3])) =
                (self.end(i), self.end(1 - i), leaving(i))
                && let Some(w) = bridge::way(&e, o.read.p)
            {
                self.shaping[i].tension = bridge::tensions_of(&e, w, n, speed, [d1, d2, d3]);
            }
            // a contact end leaves as it was kept, its control point beside
            // it where the solver left it
            if let (Some(e), Some([_, d1, ..])) = (self.end(i), leaving(i))
                && e.order() == 0
            {
                self.shaping[i].lead = Some(d1);
            }
        }
        // what it reads makes the curve again, to a millionth of its size
        let (Some(made), SpaceShape::BSpline { poles, .. }) = (self.shaped_now(ctx), &own) else {
            return false;
        };
        let far = |p: &Point3, q: &Point3| (p[0] - q[0]).hypot(p[1] - q[1]).hypot(p[2] - q[2]);
        let size = poles.iter().map(|p| far(p, &poles[0])).fold(1.0, f64::max);
        made.poles.len() == poles.len()
            && made
                .poles
                .iter()
                .zip(poles)
                .all(|(p, q)| far(p, q) <= 1e-6 * size)
    }

    fn both(&self) -> Option<(&On, &On)> {
        Some((self.ends[0].as_ref()?, self.ends[1].as_ref()?))
    }

    /// End `i` as the bridge's maths reads it, lying on `on`.
    fn end_on(&self, i: usize, on: &On) -> Option<End> {
        let s = self.shaping[i];
        Some(End {
            read: on.read()?,
            meet: s.meet,
            tension: s.tension,
            flip: s.flip,
            lead: s.lead,
        })
    }

    fn end(&self, i: usize) -> Option<End> {
        self.end_on(i, self.ends[i].as_ref()?)
    }

    /// How end `i` meets as it can (a face takes no flow), 0 where it is not
    /// placed.
    fn order(&self, i: usize) -> usize {
        self.end(i).map_or(0, |e| e.order())
    }

    /// A curve where the sketch names it `geo`: in a 3D sketch where it is,
    /// the sketch's own or the model's or another sketch's under it; on a
    /// plane, its curve there at height 0.
    fn shape_for(ctx: &ToolContext<'_>, geo: GeoId) -> Result<SpaceShape, NotBridged> {
        let Some(sp) = ctx.space else {
            let g = ctx.model.geometry(geo).ok_or(NotBridged::NoCurve)?;
            return bridge::lifted(&g.geometry);
        };
        let shape = match underlay_index(geo) {
            Some(k) => sp.underlay.get(k).and_then(|u| u.space.clone()),
            None => crate::space::shape_of(sp.truth, geo).cloned(),
        }
        .ok_or(NotBridged::NoCurve)?;
        match shape {
            SpaceShape::Line { .. }
            | SpaceShape::Arc { .. }
            | SpaceShape::WholeCircle { .. }
            | SpaceShape::BSpline { .. } => Ok(shape),
            _ => Err(NotBridged::NoCurve),
        }
    }

    /// What of the sketch a click may place an end on: a curve, not a part
    /// of one (a control point's circle, a spline's leg, an ellipse's axis).
    fn may_take(item: SketchItem, ctx: &ToolContext<'_>) -> bool {
        matches!(item, SketchItem::Edge { geo } if !ctx.model.is_curve_part(geo))
    }

    /// The curve a click at `p` takes: the model's edges and sketches'
    /// curves (`Picks::CURVES`, the one picker every tool picks with).
    fn curve_at(p: Point2, ctx: &ToolContext<'_>, not: Option<GeoId>) -> Option<GeoId> {
        let take = |item: SketchItem| {
            Self::may_take(item, ctx)
                && !matches!(item, SketchItem::Edge { geo } if Some(geo) == not)
        };
        match ctx.take(p, Picks::CURVES, take)? {
            SketchItem::Edge { geo } => Some(geo),
            _ => None,
        }
    }

    /// Where a click at `p` would place an end, or why it places none (none
    /// said: nothing there).
    fn end_at(
        p: Point2,
        ctx: &ToolContext<'_>,
        not: Option<GeoId>,
    ) -> Result<On, Option<cad_words::Text>> {
        if let Some(geo) = Self::curve_at(p, ctx, not) {
            match Self::shape_for(ctx, geo) {
                Ok(shape) => {
                    if let Some(u) = bridge::nearest_seen(&shape, lens(ctx), p) {
                        return Ok(On::Curve { geo, shape, u });
                    }
                }
                Err(NotBridged::Closed) => return Err(Some(words::CLICK_AN_OPEN_CURVE.into())),
                Err(NotBridged::NoCurve) => {}
            }
        }
        if let Some(sp) = ctx.space
            && let Some(f) = sp.face
        {
            return Ok(On::Face {
                face: f.face.clone(),
                p: f.place,
                n: f.normal,
            });
        }
        Err(None)
    }

    /// End `i` placed on `on`: a face takes no flow, and it leaves the way
    /// nearer the other end again.
    fn place(&mut self, i: usize, on: On) {
        if on.on_face() && self.shaping[i].meet == Meet::Flow {
            self.shaping[i].meet = Meet::Curvature;
        }
        self.shaping[i].flip = false;
        self.shaping[i].lead = None;
        self.ends[i] = Some(on);
        self.placing = (0..2).find(|&k| self.ends[k].is_none());
    }

    /// End `i` meets as it does next: round the four, on a face round three.
    fn turn_meet(&mut self, i: usize) {
        let face = self.ends[i].as_ref().is_some_and(On::on_face);
        self.shaping[i].meet = self.shaping[i].meet.next(face);
    }

    /// Where end `i`'s G badge is, its point seen at `at`: below and right of
    /// it, where the words of how it met were.
    fn badge_at(at: Point2, ctx: &ToolContext<'_>) -> Point2 {
        let px = ctx.snap.tolerance / 8.0;
        [at[0] + 24.0 * px, at[1] - 20.0 * px]
    }

    /// The bridge between `a` and `b` as the view sees it, `curves` saying
    /// which end lies on a curve.
    fn shaped(a: &End, b: &End, curves: [bool; 2], ctx: &ToolContext<'_>) -> Option<Shaped> {
        let lens = lens(ctx);
        let poles = bridge::poles(a, b)?;
        let seen = |p: Point3| lens.to_sketch(p);
        let n = poles.len() - 1;
        let pole = |i: usize, k: usize| poles[if i == 0 { k } else { n - k }];
        let at = [seen(pole(0, 0)), seen(pole(1, 0))];
        let orders = [a.order(), b.order()];
        let tips: [[Option<Point2>; 3]; 2] = std::array::from_fn(|i| {
            std::array::from_fn(|k| (orders[i] > k && k < n).then(|| seen(pole(i, k + 1))))
        });
        let legs: [Point2; 2] = std::array::from_fn(|i| {
            let q = seen(pole(i, 1));
            [q[0] - at[i][0], q[1] - at[i][1]]
        });
        // a flip behind an end on a curve, where it would leave flipped
        let px = ctx.snap.tolerance / 8.0;
        let flips: [Option<Point2>; 2] = std::array::from_fn(|i| {
            if !curves[i] || orders[i] == 0 {
                return None;
            }
            let d = legs[i];
            let l = d[0].hypot(d[1]);
            if l < 1e-12 {
                return None;
            }
            let (ux, uy) = (d[0] / l, d[1] / l);
            Some([at[i][0] - ux * 26.0 * px, at[i][1] - uy * 26.0 * px])
        });
        Some(Shaped {
            poles,
            at,
            tips,
            legs,
            flips,
        })
    }

    /// The bridge as placed, as the view sees it.
    fn shaped_now(&self, ctx: &ToolContext<'_>) -> Option<Shaped> {
        let (a, b) = self.both()?;
        Self::shaped(
            &self.end_on(0, a)?,
            &self.end_on(1, b)?,
            [!a.on_face(), !b.on_face()],
            ctx,
        )
    }

    /// The handle at `p`, of which end: a G badge first, then a flip, a
    /// tension's, a diamond. The badges of the ends placed answer while the
    /// other is to be placed; the rest once both are.
    fn grip_at(&self, p: Point2, ctx: &ToolContext<'_>) -> Option<(usize, Grip)> {
        let px = ctx.snap.tolerance / 8.0;
        let d = |q: Point2| (q[0] - p[0]).hypot(q[1] - p[1]);
        let lens = lens(ctx);
        let badge = (0..2)
            .filter_map(|i| {
                let r = self.ends[i].as_ref()?.read()?;
                Some((d(Self::badge_at(lens.to_sketch(r.p), ctx)), i))
            })
            .filter(|(x, _)| *x <= 13.0 * px)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = badge {
            return Some((i, Grip::Meet));
        }
        let s = self.shaped_now(ctx)?;
        let reach = ctx.snap.tolerance * 1.3;
        let nearest = |offers: Vec<(Option<Point2>, usize, Grip)>| {
            offers
                .into_iter()
                .filter_map(|(q, i, g)| q.map(|q| (d(q), i, g)))
                .filter(|(x, _, _)| *x <= reach)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, i, g)| (i, g))
        };
        let flips = (0..2).map(|i| (s.flips[i], i, Grip::Flip)).collect();
        let tips = (0..2)
            .flat_map(|i| (0..3).map(move |k| (i, k)))
            .map(|(i, k)| (s.tips[i][k], i, Grip::Tension(k)))
            .collect();
        let slides = (0..2)
            .map(|i| {
                (
                    matches!(self.ends[i], Some(On::Curve { .. })).then_some(s.at[i]),
                    i,
                    Grip::Slide,
                )
            })
            .collect();
        nearest(flips)
            .or_else(|| nearest(tips))
            .or_else(|| nearest(slides))
    }

    /// The handle held follows the pointer at `p`.
    fn drag_to(&mut self, p: Point2, ctx: &ToolContext<'_>) {
        let Some((i, grip)) = self.grab else { return };
        match grip {
            Grip::Slide => {
                let lens = lens(ctx);
                if let Some(On::Curve { shape, u, .. }) = &mut self.ends[i]
                    && let Some(v) = bridge::nearest_seen(shape, lens, p)
                {
                    *u = v;
                }
            }
            Grip::Tension(k) => {
                let Some(s) = self.shaped_now(ctx) else {
                    return;
                };
                let Some(tip) = s.tips[i][k] else { return };
                let t = &mut self.shaping[i].tension[k];
                if k == 0 {
                    // along the arrow, as far as the pointer is
                    let e = s.at[i];
                    let d = [tip[0] - e[0], tip[1] - e[1]];
                    let l2 = d[0] * d[0] + d[1] * d[1];
                    if l2 < 1e-18 {
                        return;
                    }
                    let ratio = ((p[0] - e[0]) * d[0] + (p[1] - e[1]) * d[1]) / l2;
                    *t = (*t * ratio).clamp(*TENSION_G1.start(), *TENSION_G1.end());
                } else {
                    // the dot along the first leg's way, a leg a tension of 1
                    let leg = s.legs[i];
                    let l2 = leg[0] * leg[0] + leg[1] * leg[1];
                    if l2 < 1e-18 {
                        return;
                    }
                    let moved = ((p[0] - tip[0]) * leg[0] + (p[1] - tip[1]) * leg[1]) / l2;
                    *t = (*t + moved).clamp(*TENSION_MORE.start(), *TENSION_MORE.end());
                }
            }
            Grip::Flip | Grip::Meet => {}
        }
    }

    /// The pane's values once both ends are placed, in Tab order: per end,
    /// where along its curve, then its tensions as far as it meets.
    fn values(&self) -> Vec<Val> {
        if self.both().is_none() {
            return vec![];
        }
        let mut out = vec![];
        for i in 0..2 {
            if matches!(self.ends[i], Some(On::Curve { .. })) {
                out.push(Val::Along(i));
            }
            for k in 0..self.order(i).min(3) {
                out.push(Val::Tension(i, k));
            }
        }
        out
    }

    fn field(&self, v: Val, ctx: &ToolContext<'_>) -> Field {
        let i = match v {
            Val::Along(i) | Val::Tension(i, _) => i,
        };
        let at = self.ends[i]
            .as_ref()
            .and_then(On::read)
            .map_or([0.0, 0.0], |r| lens(ctx).to_sketch(r.p));
        let (label, kind, value) = match v {
            Val::Along(i) => (
                words::POSITION,
                FieldKind::Percent,
                match &self.ends[i] {
                    Some(On::Curve { shape, u, .. }) => bridge::fraction(shape, *u) * 100.0,
                    _ => 0.0,
                },
            ),
            Val::Tension(i, k) => (
                [words::TENSION_G1, words::TENSION_G2, words::TENSION_G3][k],
                FieldKind::Factor,
                self.shaping[i].tension[k],
            ),
        };
        Field {
            label,
            kind,
            value,
            locked: false,
            at,
        }
    }

    /// A value typed (`Some`), or put back as it starts (`None`).
    fn set_value(&mut self, index: usize, value: Option<f64>) {
        let Some(v) = self.values().get(index).copied() else {
            return;
        };
        match (v, value) {
            (Val::Along(i), Some(x)) => {
                if let Some(On::Curve { shape, u, .. }) = &mut self.ends[i]
                    && let Some(at) = bridge::at_fraction(shape, x / 100.0)
                {
                    *u = at;
                }
            }
            (Val::Along(_), None) => {}
            (Val::Tension(i, k), x) => {
                let range = if k == 0 { TENSION_G1 } else { TENSION_MORE };
                self.shaping[i].tension[k] =
                    x.unwrap_or(TENSIONS[k]).clamp(*range.start(), *range.end());
            }
        }
    }

    /// The batch that keeps it: the curve with its control points shown, and
    /// with `infer` the relations that hold each end. In a 3D sketch the
    /// model's elements it holds to linked first, each end Point on Curve and
    /// Tangent, Equal Curvature or Flow as it meets; on a plane each end one
    /// relation that holds it on its curve itself (a curve's end Tangent,
    /// Equal Curvature or Flow to a curve lies on it), the model's linked as
    /// the batch goes out (`underlay::resolve`).
    /// OK on an edit: curve `geo` becomes the bridge on `poles` where it is,
    /// keeping its id, its construction and every relation on it but those
    /// that held its ends (its control points rebuilt round it as a change of
    /// degree rebuilds them, `control_points`), then its ends held as a new
    /// bridge's are: one step.
    fn keep_edit(
        &self,
        ctx: &ToolContext<'_>,
        geo: GeoId,
        poles: Vec<Point3>,
    ) -> Option<Vec<SketchOp>> {
        let (a, b) = self.both()?;
        // still a bridge, the sketch changed under it or not
        kept(ctx.space.map_or(&*ctx.model.state, |sp| sp.truth), geo).ok()?;
        let (mut state, remap) = match ctx.space {
            None => {
                let new = crate::spline::Nurbs::of(&bridge::plane_shape(&poles))?;
                crate::control_points::reshape_mapped(&ctx.model.state, geo, &new)?
            }
            Some(sp) => {
                let (state, remap, _) =
                    crate::control_points::replace_in_space(sp.truth, geo, &poles)?;
                (state, remap)
            }
        };
        let now = |g: GeoId| -> Option<GeoId> {
            match usize::try_from(g.0) {
                Ok(i) => remap.get(i).copied().flatten(),
                Err(_) => Some(g),
            }
        };
        let curve = now(geo)?;
        state.constraints.retain(|c| holding(c, curve).is_none());
        let mut ops = vec![match ctx.space {
            None => crate::control_points::restore(state),
            Some(_) => crate::control_points::restore_in_space(state),
        }];
        if !ctx.infer {
            return Some(ops);
        }
        let relation = |kind, pos, to: GeoId| SketchOp::AddConstraint {
            kind,
            first: GeoRef { geo: curve, pos },
            second: Some(GeoRef {
                geo: to,
                pos: PointPos::None,
            }),
            third: None,
            value: None,
            driving: true,
            picked_first: None,
        };
        // an edge of the model not yet in the sketch is linked first, as a
        // new bridge's is (after the sketch is put back, which names its own)
        let mut linked: Vec<ElementRef> = vec![];
        let mut holds = vec![];
        for (i, pos, on) in [(0, PointPos::Start, a), (1, PointPos::End, b)] {
            let On::Curve { geo: on, .. } = on else {
                return None;
            };
            let to = match (ctx.space, underlay_index(*on)) {
                (Some(sp), Some(k)) => {
                    let element = sp.underlay.get(k)?.source.clone();
                    let j = linked
                        .iter()
                        .position(|e| *e == element)
                        .unwrap_or_else(|| {
                            linked.push(element);
                            linked.len() - 1
                        });
                    pending_external(j)
                }
                // on a plane the editor links it as it sends the step
                (None, Some(_)) => *on,
                _ => now(*on)?,
            };
            let meet = self.shaping[i].meet;
            if ctx.space.is_some() {
                holds.push(relation(ConstraintKind::PointOnCurve, pos, to));
                if let Some(kind) = meet.kind() {
                    holds.push(relation(kind, pos, to));
                }
            } else {
                let kind = meet.kind().unwrap_or(ConstraintKind::PointOnCurve);
                holds.push(relation(kind, pos, to));
            }
        }
        ops.extend(linked.into_iter().map(|e| SketchOp::AddExternal {
            object: e.object,
            element: e.element,
        }));
        ops.extend(holds);
        Some(ops)
    }

    fn keep(&self, ctx: &ToolContext<'_>) -> Option<Vec<SketchOp>> {
        let s = self.shaped_now(ctx)?;
        if let Some(geo) = self.editing {
            return self.keep_edit(ctx, geo, s.poles);
        }
        let (a, b) = self.both()?;
        let me = |pos| GeoRef {
            geo: pending_geo(0),
            pos,
        };
        let relation = |kind, first, to| SketchOp::AddConstraint {
            kind,
            first,
            second: Some(to),
            third: None,
            value: None,
            driving: true,
            picked_first: None,
        };
        let Some(sp) = ctx.space else {
            let mut ops = vec![
                SketchOp::AddGeometry {
                    geometry: bridge::plane_shape(&s.poles),
                    construction: ctx.construction,
                },
                SketchOp::ShowControlPoints {
                    geo: pending_geo(0),
                },
            ];
            if ctx.infer {
                for (i, pos, on) in [(0, PointPos::Start, a), (1, PointPos::End, b)] {
                    let On::Curve { geo, .. } = on else { continue };
                    let kind = self.shaping[i]
                        .meet
                        .kind()
                        .unwrap_or(ConstraintKind::PointOnCurve);
                    let to = GeoRef {
                        geo: *geo,
                        pos: PointPos::None,
                    };
                    ops.push(relation(kind, me(pos), to));
                }
            }
            return Some(ops);
        };
        let mut linked: Vec<ElementRef> = vec![];
        let mut target = |on: &On| -> Option<GeoRef> {
            let element = match on {
                On::Curve { geo, .. } => match underlay_index(*geo) {
                    None => {
                        return Some(GeoRef {
                            geo: *geo,
                            pos: PointPos::None,
                        });
                    }
                    Some(k) => sp.underlay.get(k)?.source.clone(),
                },
                On::Face { face, .. } => face.clone(),
            };
            let j = linked
                .iter()
                .position(|e| *e == element)
                .unwrap_or_else(|| {
                    linked.push(element);
                    linked.len() - 1
                });
            Some(GeoRef {
                geo: pending_external(j),
                pos: PointPos::None,
            })
        };
        let ends = if ctx.infer {
            vec![
                (PointPos::Start, target(a)?, self.shaping[0].meet),
                (PointPos::End, target(b)?, self.shaping[1].meet),
            ]
        } else {
            vec![]
        };
        let mut ops: Vec<SketchOp> = linked
            .into_iter()
            .map(|e| SketchOp::AddExternal {
                object: e.object,
                element: e.element,
            })
            .collect();
        ops.push(SketchOp::AddSpace {
            shape: bridge::shape(s.poles),
            construction: ctx.construction,
        });
        ops.push(SketchOp::ShowControlPoints {
            geo: pending_geo(0),
        });
        for (pos, to, meet) in ends {
            ops.push(relation(ConstraintKind::PointOnCurve, me(pos), to));
            if let Some(kind) = meet.kind() {
                ops.push(relation(kind, me(pos), to));
            }
        }
        Some(ops)
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let mut out = ToolOutput::default();
        let lens = lens(ctx);
        let seen = |p: Point3| lens.to_sketch(p);
        let px = ctx.snap.tolerance / 8.0;
        // what a click would place, while an end is to be placed
        let coming = match (self.placing, self.cursor) {
            (Some(i), Some(p)) => Self::end_at(p, ctx, self.editing).ok().map(|on| (i, on)),
            _ => None,
        };
        let on = |k: usize| match &coming {
            Some((i, on)) if *i == k => Some(on),
            _ => self.ends[k].as_ref(),
        };
        let ends: [Option<End>; 2] = std::array::from_fn(|k| self.end_on(k, on(k)?));
        let placed = self.both().is_some() && coming.is_none();
        let lit = |i: usize, g: Grip| self.grab == Some((i, g)) || self.hot == Some((i, g));
        let badge = |out: &mut ToolOutput, i: usize, at: Point2, e: &End| {
            out.preview.push(Preview::Handle {
                kind: HandleKind::Meet {
                    order: e.order() as u8,
                },
                at: Self::badge_at(at, ctx),
                lit: self.ends[i].is_some() && lit(i, Grip::Meet),
            });
        };
        if let [Some(a), Some(b)] = &ends
            && let Some(s) = Self::shaped(
                a,
                b,
                [
                    on(0).is_some_and(|o| !o.on_face()),
                    on(1).is_some_and(|o| !o.on_face()),
                ],
                ctx,
            )
        {
            let shape = bridge::shape(s.poles.clone());
            out.preview.push(Preview::Geometry {
                geometry: shape.seen(seen),
                construction: false,
            });
            // its control polygon
            for w in s.poles.windows(2) {
                out.preview.push(Preview::Geometry {
                    geometry: Geometry::Line {
                        start: seen(w[0]),
                        end: seen(w[1]),
                    },
                    construction: true,
                });
            }
            for p in &s.poles[1..s.poles.len() - 1] {
                out.preview.push(Preview::Vertex(seen(*p)));
            }
            // its curvature comb, a quarter of the chord at its most
            let reads: Vec<Read> = (0..=48)
                .filter_map(|k| bridge::read_curve(&shape, k as f64 / 48.0))
                .collect();
            let most = reads
                .iter()
                .filter_map(|r| r.curve)
                .map(|c| (c.bend[0].powi(2) + c.bend[1].powi(2) + c.bend[2].powi(2)).sqrt())
                .fold(0.0, f64::max);
            let chord = {
                let (p, q) = (s.poles[0], s.poles[s.poles.len() - 1]);
                ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2)).sqrt()
            };
            if most > 1e-12 {
                let k = 0.25 * chord / most;
                out.preview.push(Preview::Comb(
                    reads
                        .iter()
                        .filter_map(|r| {
                            let c = r.curve?;
                            let tip = [
                                r.p[0] - c.bend[0] * k,
                                r.p[1] - c.bend[1] * k,
                                r.p[2] - c.bend[2] * k,
                            ];
                            Some((seen(r.p), seen(tip)))
                        })
                        .collect(),
                ));
            }
            // each end: how far along, how it meets, and once both are down,
            // its handles
            for (i, e) in [a, b].into_iter().enumerate() {
                let at = s.at[i];
                if let Some(On::Curve { shape, u, .. }) = on(i) {
                    // after its G badge, read with it ("G1 67% along"), clear of
                    // the arrows round the end
                    let b = Self::badge_at(at, ctx);
                    out.preview.push(Preview::Label {
                        at: [b[0] + 20.0 * px, b[1]],
                        text: words::u_along(format!("{:.0}", bridge::fraction(shape, *u) * 100.0))
                            .to_string(),
                        tone: LabelTone::Along,
                    });
                }
                badge(&mut out, i, at, e);
                if !placed {
                    out.preview.push(Preview::Vertex(at));
                    continue;
                }
                if matches!(self.ends[i], Some(On::Curve { .. })) {
                    out.preview.push(Preview::Handle {
                        kind: HandleKind::Slide,
                        at,
                        lit: lit(i, Grip::Slide),
                    });
                } else {
                    out.preview.push(Preview::Vertex(at));
                }
                let leg = s.legs[i];
                let l = leg[0].hypot(leg[1]);
                for k in 0..3 {
                    let Some(tip) = s.tips[i][k] else { continue };
                    let held = lit(i, Grip::Tension(k));
                    out.preview.push(Preview::Handle {
                        kind: if k == 0 {
                            HandleKind::Tension { from: at }
                        } else {
                            HandleKind::Along {
                                way: if l > 1e-12 {
                                    [leg[0] / l, leg[1] / l]
                                } else {
                                    [1.0, 0.0]
                                },
                            }
                        },
                        at: tip,
                        lit: held,
                    });
                    // G1's always, as before; G2's and G3's while pointed at
                    if k == 0 || held {
                        let t = self.shaping[i].tension[k];
                        // above its grip, clear of the next control point's ring
                        out.preview.push(Preview::Label {
                            at: [tip[0] + 6.0 * px, tip[1] + 18.0 * px],
                            text: cad_words::Shown::new(if k == 0 {
                                format!("{t:.2}")
                            } else {
                                format!("{t:+.2}")
                            })
                            .to_string(),
                            tone: LabelTone::Tension,
                        });
                    }
                }
                if let Some(f) = s.flips[i] {
                    out.preview.push(Preview::Handle {
                        kind: HandleKind::Flip,
                        at: f,
                        lit: lit(i, Grip::Flip),
                    });
                }
            }
        } else {
            for (i, e) in ends.iter().enumerate() {
                let Some(e) = e else { continue };
                let at = seen(e.read.p);
                out.preview.push(Preview::Vertex(at));
                badge(&mut out, i, at, e);
            }
        }
        // how the next end would meet, beside the pointer, where nothing is
        // under it to place it on
        if let (Some(i), Some(p), None) = (self.placing, self.cursor, &coming) {
            out.preview.push(Preview::Handle {
                kind: HandleKind::Meet {
                    order: self.shaping[i].meet.order() as u8,
                },
                at: Self::badge_at(p, ctx),
                lit: false,
            });
        }
        out.hint = if let Some(why) = &self.said {
            why.clone()
        } else if let Some((i, Grip::Meet)) = self.hot {
            let face = self.ends[i].as_ref().is_some_and(On::on_face);
            let next = self.shaping[i].meet.next(face);
            words::click_for_g_title(next.g(), next.title())
        } else {
            match self.placing {
                Some(1) if self.ends[0].is_some() => {
                    words::click_where_it_ends_tab_how(self.shaping[1].meet.title())
                }
                Some(_) if ctx.space.is_some() => words::CLICK_WHERE_IT_STARTS_AND_WHERE.into(),
                Some(_) => words::CLICK_WHERE_IT_STARTS_ON_A_PLANE.into(),
                None => words::DRAG_A_HANDLE.into(),
            }
        };
        out.fields = self
            .values()
            .into_iter()
            .map(|v| self.field(v, ctx))
            .collect();
        out
    }

    /// End `i`'s part of the pane: what it lies on, how it meets, its values
    /// and its direction.
    fn group(&self, i: usize, values: &[Val]) -> PaneGroup {
        let on = self.ends[i].as_ref();
        let face = on.is_some_and(On::on_face);
        let s = self.shaping[i];
        let waiting = match (self.in_space, i) {
            (false, 0) => words::CLICK_A_CURVE_WHERE_IT_STARTS,
            (false, _) => words::CLICK_A_CURVE_WHERE_IT_ENDS,
            (true, 0) => words::CLICK_WHERE_IT_STARTS_IN_SPACE,
            (true, _) => words::CLICK_WHERE_IT_ENDS_IN_SPACE,
        };
        let title = [words::START, words::END][i];
        PaneGroup {
            id: ENDS[i],
            title,
            boxes: vec![PaneBox {
                id: ENDS[i],
                title,
                items: match on {
                    Some(On::Curve { geo, .. }) => vec![SketchItem::Edge { geo: *geo }],
                    _ => vec![],
                },
                picks: Picks::CURVES,
                active: self.placing == Some(i),
                waiting: waiting.text(),
                fallback: face.then(|| words::A_FACE_OF_THE_MODEL.text()),
            }],
            choices: vec![PaneOneOf {
                id: MEETS[i],
                label: words::CONTINUITY.text(),
                value: s.meet.id(),
                options: Meet::ALL
                    .into_iter()
                    .map(|m| PaneOption {
                        value: m.id(),
                        label: m.g(),
                        tip: Some(m.title().text()),
                        why_not: (face && m == Meet::Flow)
                            .then(|| words::PLACE_THIS_END_ON_AN_EDGE.into()),
                    })
                    .collect(),
            }],
            fields: values
                .iter()
                .enumerate()
                .filter(|(_, v)| matches!(v, Val::Along(e) | Val::Tension(e, _) if *e == i))
                .map(|(k, _)| k)
                .collect(),
            switches: (matches!(on, Some(On::Curve { .. })) && self.order(i) >= 1)
                .then(|| PaneSwitch {
                    id: REVERSES[i],
                    label: words::REVERSE_DIRECTION.text(),
                    on: s.flip,
                })
                .into_iter()
                .collect(),
        }
    }
}

/// A kept bridge's handles while it is selected: at each end of a curve
/// selected that the sketch holds on another curve (Point on Curve, or on a
/// plane Tangent, Equal Curvature or Flow, each of which holds an end on the
/// curve there), a diamond; held Tangent, Equal Curvature or Flow, an arrow
/// to the control point next to it. Each stands on a point of the sketch's
/// own, its end or that control point, dragged as any is, the relations
/// keeping the end on what it lies on and the control point on the way it
/// leaves (its tension); a relation deleted takes its handle with it. As
/// `model` sees it: a 3D sketch's lens, or its plane.
pub fn held_handles(model: &crate::SketchModel, selected: &[SketchItem]) -> Vec<Preview> {
    let mut out = vec![];
    for h in held_ends(model, selected) {
        if h.slide {
            out.push(Preview::Handle {
                kind: HandleKind::Slide,
                at: h.end,
                lit: false,
            });
        }
        if h.tension {
            out.push(Preview::Handle {
                kind: HandleKind::Tension { from: h.end },
                at: h.next,
                lit: false,
            });
        }
    }
    out
}

/// Where [`held_handles`] stand and the point of the sketch each drags: a
/// diamond its curve's end, an arrow the control point it points to (where
/// the curve's control points show). A press there takes that point over
/// whatever else lies there: a bridge's end on
/// another curve's end, its diamond took that curve's end, which a drag then
/// moved.
pub fn held_grips(
    model: &crate::SketchModel,
    selected: &[SketchItem],
) -> Vec<(Point2, SketchItem)> {
    let mut out = vec![];
    for h in held_ends(model, selected) {
        if h.slide {
            out.push((
                h.end,
                SketchItem::Point {
                    geo: h.geo,
                    pos: h.pos,
                },
            ));
        }
        let (circles, _) = crate::control_points::handles(&model.state, h.geo);
        let next = match h.pos {
            PointPos::Start => circles.get(1),
            _ => circles.len().checked_sub(2).and_then(|k| circles.get(k)),
        };
        if h.tension
            && circles.len() == h.poles
            && let Some(&geo) = next
        {
            out.push((
                h.next,
                SketchItem::Point {
                    geo,
                    pos: PointPos::Mid,
                },
            ));
        }
    }
    out
}

/// An end of a curve selected that the sketch holds on another curve, as
/// [`held_handles`] shows it.
struct HeldEnd {
    geo: GeoId,
    pos: PointPos,
    /// The curve's control points, how many.
    poles: usize,
    end: Point2,
    /// The control point next to the end.
    next: Point2,
    /// Held on the curve: a diamond.
    slide: bool,
    /// Held smooth there: an arrow.
    tension: bool,
}

fn held_ends(model: &crate::SketchModel, selected: &[SketchItem]) -> Vec<HeldEnd> {
    let mut out = vec![];
    for item in selected {
        let SketchItem::Edge { geo } = *item else {
            continue;
        };
        let Some(Geometry::BSpline { poles, .. }) = model.geometry(geo).map(|g| &g.geometry) else {
            continue;
        };
        if geo.0 < 0 || poles.len() < 2 {
            continue;
        }
        for (pos, end, next) in [
            (PointPos::Start, poles[0], poles[1]),
            (
                PointPos::End,
                poles[poles.len() - 1],
                poles[poles.len() - 2],
            ),
        ] {
            let me = GeoRef { geo, pos };
            let held = |kinds: &[ConstraintKind]| {
                model.state.constraints.iter().any(|c| {
                    kinds.contains(&c.kind)
                        && c.first == me
                        && c.second
                            .is_some_and(|r| r.pos == PointPos::None && r.geo != geo)
                })
            };
            let slide = held(&[
                ConstraintKind::PointOnCurve,
                ConstraintKind::Tangent,
                ConstraintKind::Curvature,
                ConstraintKind::Flow,
            ]);
            let tension = held(&[
                ConstraintKind::Tangent,
                ConstraintKind::Curvature,
                ConstraintKind::Flow,
            ]);
            if slide || tension {
                out.push(HeldEnd {
                    geo,
                    pos,
                    poles: poles.len(),
                    end,
                    next,
                    slide,
                    tension,
                });
            }
        }
    }
    out
}

/// How an end meets that relation `kind` holds on a curve: the relations a
/// bridge's ends are kept by.
fn meet_of(kind: ConstraintKind) -> Option<Meet> {
    match kind {
        ConstraintKind::PointOnCurve => Some(Meet::Contact),
        ConstraintKind::Tangent => Some(Meet::Tangent),
        ConstraintKind::Curvature => Some(Meet::Curvature),
        ConstraintKind::Flow => Some(Meet::Flow),
        _ => None,
    }
}

/// Relation `c` as one holding an end of `curve` on another curve, in either
/// order: which end, on what, and how it meets.
fn holding(c: &Constraint, curve: GeoId) -> Option<(PointPos, GeoId, Meet)> {
    let meet = meet_of(c.kind)?;
    let second = c.second.filter(|_| c.third.is_none())?;
    let (end, on) = if c.first.geo == curve {
        (c.first, second)
    } else if second.geo == curve {
        (second, c.first)
    } else {
        return None;
    };
    (matches!(end.pos, PointPos::Start | PointPos::End)
        && on.pos == PointPos::None
        && on.geo != curve)
        .then_some((end.pos, on.geo, meet))
}

/// Whether curve `geo` of `state` (a 3D sketch's as the engine holds it) is a
/// bridge to edit (Edit Bridge): a control point curve
/// whose ends are each held on one curve or edge, as a bridge is kept, and
/// still the curve the Bridge makes for them (one span, its degree theirs).
/// Each end's curve and how it meets, or why it is not one.
pub fn kept(state: &SketchState, geo: GeoId) -> Result<[(GeoId, Meet); 2], cad_words::Text> {
    let not = || cad_words::Text::from(words::SELECT_A_BRIDGE_TO_EDIT);
    let item = usize::try_from(geo.0)
        .ok()
        .and_then(|i| state.geometry.get(i))
        .ok_or_else(not)?;
    let Geometry::BSpline {
        poles,
        weights,
        knots,
        degree,
        periodic: false,
        ..
    } = &item.geometry
    else {
        return Err(not());
    };
    let mut ends: [Option<(GeoId, Meet)>; 2] = [None, None];
    for c in &state.constraints {
        let Some((pos, on, meet)) = holding(c, geo) else {
            continue;
        };
        let end = &mut ends[usize::from(pos == PointPos::End)];
        match end {
            None => *end = Some((on, meet)),
            Some((was, m)) if *was == on => {
                if meet.order() > m.order() {
                    *m = meet;
                }
            }
            // held on two curves at once
            Some(_) => return Err(not()),
        }
    }
    let [Some(a), Some(b)] = ends else {
        return Err(not());
    };
    let on_face = |g: GeoId| {
        g.0 <= -3
            && state
                .space
                .as_ref()
                .and_then(|s| s.external.get((-3 - g.0) as usize))
                .is_some_and(|s| matches!(s, SpaceShape::Face))
    };
    if on_face(a.0) || on_face(b.0) {
        return Err(words::A_BRIDGE_ON_A_FACE.into());
    }
    let made = (a.1.order().min(3) + b.1.order().min(3) + 1).max(3);
    let plain = weights.iter().all(|w| (w - 1.0).abs() < 1e-12);
    if *degree as usize != made || poles.len() != made + 1 || knots.len() != 2 || !plain {
        return Err(words::THIS_BRIDGE_WAS_RESHAPED.into());
    }
    Ok([a, b])
}

impl SketchTool for BridgeTool {
    fn id(&self) -> &'static str {
        "sketch.bridge"
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        self.in_space = ctx.space.is_some();
        // an edit that cannot read its bridge as it is ends at once (Edit
        // Bridge then says why)
        if std::mem::take(&mut self.unread) && !self.open(ctx) {
            return ToolOutput {
                done: true,
                ..ToolOutput::default()
            };
        }
        match event {
            ToolEvent::Move(p) => {
                if self.cursor != Some(p) {
                    self.said = None;
                }
                self.cursor = Some(p);
                if self.grab.is_some() {
                    self.drag_to(p, ctx);
                } else {
                    self.hot = self.grip_at(p, ctx);
                    let lens = lens(ctx);
                    let d = |i: usize| -> Option<f64> {
                        let q = lens.to_sketch(self.ends[i].as_ref()?.read()?.p);
                        Some((q[0] - p[0]).hypot(q[1] - p[1]))
                    };
                    self.near = self.hot.map(|(i, _)| i).or(match (d(0), d(1)) {
                        (Some(a), Some(b)) => Some(if a <= b { 0 } else { 1 }),
                        (Some(_), None) => Some(0),
                        (None, Some(_)) => Some(1),
                        (None, None) => None,
                    });
                }
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                self.said = None;
                // a handle held (pressed, dragged) is let go
                if self.grab.take().is_some() {
                    return self.output(ctx);
                }
                // a G badge turns how its end meets, before anything else
                if let Some((i, Grip::Meet)) = self.grip_at(p, ctx) {
                    self.turn_meet(i);
                    self.hot = self.grip_at(p, ctx);
                    return self.output(ctx);
                }
                // an end to place goes where the click lands, if it can
                if let Some(i) = self.placing {
                    match Self::end_at(p, ctx, self.editing) {
                        Ok(on) => {
                            self.place(i, on);
                            self.hot = self.grip_at(p, ctx);
                            return self.output(ctx);
                        }
                        Err(why) => {
                            if self.grip_at(p, ctx).is_none() {
                                self.said = Some(why.unwrap_or_else(|| {
                                    if ctx.space.is_some() {
                                        words::CLICK_AN_EDGE_A_CURVE_OR.into()
                                    } else {
                                        words::CLICK_A_CURVE_FOR_THE.into()
                                    }
                                }));
                                return self.output(ctx);
                            }
                        }
                    }
                }
                match self.grip_at(p, ctx) {
                    Some((i, Grip::Flip)) => self.shaping[i].flip = !self.shaping[i].flip,
                    Some(g) => self.grab = Some(g),
                    None => {}
                }
                self.output(ctx)
            }
            ToolEvent::Confirm | ToolEvent::Finish => {
                let mut out = self.output(ctx);
                // an edit ends with it, the curve put in its place, once
                // both its ends are placed
                if self.editing.is_some() {
                    if self.both().is_none() {
                        return out;
                    }
                    if let Some(ops) = self.keep(ctx) {
                        out.commit = ops;
                        out.commit_name = words::EDIT_BRIDGE;
                    }
                    out.preview.clear();
                    out.done = true;
                    return out;
                }
                if let Some(ops) = self.keep(ctx) {
                    out.commit = ops;
                    out.commit_name = words::BRIDGE;
                    // the next meets as this one did, its tensions as they start
                    self.ends = [None, None];
                    self.placing = Some(0);
                    for s in &mut self.shaping {
                        s.tension = TENSIONS;
                        s.flip = false;
                    }
                    self.grab = None;
                    self.hot = None;
                    self.near = None;
                    let after = self.output(ctx);
                    out.preview.clear();
                    out.hint = after.hint;
                    out.fields = after.fields;
                }
                out
            }
            ToolEvent::Cancel => {
                if self.grab.take().is_some() {
                    return self.output(ctx);
                }
                if self.busy() && self.editing.is_none() {
                    self.ends = [None, None];
                    self.placing = Some(0);
                    self.hot = None;
                    self.near = None;
                    return self.output(ctx);
                }
                let mut out = self.output(ctx);
                out.done = true;
                out
            }
            ToolEvent::SetField { index, value } => {
                self.set_value(index, value);
                self.output(ctx)
            }
        }
    }

    fn busy(&self) -> bool {
        self.ends.iter().any(Option::is_some)
    }

    fn takes_at(&self, p: Point2, ctx: &ToolContext<'_>) -> Option<SketchItem> {
        self.placing?;
        Self::curve_at(p, ctx, self.editing).map(|geo| SketchItem::Edge { geo })
    }

    fn admits(&self, item: SketchItem, ctx: &ToolContext<'_>) -> bool {
        Self::may_take(item, ctx)
            && !matches!(item, SketchItem::Edge { geo } if Some(geo) == self.editing)
    }

    /// `"box"`, `"start"` or `"end"`: the next click places that end
    /// (again). `"remove"`, `"start:0"` or `"end:0"`: that end taken off, to
    /// place again. `"meet:start"`, `"meet:end"`: how that end meets, by its
    /// id (`"flow"`). `"meet"`: `"next"` turns how the end to be placed meets
    /// (Tab), else the end nearest the pointer; an id sets it.
    /// `"reverse:start"`, `"reverse:end"`: `"on"`, `"off"`, else turned.
    fn option(&mut self, name: &str, value: &str) -> bool {
        self.said = None;
        let end_of = |id: &str| ENDS.iter().position(|e| *e == id);
        let set_meet = |this: &mut Self, i: usize| {
            let face = this.ends[i].as_ref().is_some_and(On::on_face);
            this.shaping[i].meet = match Meet::of_id(value) {
                Some(Meet::Flow) if face => Meet::Curvature,
                Some(m) => m,
                None => this.shaping[i].meet.next(face),
            };
        };
        match name {
            "box" => match end_of(value) {
                Some(i) => self.placing = Some(i),
                None => return false,
            },
            "remove" => match value.split_once(':').and_then(|(e, _)| end_of(e)) {
                Some(i) => {
                    self.ends[i] = None;
                    self.placing = Some(i);
                    self.grab = None;
                }
                None => return false,
            },
            "meet" => {
                let i = self.placing.or(self.near).unwrap_or(1);
                set_meet(self, i);
            }
            _ => {
                if let Some(i) = MEETS.iter().position(|m| *m == name) {
                    set_meet(self, i);
                } else if let Some(i) = REVERSES.iter().position(|r| *r == name) {
                    self.shaping[i].flip = match value {
                        "on" => true,
                        "off" => false,
                        _ => !self.shaping[i].flip,
                    };
                } else {
                    return false;
                }
            }
        }
        true
    }

    /// Start and End, each what it lies on, how it meets, where along, its
    /// tensions and its direction; nothing over them. Its values are typed
    /// there, not by the pointer.
    fn pane(&self) -> Option<Pane> {
        let values = self.values();
        Some(Pane {
            title: words::BRIDGE.text(),
            icon: "sketch-bridge",
            editing: false,
            boxes: vec![],
            switches: vec![],
            text: None,
            changed: None,
            choices: vec![],
            warning: None,
            note: None,
            list: None,
            groups: vec![self.group(0, &values), self.group(1, &values)],
            click: Some(match self.placing {
                Some(0) => words::PLACE_THE_START,
                Some(_) => words::PLACE_THE_END,
                None => words::SHAPE_IT,
            }),
            tab: Some(words::NEXT_CONTINUITY),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SketchModel;
    use crate::tools::SpaceCx;
    use crate::tools::test_support::ctx;
    use cad_protocol::sketch::{GeometryItem, SketchState, Space, SpacePlane, UnderlayItem};

    /// Looking down on the Top Plane: a point's x and y are where it is seen.
    fn top() -> Lens {
        let plane = SpacePlane {
            object: None,
            label: "Top Plane".into(),
            frame: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        };
        Lens::square_on(&plane)
    }

    /// Two edges of the model under a 3D sketch: one along X at the origin,
    /// one along Y further out and higher.
    fn underlay() -> Vec<UnderlayItem> {
        let item = |n: u32, start: Point3, end: Point3| UnderlayItem {
            source: ElementRef {
                object: "Body".into(),
                element: cad_core::ids::ElementName::new(cad_core::ids::ElementKind::Edge, n),
            },
            geometry: Geometry::Line {
                start: [start[0], start[1]],
                end: [end[0], end[1]],
            },
            in_plane: false,
            crosses: false,
            space: Some(SpaceShape::Line { start, end }),
        };
        vec![
            item(1, [-20.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
            item(2, [40.0, 30.0, 10.0], [40.0, 60.0, 10.0]),
        ]
    }

    fn model(under: &[UnderlayItem]) -> SketchModel {
        let mut state = SketchState {
            space: Some(Box::new(Space::default())),
            ..SketchState::default()
        };
        state.geometry = Vec::<GeometryItem>::new();
        let mut m = SketchModel::new(state);
        m.set_underlay(under.to_vec());
        m
    }

    #[test]
    fn two_clicks_on_edges_and_enter_keep_a_curve_held_to_both() {
        let under = underlay();
        let m = model(&under);
        let lens = top();
        let truth = m.state.clone();
        let sp = SpaceCx {
            lens: &lens,
            truth: &truth,
            underlay: &under,
            face: None,
        };
        let mut c = ctx(&m);
        c.space = Some(&sp);
        let mut t = BridgeTool::new();
        t.handle(ToolEvent::Click([-5.0, 0.0]), &c);
        assert!(t.option("meet", "Flow"));
        let out = t.handle(ToolEvent::Click([40.0, 45.0]), &c);
        assert!(out.commit.is_empty());
        assert!(out.preview.iter().any(|p| matches!(
            p,
            Preview::Handle {
                kind: HandleKind::Slide,
                ..
            }
        )));
        let out = t.handle(ToolEvent::Confirm, &c);
        assert_eq!(out.commit_name, "Bridge");
        // both edges linked, the curve, its control points, and four relations
        let kinds: Vec<ConstraintKind> = out
            .commit
            .iter()
            .filter_map(|op| match op {
                SketchOp::AddConstraint { kind, .. } => Some(*kind),
                _ => None,
            })
            .collect();
        assert_eq!(
            kinds,
            [
                ConstraintKind::PointOnCurve,
                ConstraintKind::Tangent,
                ConstraintKind::PointOnCurve,
                ConstraintKind::Flow
            ]
        );
        let linked = out
            .commit
            .iter()
            .filter(|op| matches!(op, SketchOp::AddExternal { .. }))
            .count();
        assert_eq!(linked, 2);
        let Some(SketchOp::AddSpace {
            shape: SpaceShape::BSpline { poles, degree, .. },
            ..
        }) = out
            .commit
            .iter()
            .find(|op| matches!(op, SketchOp::AddSpace { .. }))
        else {
            panic!("no curve: {:?}", out.commit);
        };
        // tangent and flow: four poles at its end, two at its start, a quintic
        assert_eq!(*degree, 5);
        assert!(
            (poles[0][0] + 5.0).abs() < 1e-6 && poles[0][1].abs() < 1e-6,
            "{poles:?}"
        );
        assert!((poles[5][1] - 45.0).abs() < 1e-6 && (poles[5][2] - 10.0).abs() < 1e-6);
        // leaving the first edge along it, toward what lies across
        assert!(poles[1][0] > poles[0][0] && poles[1][1].abs() < 1e-9);
        assert!(!t.busy(), "ready for another");
    }

    #[test]
    fn a_kept_bridge_shows_its_handles_while_its_relations_hold() {
        use cad_protocol::sketch::{Constraint, ConstraintId};
        let poles = vec![[0.0, 0.0], [5.0, 0.0], [20.0, 10.0], [30.0, 10.0]];
        let mut state = SketchState::default();
        state.geometry.push(GeometryItem {
            id: GeoId(0),
            geometry: Geometry::BSpline {
                poles: poles.clone(),
                weights: vec![],
                knots: vec![0.0, 1.0],
                multiplicities: vec![4, 4],
                degree: 3,
                periodic: false,
            },
            construction: false,
        });
        let rel = |id: u32, kind, pos| Constraint {
            id: ConstraintId(id),
            kind,
            first: GeoRef { geo: GeoId(0), pos },
            second: Some(GeoRef {
                geo: GeoId(-3),
                pos: PointPos::None,
            }),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        // the start on its edge and tangent; the end's tangent deleted, its
        // Point on Curve kept
        state.constraints = vec![
            rel(0, ConstraintKind::PointOnCurve, PointPos::Start),
            rel(1, ConstraintKind::Tangent, PointPos::Start),
            rel(2, ConstraintKind::PointOnCurve, PointPos::End),
        ];
        let m = SketchModel::new(state);
        let shown = held_handles(&m, &[SketchItem::Edge { geo: GeoId(0) }]);
        assert_eq!(
            shown,
            [
                Preview::Handle {
                    kind: HandleKind::Slide,
                    at: poles[0],
                    lit: false
                },
                Preview::Handle {
                    kind: HandleKind::Tension { from: poles[0] },
                    at: poles[1],
                    lit: false
                },
                Preview::Handle {
                    kind: HandleKind::Slide,
                    at: poles[3],
                    lit: false
                },
            ]
        );
        assert!(held_handles(&m, &[]).is_empty());
    }

    #[test]
    fn command_held_keeps_the_curve_alone() {
        let under = underlay();
        let m = model(&under);
        let lens = top();
        let truth = m.state.clone();
        let sp = SpaceCx {
            lens: &lens,
            truth: &truth,
            underlay: &under,
            face: None,
        };
        let mut c = ctx(&m);
        c.space = Some(&sp);
        let mut t = BridgeTool::new();
        t.handle(ToolEvent::Click([-5.0, 0.0]), &c);
        t.handle(ToolEvent::Click([40.0, 45.0]), &c);
        c.infer = false;
        let out = t.handle(ToolEvent::Finish, &c);
        assert!(!out.commit.iter().any(|op| matches!(
            op,
            SketchOp::AddConstraint { .. } | SketchOp::AddExternal { .. }
        )));
        assert!(
            out.commit
                .iter()
                .any(|op| matches!(op, SketchOp::AddSpace { .. }))
        );
    }

    #[test]
    fn a_diamond_slides_its_end_and_an_arrow_sets_its_tension() {
        let under = underlay();
        let m = model(&under);
        let lens = top();
        let truth = m.state.clone();
        let sp = SpaceCx {
            lens: &lens,
            truth: &truth,
            underlay: &under,
            face: None,
        };
        let mut c = ctx(&m);
        c.space = Some(&sp);
        let mut t = BridgeTool::new();
        t.handle(ToolEvent::Click([-5.0, 0.0]), &c);
        t.handle(ToolEvent::Click([40.0, 45.0]), &c);
        // press on the start's diamond, drag along the edge, let go
        t.handle(ToolEvent::Click([-5.0, 0.0]), &c);
        assert_eq!(t.grab, Some((0, Grip::Slide)));
        t.handle(ToolEvent::Move([-12.0, 3.0]), &c);
        t.handle(ToolEvent::Click([-12.0, 3.0]), &c);
        assert!(t.grab.is_none());
        let r = t.ends[0].as_ref().unwrap().read().unwrap();
        assert!((r.p[0] + 12.0).abs() < 1e-6 && r.p[1].abs() < 1e-9, "{r:?}");
        // the start's arrow, dragged out twice as far
        let s = t.shaped_now(&c).unwrap();
        let (e, tip) = (s.at[0], s.tips[0][0].unwrap());
        t.handle(ToolEvent::Click(tip), &c);
        assert_eq!(t.grab, Some((0, Grip::Tension(0))));
        let far = [e[0] + 2.0 * (tip[0] - e[0]), e[1] + 2.0 * (tip[1] - e[1])];
        t.handle(ToolEvent::Move(far), &c);
        t.handle(ToolEvent::Click(far), &c);
        assert!(
            (t.shaping[0].tension[0] - 2.0).abs() < 1e-6,
            "{}",
            t.shaping[0].tension[0]
        );
        // Tab by the end turns how it meets
        t.handle(ToolEvent::Move([39.0, 44.0]), &c);
        assert!(t.option("meet", "next"));
        assert_eq!(t.shaping[1].meet, Meet::Curvature);
    }
}
