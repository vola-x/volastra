//! A drawing laid out: from the drawing's data, the engine's projections
//! and the resolved references to one [`SheetDisplay`] per sheet, plus
//! where every view and annotation landed (for picking, snapping and the
//! panels). Pure: the same inputs give the same display list, for the
//! screen and for every export.

use crate::dims::{self, Pen};
use crate::display::{Exact, Fill, FillRule, Ink, Item, Owner, SheetDisplay, Stroke, Text};
use crate::format;
use crate::geom::{self, Bounds, P2, ViewXform};
use crate::hatch;
use crate::model::{
    AnchorAt, AnnId, AnnKind, Annotation, Beyond, Corner, DimKind, Dimension, Drawing, HiddenLines,
    Measure, ModelId, NoteAlign, Placement, Sheet, SheetId, TangentEdges, Tip, Tolerance, View,
    ViewId, ViewKind,
};
use crate::outline::Item as Node;
use crate::style::{self, role};
use crate::text::font;
use crate::vars::{self, Resolver, Scope, Value};
use cad_core::units::Quantity;
use cad_protocol::methods::drawing::{
    Curve2, EdgeClass, ElementGeometry, FlatBendLine, HoleCallout, ProjectResult, RefState,
    ViewFrame,
};
use cad_words::drawing::layout as words;
use std::collections::BTreeMap;
use std::f64::consts::TAU;

/// What the engine last said about a reference.
#[derive(Clone, Debug, PartialEq)]
pub struct RefInfo {
    pub state: RefState,
    pub geometry: Option<ElementGeometry>,
    /// What an ambiguous one may be now (the pieces it was split into), for
    /// Re-attach to offer.
    pub candidates: Vec<cad_core::ids::ElementName>,
    /// The body it is of, as a display state names one.
    pub body: Option<cad_core::ids::ObjectName>,
    /// The hole it is on, where a Hole feature made it.
    pub hole: Option<HoleCallout>,
}

/// Values the system scope gives text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct System {
    pub date: String,
    pub time: String,
    pub file_name: String,
}

pub struct Input<'a> {
    pub drawing: &'a Drawing,
    /// Each view's projection (section views: of the cut solid). Detail
    /// views use their parent's.
    pub projections: &'a dyn Projections,
    /// An assembly view's ghosts (Shift+H): its hidden components alone,
    /// drawn faint and dashed over it.
    pub ghosts: &'a BTreeMap<ViewId, ProjectResult>,
    pub refs: &'a BTreeMap<String, RefInfo>,
    pub system: System,
}

/// Where a view landed.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewInfo {
    pub sheet: SheetId,
    pub xform: ViewXform,
    pub frame: ViewFrame,
    /// Its drawn content (sheet millimetres); a small box round its origin
    /// while it has no projection yet.
    pub bounds: Bounds,
    pub ready: bool,
}

impl ViewInfo {
    /// A balloon in this view, its leader ending at `tip` (view frame) on
    /// `element` of `component`, its circle centred at `at` (sheet): outside
    /// what the view draws, held as far outside it.
    pub fn balloon(
        &self,
        component: cad_core::ids::ObjectName,
        element: Option<cad_core::ids::ElementName>,
        tip: P2,
        at: P2,
    ) -> crate::model::Balloon {
        crate::model::Balloon {
            component,
            element,
            tip,
            at: self.xform.to_view(at),
            beyond: self.beyond(at),
        }
    }

    /// How far outside it a balloon at `at` (sheet) is, to be kept there.
    pub fn beyond(&self, at: P2) -> Option<Beyond> {
        self.ready
            .then(|| Beyond::of_point(at, &self.bounds))
            .flatten()
    }

    /// Where a balloon in it shows (sheet).
    pub fn balloon_at(&self, b: &crate::model::Balloon) -> P2 {
        let at = self.xform.to_sheet(b.at);
        match b.beyond.filter(|_| self.ready) {
            Some(out) => out.place_point(at, &self.bounds),
            None => at,
        }
    }
}

/// Where an annotation landed and what it says.
#[derive(Clone, Debug, PartialEq)]
pub struct AnnInfo {
    pub sheet: SheetId,
    /// A dimension's kind as drawn: Smart's Auto and an angle's sector
    /// resolved from where the text is (the editor fixes them at placing).
    pub resolved: Option<DimKind>,
    /// A note's leaders as drawn: each tip and bend (sheet mm), for their
    /// handles.
    pub leaders: Vec<(P2, P2)>,
    pub bounds: Bounds,
    /// Some reference is lost or ambiguous: drawn from its last geometry.
    pub lost: bool,
    /// Lost only because the display state its view shows hides what it is
    /// on: there again in another state.
    pub state_hides: bool,
    /// A dimension's value in its units, as shown, and its text.
    pub value: Option<f64>,
    pub text: Option<String>,
    /// Where the text box is (for editing in place).
    pub text_box: Option<Bounds>,
    /// Where a dimension's text is centred, for a drag to snap to it.
    pub centre: Option<TextCentre>,
    /// An intersection's point (sheet mm), to pick and measure to.
    pub point: Option<P2>,
    /// A length's or a diameter's dimension line, arrow to arrow: a datum
    /// goes in line with it.
    pub ends: Option<[P2; 2]>,
}

impl AnnInfo {
    /// How far outside its view a dimension with its text at `t` (sheet) has
    /// its line, to be kept there ([`Beyond`]): a length's alone.
    pub fn beyond(&self, t: P2, view: &ViewInfo) -> Option<Beyond> {
        if !view.ready {
            return None;
        }
        Beyond::of(self.way()?, t, &view.bounds)
    }

    /// The way a length's dimension line runs.
    pub fn way(&self) -> Option<P2> {
        let (Some(DimKind::Linear { .. }), Some([a, b])) = (self.resolved, self.ends) else {
            return None;
        };
        (geom::dist(a, b) > 1e-9).then(|| geom::norm(geom::sub(b, a)))
    }
}

/// Where a dimension's text sits centred (sheet mm): a linear one midway
/// between its extension lines, an angle on the bisector of its arc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextCentre {
    /// The middle of the dimension line, the line's direction, and the
    /// point midway between what it measures (where the guide starts).
    Along { mid: P2, dir: P2, base: P2 },
    /// The arc's centre and the bisector's angle (radians, sheet axes).
    Bisector { vertex: P2, angle: f64 },
}

impl TextCentre {
    /// `t` moved along its line, or round its arc, to where `like` is.
    pub fn slid(&self, t: P2, like: P2) -> P2 {
        match *self {
            TextCentre::Along { dir, .. } => {
                geom::add(t, geom::mul(dir, geom::dot(geom::sub(like, t), dir)))
            }
            TextCentre::Bisector { vertex, .. } => {
                let v = geom::sub(like, vertex);
                geom::polar(vertex, geom::dist(t, vertex), v[1].atan2(v[0]))
            }
        }
    }

    /// `t` brought onto the centre if it is within `tol` of it: the new
    /// point and a guide to show (from, to).
    pub fn snap(&self, t: P2, tol: f64) -> Option<(P2, [P2; 2])> {
        match *self {
            TextCentre::Along { mid, dir, base } => {
                let off = geom::dot(geom::sub(t, mid), dir);
                (off.abs() <= tol).then(|| {
                    let at = geom::sub(t, geom::mul(dir, off));
                    // down the middle from what it measures to past the text
                    let away = geom::sub(at, base);
                    let l = geom::len(away);
                    let to = if l > 1e-9 {
                        geom::add(at, geom::mul(away, 4.0 / l))
                    } else {
                        at
                    };
                    (at, [base, to])
                })
            }
            TextCentre::Bisector { vertex, angle } => {
                let r = geom::dist(t, vertex);
                let v = geom::sub(t, vertex);
                let off = geom::wrap_pi(v[1].atan2(v[0]) - angle) * r;
                (r > 1e-9 && off.abs() <= tol).then(|| {
                    let at = geom::polar(vertex, r, angle);
                    (at, [vertex, at])
                })
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub sheets: Vec<SheetDisplay>,
    pub views: BTreeMap<ViewId, ViewInfo>,
    pub annotations: BTreeMap<AnnId, AnnInfo>,
    /// Text that could not be filled in, and why.
    pub problems: Vec<(Owner, String)>,
}

impl Layout {
    pub fn sheet(&self, id: SheetId) -> Option<&SheetDisplay> {
        self.sheets.iter().find(|s| s.sheet == id)
    }
}

/// The chord tolerance for curves on paper, millimetres.
const PAPER_TOL: f64 = 0.01;

/// From one line of a title block's value to the next, in capitals' heights.
const FIELD_LINES: f64 = 1.6;

/// A title block's value in its cell's `room` (width, height), at `size` or
/// as much smaller as it must be: on one line, or on up to four where that
/// leaves it clearly larger (eight materials on one line
/// were 0.7 mm tall). Its lines, never none, and their size.
fn fitted(text: &str, size: f64, room: P2) -> (Vec<String>, f64) {
    let f = font();
    let one = f.width(text, size);
    let mut best = (vec![text.to_owned()], size);
    if one <= room[0] || one <= 0.0 {
        return best;
    }
    best.1 = size * room[0] / one;
    let words: Vec<&str> = text.split_whitespace().collect();
    // the words in lines no wider than `most`
    let filled = |most: f64| {
        let mut lines: Vec<String> = Vec::new();
        for w in &words {
            match lines.last_mut() {
                Some(l) if f.width(&format!("{l} {w}"), size) <= most => {
                    l.push(' ');
                    l.push_str(w);
                }
                _ => lines.push((*w).to_owned()),
            }
        }
        lines
    };
    for n in 2..=words.len().min(4) {
        // the narrowest `n` lines can be, to a hundredth of a line
        let mut most = one / n as f64;
        while filled(most).len() > n {
            most += one / 100.0;
        }
        let lines = filled(most);
        let widest = lines.iter().map(|l| f.width(l, size)).fold(0.0, f64::max);
        let tall = f.cap_height(size) * (1.0 + (lines.len() - 1) as f64 * FIELD_LINES);
        let fits = size * (room[0] / widest).min(room[1] / tall).min(1.0);
        if fits > best.1 * 1.1 {
            best = (lines, fits);
        }
    }
    best
}

/// A view's placement on its sheet.
pub fn view_xform(d: &Drawing, v: &View) -> ViewXform {
    let s = d.view_scale(v.id).value();
    let turn = view_turn(d, v).to_radians();
    match &v.kind {
        ViewKind::Detail { center, .. } => detail_xform(v.at, *center, s, turn),
        _ => ViewXform {
            origin: v.at,
            scale: s,
            turn,
        },
    }
}

/// How far a view is turned on the sheet, degrees: its own turn, and a
/// detail's added to the view it enlarges, so it reads as that view does.
pub fn view_turn(d: &Drawing, v: &View) -> f64 {
    let mut turn = v.turn;
    let mut at = v;
    // a detail of a detail, to any depth, as far as there are views
    for _ in 0..d.views.len() {
        let ViewKind::Detail { parent, .. } = at.kind else {
            break;
        };
        let Some(p) = d.view(parent) else { break };
        turn += p.turn;
        at = p;
    }
    turn
}

/// Whether `w` is a detail of `v`, or of a detail of it, to any depth.
fn enlarges(d: &Drawing, w: &View, v: ViewId) -> bool {
    let mut at = w;
    for _ in 0..d.views.len() {
        let ViewKind::Detail { parent, .. } = at.kind else {
            return false;
        };
        if parent == v {
            return true;
        }
        let Some(p) = d.view(parent) else {
            return false;
        };
        at = p;
    }
    false
}

/// A detail's place: the middle of what it enlarges (`center`, in its
/// parent's frame) at `at`, turned `turn` radians.
pub fn detail_xform(at: P2, center: P2, scale: f64, turn: f64) -> ViewXform {
    let c = ViewXform {
        origin: [0.0, 0.0],
        scale,
        turn,
    }
    .to_sheet(center);
    ViewXform {
        origin: [at[0] - c[0], at[1] - c[1]],
        scale,
        turn,
    }
}

/// Turns view `v` to `turn` degrees counter-clockwise, about `centre` on
/// the sheet (the middle of what it draws) where given, so what it draws
/// stays where it was, turned; else about its own place, the model's
/// origin.
pub fn turn_view(d: &mut Drawing, v: ViewId, turn: f64, centre: Option<P2>) {
    let Some(old) = d.view(v).map(|x| view_xform(d, x)) else {
        return;
    };
    let was = d.view(v).map_or(0.0, |x| x.turn);
    let turn = turn.rem_euclid(360.0);
    if let Some(view) = d.view_mut(v) {
        view.turn = turn;
    }
    // a quarter turn more or less: its Horizontal dimensions run down the
    // sheet and its Vertical ones across, so they keep measuring what they
    // did, turned with it, on the side of it they were on
    let quarters = (turn - was) / 90.0;
    let whole = quarters.round();
    if (quarters - whole).abs() < 1e-9 && whole != 0.0 {
        let whole = (whole as i64).rem_euclid(4);
        // the view's, and its details', which turn with it (`view_turn`)
        let turned: Vec<ViewId> = d
            .views
            .iter()
            .filter(|w| w.id == v || enlarges(d, w, v))
            .map(|w| w.id)
            .collect();
        for a in &mut d.annotations {
            if !matches!(a.placement, Placement::View(x) if turned.contains(&x)) {
                continue;
            }
            let beyond = match &mut a.kind {
                AnnKind::Dimension(dim) => &mut dim.beyond,
                AnnKind::Balloon(b) => &mut b.beyond,
                _ => continue,
            };
            if let Some(b) = beyond {
                b.side = (0..whole).fold(b.side, |s, _| s.turned());
            }
            let AnnKind::Dimension(dim) = &mut a.kind else {
                continue;
            };
            if whole % 2 != 0
                && let DimKind::Linear { measure } = &mut dim.kind
            {
                *measure = match *measure {
                    Measure::Horizontal => Measure::Vertical,
                    Measure::Vertical => Measure::Horizontal,
                    m => m,
                };
            }
        }
    }
    let Some(c) = centre else { return };
    let Some(new) = d.view(v).map(|x| view_xform(d, x)) else {
        return;
    };
    let moved = geom::sub(c, new.to_sheet(old.to_view(c)));
    if let Some(view) = d.view_mut(v) {
        view.at = geom::add(view.at, moved);
    }
}

/// Each view's projection, by view: a map of them, or a look into where
/// the app keeps them, so that a pick on a pointer move or a layout copies
/// none (each a view's every line).
pub trait Projections {
    fn projection(&self, view: ViewId) -> Option<&ProjectResult>;
}

impl Projections for BTreeMap<ViewId, ProjectResult> {
    fn projection(&self, view: ViewId) -> Option<&ProjectResult> {
        self.get(&view)
    }
}

/// The projection a view draws from: its own, or a detail's parent's.
pub fn source_projection<'a>(
    d: &Drawing,
    projections: &'a dyn Projections,
    v: &View,
) -> Option<&'a ProjectResult> {
    let mut id = v.id;
    for _ in 0..32 {
        let view = d.view(id)?;
        match view.kind {
            ViewKind::Detail { parent, .. } => id = parent,
            _ => return projections.projection(id),
        }
    }
    None
}

/// An annotation point in its owner's frame, on the sheet.
pub fn to_sheet(d: &Drawing, placement: Placement, p: P2) -> P2 {
    match placement {
        Placement::Sheet(_) => p,
        Placement::View(v) => d.view(v).map(|v| view_xform(d, v).to_sheet(p)).unwrap_or(p),
    }
}

/// A sheet point in an owner's frame.
pub fn from_sheet(d: &Drawing, placement: Placement, s: P2) -> P2 {
    match placement {
        Placement::Sheet(_) => s,
        Placement::View(v) => d.view(v).map(|v| view_xform(d, v).to_view(s)).unwrap_or(s),
    }
}

/// A straight piece: its two ends.
type Segment = (P2, P2);

/// Model geometry seen in a view, in its frame (model millimetres, y up).
#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
    Point(P2),
    Line(P2, P2),
    Circle { center: P2, radius: f64 },
}

/// What an anchor's geometry is in a view, and the 3D geometry behind it.
pub fn seen(
    frame: &ViewFrame,
    g: &ElementGeometry,
    at: AnchorAt,
) -> Option<(Seen, ElementGeometry)> {
    let m = |p: [f64; 3]| frame.map(p);
    let s = match (g, at) {
        (ElementGeometry::Point { at }, _) => Seen::Point(m(*at)),
        (ElementGeometry::Line { start, .. }, AnchorAt::Start) => Seen::Point(m(*start)),
        (ElementGeometry::Line { end, .. }, AnchorAt::End) => Seen::Point(m(*end)),
        (ElementGeometry::Line { start, end }, _) => Seen::Line(m(*start), m(*end)),
        (ElementGeometry::Circle { center, .. }, AnchorAt::Centre) => Seen::Point(m(*center)),
        // seen edge-on: the line its outline draws
        (
            ElementGeometry::Circle {
                center,
                axis,
                radius,
                start,
                end,
            },
            AnchorAt::Whole,
        ) if crate::model::v3::dot(crate::model::v3::norm(*axis), frame.toward_viewer).abs()
            < 1e-6 =>
        {
            let (a, b) = edge_on(frame, *center, *axis, *radius, *start, *end)?;
            Seen::Line(a, b)
        }
        (ElementGeometry::Circle { center, radius, .. }, AnchorAt::Quadrant(k)) => Seen::Point(
            geom::add(m(*center), geom::mul(AnchorAt::quadrant_dir(k), *radius)),
        ),
        (ElementGeometry::Circle { start: Some(p), .. }, AnchorAt::Start) => Seen::Point(m(*p)),
        (ElementGeometry::Circle { end: Some(p), .. }, AnchorAt::End) => Seen::Point(m(*p)),
        (ElementGeometry::Circle { center, radius, .. }, _) => Seen::Circle {
            center: m(*center),
            radius: *radius,
        },
        (ElementGeometry::Curve { points }, AnchorAt::End) => Seen::Point(m(*points.last()?)),
        (ElementGeometry::Curve { points }, _) => Seen::Point(m(*points.first()?)),
        (ElementGeometry::Plane { origin, normal }, _) => {
            // A plane seen edge-on is a line; otherwise its origin.
            let n2 = frame.map(*normal);
            if crate::model::v3::dot(*normal, frame.toward_viewer).abs() < 1e-6 {
                let o = m(*origin);
                let along = geom::perp(geom::norm(n2));
                Seen::Line(geom::sub(o, along), geom::add(o, along))
            } else {
                Seen::Point(m(*origin))
            }
        }
        (ElementGeometry::Cylinder { origin, radius, .. }, AnchorAt::Centre) => {
            let _ = radius;
            Seen::Point(m(*origin))
        }
        (ElementGeometry::Cylinder { origin, radius, .. }, _) => Seen::Circle {
            center: m(*origin),
            radius: *radius,
        },
        (ElementGeometry::Surface { center }, _) => Seen::Point(m(*center)),
    };
    Some((s, g.clone()))
}

/// Points' farthest right, up, left and down in their view, in the order
/// of `AnchorAt::quadrant_dir`.
pub fn extremes_of(points: &[P2]) -> [P2; 4] {
    [0u8, 1, 2, 3].map(|k| {
        let dir = AnchorAt::quadrant_dir(k);
        points
            .iter()
            .copied()
            .max_by(|a, b| geom::dot(*a, dir).total_cmp(&geom::dot(*b, dir)))
            .unwrap_or_default()
    })
}

/// A run of a curved face's outline in a view.
#[derive(Debug, Clone)]
pub struct OutlineRun {
    /// Of an assembly: the component whose face it is.
    pub component: Option<cad_core::ids::ObjectName>,
    /// In the view frame, in order along it.
    pub points: Vec<P2>,
    /// Which of the projection's curves it is made of.
    pub pieces: Vec<usize>,
}

impl OutlineRun {
    /// Its farthest points right, up, left and down.
    pub fn extremes(&self) -> [P2; 4] {
        extremes_of(&self.points)
    }
}

/// A curved face's outline in a view, the one reading of it the layout,
/// the click pick and scripts share: every silhouette
/// piece of `element` but a straight line (a straight outline is a line of
/// its own: `silhouette`), seen or hidden, flattened to `tol`, and joined
/// where one ends at another's end, within a thousandth of a millimetre:
/// hidden-line removal cuts an outline where it passes behind something.
/// Never across components: two uses of a part each have their own.
pub fn outline_runs(
    curves: &[cad_protocol::methods::drawing::ProjectedCurve],
    element: &cad_core::ids::ElementName,
    tol: f64,
) -> Vec<OutlineRun> {
    outline_runs_of(curves, element, None, tol)
}

/// [`outline_runs`] of one component's face only (`Some(None)`: a part's
/// view's): in a view of an assembly the face's name is every use's of its
/// part, so joining all of them for one pointer move is wasted.
pub fn outline_runs_of(
    curves: &[cad_protocol::methods::drawing::ProjectedCurve],
    element: &cad_core::ids::ElementName,
    only: Option<&Option<cad_core::ids::ObjectName>>,
    tol: f64,
) -> Vec<OutlineRun> {
    const TOUCH: f64 = 1e-3;
    // a model's runs: each run's points and the view it is in
    type Group = (Option<cad_core::ids::ObjectName>, Vec<(Vec<P2>, usize)>);
    let mut groups: Vec<Group> = vec![];
    for (i, c) in curves.iter().enumerate() {
        if c.class != EdgeClass::Silhouette
            || c.source.as_ref() != Some(element)
            || matches!(c.curve, Curve2::Line { .. })
            || only.is_some_and(|o| *o != c.component)
        {
            continue;
        }
        let points = geom::flatten(&c.curve, tol);
        if points.len() < 2 {
            continue;
        }
        match groups.iter_mut().find(|g| g.0 == c.component) {
            Some(g) => g.1.push((points, i)),
            None => groups.push((c.component.clone(), vec![(points, i)])),
        }
    }
    let mut out = vec![];
    for (component, mut left) in groups {
        left.reverse();
        while let Some((mut points, first)) = left.pop() {
            let mut pieces = vec![first];
            loop {
                let (head, tail) = (points[0], points[points.len() - 1]);
                let ends = |p: &[P2]| (p[0], p[p.len() - 1]);
                let Some(i) = left.iter().position(|(p, _)| {
                    let (a, b) = ends(p);
                    [(a, tail), (b, tail), (a, head), (b, head)]
                        .iter()
                        .any(|(x, y)| geom::dist(*x, *y) < TOUCH)
                }) else {
                    break;
                };
                let (mut p, k) = left.remove(i);
                pieces.push(k);
                let (a, b) = ends(&p);
                if geom::dist(a, tail) < TOUCH {
                    points.extend(p.into_iter().skip(1));
                } else if geom::dist(b, tail) < TOUCH {
                    p.reverse();
                    points.extend(p.into_iter().skip(1));
                } else {
                    if geom::dist(a, head) < TOUCH {
                        p.reverse();
                    }
                    p.pop();
                    p.extend(points);
                    points = p;
                }
            }
            out.push(OutlineRun {
                component: component.clone(),
                points,
                pieces,
            });
        }
    }
    out
}

/// A circle or arc seen edge-on, as the view draws it: the line between
/// its outermost points along the view (the diameter's ends for a whole
/// circle; for an arc, of its ends and the extremes it passes).
fn edge_on(
    frame: &ViewFrame,
    center: [f64; 3],
    axis: [f64; 3],
    radius: f64,
    start: Option<[f64; 3]>,
    end: Option<[f64; 3]>,
) -> Option<(P2, P2)> {
    use crate::model::v3;
    let axis = v3::norm(axis);
    let w = v3::norm(v3::cross(axis, frame.toward_viewer));
    let at = |d: [f64; 3]| v3::add(center, v3::mul(d, radius));
    let mut points = vec![at(w), at(v3::mul(w, -1.0))];
    if let (Some(s), Some(e)) = (start, end) {
        // the arc: its ends, and the extremes only where it reaches them
        let u = v3::norm(v3sub(s, center));
        let v = v3::cross(axis, u);
        let angle = |d: [f64; 3]| {
            let a = v3::dot(d, v).atan2(v3::dot(d, u));
            if a < 0.0 {
                a + std::f64::consts::TAU
            } else {
                a
            }
        };
        let sweep = angle(v3sub(e, center));
        points.retain(|p| angle(v3sub(*p, center)) <= sweep + 1e-9);
        points.extend([s, e]);
    }
    let dir = frame.map(w);
    let along = |p: &[f64; 3]| geom::dot(frame.map(*p), dir);
    let lo = points.iter().min_by(|a, b| along(a).total_cmp(&along(b)))?;
    let hi = points.iter().max_by(|a, b| along(a).total_cmp(&along(b)))?;
    Some((frame.map(*lo), frame.map(*hi)))
}

impl Seen {
    /// The point a linear dimension measures to: a vertex, a centre, or
    /// the nearer end of a line.
    pub fn point_near(&self, toward: P2) -> P2 {
        match self {
            Seen::Point(p) => *p,
            Seen::Line(a, b) => {
                if geom::dist(*a, toward) < geom::dist(*b, toward) {
                    *a
                } else {
                    *b
                }
            }
            Seen::Circle { center, .. } => *center,
        }
    }

    /// The point of the geometry itself nearest `p` (on a line, on a
    /// circle): where a leader's tip stays.
    pub fn closest_to(&self, p: P2) -> P2 {
        match self {
            Seen::Point(q) => *q,
            Seen::Line(a, b) => geom::closest_on_segment(p, *a, *b).0,
            Seen::Circle { center, radius } => {
                let d = geom::sub(p, *center);
                if geom::len(d) < 1e-12 {
                    geom::add(*center, [*radius, 0.0])
                } else {
                    geom::add(*center, geom::mul(geom::norm(d), *radius))
                }
            }
        }
    }
}

/// What a dimension measures, in model millimetres (or radians), and the
/// sheet geometry to draw it from.
#[derive(Clone, Debug, PartialEq)]
pub enum Measured {
    Linear {
        s1: P2,
        s2: P2,
        dir: P2,
        value: f64,
        /// What it measured (Auto resolved from where the text is).
        measure: Measure,
    },
    Radial {
        center: P2,
        radius: f64,
        value: f64,
        /// An arc's extent on the sheet (start, sweep): arrows stay on it.
        span: Option<(f64, f64)>,
    },
    Angle {
        l1: [P2; 2],
        l2: [P2; 2],
        value: f64,
    },
}

fn v3sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn v3len(a: [f64; 3]) -> f64 {
    crate::model::v3::dot(a, a).sqrt()
}

/// The 3D point an anchor stands for (for true lengths).
fn point3(
    g: &ElementGeometry,
    at: AnchorAt,
    toward: Option<[f64; 3]>,
    frame: &ViewFrame,
) -> Option<[f64; 3]> {
    match (g, at) {
        (ElementGeometry::Circle { center, radius, .. }, AnchorAt::Quadrant(k)) => {
            let d = AnchorAt::quadrant_dir(k);
            let dir = crate::model::v3::add(
                crate::model::v3::mul(frame.right, d[0]),
                crate::model::v3::mul(frame.up(), d[1]),
            );
            Some(crate::model::v3::add(
                *center,
                crate::model::v3::mul(dir, *radius),
            ))
        }
        (ElementGeometry::Point { at }, _) => Some(*at),
        (ElementGeometry::Line { start, .. }, AnchorAt::Start) => Some(*start),
        (ElementGeometry::Line { end, .. }, AnchorAt::End) => Some(*end),
        (ElementGeometry::Line { start, end }, _) => Some(match toward {
            Some(t) if v3len(v3sub(*end, t)) < v3len(v3sub(*start, t)) => *end,
            _ => *start,
        }),
        (ElementGeometry::Circle { center, .. }, AnchorAt::Centre | AnchorAt::Whole) => {
            Some(*center)
        }
        (ElementGeometry::Circle { start: Some(p), .. }, AnchorAt::Start) => Some(*p),
        (ElementGeometry::Circle { end: Some(p), .. }, AnchorAt::End) => Some(*p),
        (ElementGeometry::Circle { center, .. }, _) => Some(*center),
        (ElementGeometry::Curve { points }, AnchorAt::End) => points.last().copied(),
        (ElementGeometry::Curve { points }, _) => points.first().copied(),
        (ElementGeometry::Plane { origin, .. }, _)
        | (ElementGeometry::Cylinder { origin, .. }, _) => Some(*origin),
        (ElementGeometry::Surface { center }, _) => Some(*center),
    }
}

/// Measures a dimension from its anchors' geometry, as the view `xform`
/// shows it. `text_at` is where its text is (sheet), which decides an
/// automatic linear measure.
pub fn measure(
    frame: &ViewFrame,
    xform: &ViewXform,
    kind: DimKind,
    anchors: &[(ElementGeometry, AnchorAt)],
    text_at: P2,
) -> Option<Measured> {
    let seen_all: Vec<Seen> = anchors
        .iter()
        .filter_map(|(g, at)| seen(frame, g, *at).map(|s| s.0))
        .collect();
    if seen_all.len() != anchors.len() || anchors.is_empty() {
        return None;
    }
    let sh = |p: P2| xform.to_sheet(p);
    match kind {
        DimKind::Radius | DimKind::Diameter => {
            let (center, r3) = match (&seen_all[0], &anchors[0].0) {
                (Seen::Circle { center, radius }, _) => (*center, *radius),
                _ => return None,
            };
            let value = if kind == DimKind::Diameter {
                2.0 * r3
            } else {
                r3
            };
            Some(Measured::Radial {
                center: sh(center),
                radius: r3 * xform.scale,
                value,
                span: arc_span(frame, &anchors[0].0, center, xform),
            })
        }
        DimKind::Angle { .. } => {
            let (Seen::Line(a1, b1), Some(Seen::Line(a2, b2))) = (&seen_all[0], seen_all.get(1))
            else {
                return None;
            };
            let l1 = [sh(*a1), sh(*b1)];
            let l2 = [sh(*a2), sh(*b2)];
            // The angle between the edges (as drawn, the layout having
            // pressed them into the view's plane, but in a pictorial view:
            // `Drawing::pictorial`), folded the way the drawn sector is.
            let dir3 = |g: &ElementGeometry, a: P2, b: P2| match g {
                ElementGeometry::Line { start, end } => crate::model::v3::norm(v3sub(*end, *start)),
                // a round edge or a plane seen edge-on: the line it draws
                _ => {
                    let d = geom::norm(geom::sub(b, a));
                    crate::model::v3::add(
                        crate::model::v3::mul(frame.right, d[0]),
                        crate::model::v3::mul(frame.up(), d[1]),
                    )
                }
            };
            let d1 = dir3(&anchors[0].0, *a1, *b1);
            let d2 = dir3(&anchors[1].0, *a2, *b2);
            let acute = crate::model::v3::dot(d1, d2).abs().clamp(0.0, 1.0).acos();
            Some(Measured::Angle {
                l1,
                l2,
                value: acute,
            })
        }
        DimKind::Linear { measure } => {
            let t = xform.to_view(text_at);
            // One line: its length. Two lines that run parallel: the
            // distance between them. A point and a line: to the foot of the
            // perpendicular. Otherwise point to point.
            let (s1, s2, p1, p2) = match (&seen_all[..], anchors) {
                ([Seen::Line(a, b)], [(g, _)]) => {
                    let (pa, pb) = match g {
                        ElementGeometry::Line { start, end } => (*start, *end),
                        // a curve seen as a line (a circle edge-on): the
                        // line's ends, in the view's plane, are what it
                        // spans across and along the view
                        _ => {
                            let lift = |q: P2| {
                                crate::model::v3::add(
                                    crate::model::v3::mul(frame.right, q[0]),
                                    crate::model::v3::mul(frame.up(), q[1]),
                                )
                            };
                            (lift(*a), lift(*b))
                        }
                    };
                    (sh(*a), sh(*b), pa, pb)
                }
                ([Seen::Line(a1, b1), Seen::Line(a2, b2)], [_, _])
                    if geom::cross(
                        geom::norm(geom::sub(*b1, *a1)),
                        geom::norm(geom::sub(*b2, *a2)),
                    )
                    .abs()
                        < dims::PARALLEL_SIN =>
                {
                    // Feet at the text's level, kept on each edge so an extension
                    // line always starts from one.
                    let u = geom::norm(geom::sub(*b1, *a1));
                    let n = geom::perp(u);
                    let foot = |a: P2, b: P2| {
                        let (lo, hi) = (
                            geom::dot(a, u).min(geom::dot(b, u)),
                            geom::dot(a, u).max(geom::dot(b, u)),
                        );
                        // not `clamp`, which panics on a NaN from an edge
                        // of no length
                        let k = geom::dot(t, u).max(lo).min(hi);
                        geom::add(a, geom::mul(u, k - geom::dot(a, u)))
                    };
                    let (q1, q2) = (foot(*a1, *b1), foot(*a2, *b2));
                    // The gap as the view shows it: two edges parallel on
                    // paper but at different depths (the round end's
                    // outline and the far end's front edge) are as far
                    // apart as drawn, not as far as in space.
                    let gap = geom::dot(geom::sub(*a2, *a1), n).abs();
                    return Some(Measured::Linear {
                        s1: sh(q1),
                        s2: sh(q2),
                        dir: geom::norm(xform.dir_to_sheet(n)),
                        value: gap,
                        measure: Measure::Aligned,
                    });
                }
                ([Seen::Point(p), Seen::Line(a, b)], _)
                | ([Seen::Line(a, b), Seen::Point(p)], _)
                    if !matches!(measure, Measure::Horizontal | Measure::Vertical) =>
                {
                    // to the foot of the perpendicular on the line (or its
                    // extension), as drawn
                    let u = geom::norm(geom::sub(*b, *a));
                    let f = geom::add(*a, geom::mul(u, geom::dot(geom::sub(*p, *a), u)));
                    let d = geom::dist(*p, f);
                    if d < 1e-9 {
                        return None;
                    }
                    let dir = geom::norm(xform.dir_to_sheet(geom::sub(*p, f)));
                    // the line's extension from where the line comes nearest
                    // the text's level, kept on the line: never drawn along
                    // it, nor from a foot past its end
                    let (lo, hi) = (
                        geom::dot(*a, u).min(geom::dot(*b, u)),
                        geom::dot(*a, u).max(geom::dot(*b, u)),
                    );
                    // not `clamp`, which panics on a NaN
                    let k = geom::dot(t, u).max(lo).min(hi);
                    let f = geom::add(*a, geom::mul(u, k - geom::dot(*a, u)));
                    let (s1, s2) = if matches!(seen_all[0], Seen::Point(_)) {
                        (sh(*p), sh(f))
                    } else {
                        (sh(f), sh(*p))
                    };
                    let dir = if matches!(seen_all[0], Seen::Point(_)) {
                        geom::mul(dir, -1.0)
                    } else {
                        dir
                    };
                    return Some(Measured::Linear {
                        s1,
                        s2,
                        dir,
                        value: d,
                        measure: Measure::Aligned,
                    });
                }
                (seen2, anchors2) if seen2.len() == 2 => {
                    let a = seen2[0].point_near(t);
                    let b = seen2[1].point_near(a);
                    let a = seen2[0].point_near(b);
                    let pa = point3(&anchors2[0].0, anchors2[0].1, None, frame)?;
                    let pb = point3(&anchors2[1].0, anchors2[1].1, None, frame)?;
                    (sh(a), sh(b), pa, pb)
                }
                _ => return None,
            };
            let m = match measure {
                Measure::Auto => dims::auto_measure(s1, s2, text_at),
                m => m,
            };
            let d3 = v3sub(p2, p1);
            // across and down the sheet, in the model: the view's right and
            // up where it is not turned
            let on_sheet = |d: P2| {
                let v = xform.to_view(geom::add(xform.origin, d));
                let v = geom::norm(v);
                crate::model::v3::add(
                    crate::model::v3::mul(frame.right, v[0]),
                    crate::model::v3::mul(frame.up(), v[1]),
                )
            };
            let (dir, value) = match m {
                Measure::Horizontal => (
                    [1.0, 0.0],
                    crate::model::v3::dot(d3, on_sheet([1.0, 0.0])).abs(),
                ),
                Measure::Vertical => (
                    [0.0, 1.0],
                    crate::model::v3::dot(d3, on_sheet([0.0, 1.0])).abs(),
                ),
                _ => (geom::norm(geom::sub(s2, s1)), v3len(d3)),
            };
            Some(Measured::Linear {
                s1,
                s2,
                dir,
                value,
                measure: m,
            })
        }
    }
}

/// `m`, drawn between parts an exploded view has apart, reading what it does
/// where they are assembled: the same way measured, whatever
/// way the text's place would have chosen there.
fn read_as(
    m: &mut Measured,
    frame: &ViewFrame,
    xform: &ViewXform,
    kind: DimKind,
    assembled: &[(ElementGeometry, AnchorAt)],
    text_at: P2,
) {
    if let Measured::Linear {
        value,
        measure: way,
        ..
    } = m
    {
        let kind = match kind {
            DimKind::Linear {
                measure: Measure::Auto,
            } => DimKind::Linear { measure: *way },
            k => k,
        };
        // nothing between them: they meet, assembled
        *value = match measure(frame, xform, kind, assembled, text_at) {
            Some(Measured::Linear { value, .. }) => value,
            _ => 0.0,
        };
    }
}

/// The straight lines a view draws, on the sheet: its visible edges, and
/// its hidden ones where it shows them.
fn drawn_lines(p: &ProjectResult, v: &View, x: &ViewXform) -> Vec<(P2, P2)> {
    p.curves
        .iter()
        .filter(|c| c.class != EdgeClass::Trail)
        .filter(|c| c.visible || v.hidden_lines == HiddenLines::Visible)
        .filter(|c| !(c.class == EdgeClass::Tangent && v.tangent == TangentEdges::Removed))
        .filter_map(|c| match c.curve {
            Curve2::Line { start, end } => Some((x.to_sheet(start), x.to_sheet(end))),
            _ => None,
        })
        .collect()
}

/// `p` carried toward `q` along each of `lines` through it that runs the
/// way from `p` to `q`, to that line's point nearest `q`, never past it:
/// where an extension line from `p` to `q` stops lying on the view's lines
/// (as the sketcher's `slide_along_lines`). Lines end to end
/// are followed on.
fn off_lines(mut p: P2, q: P2, lines: &[(P2, P2)]) -> P2 {
    if geom::dist(p, q) < 1e-9 {
        return p;
    }
    let dir = geom::norm(geom::sub(q, p));
    // sheet millimetres: far under a pen's width
    let eps = 1e-6;
    // each step moves `p` on to a line's end, so a chain of n lines takes n
    for _ in 0..lines.len().min(32) {
        let mut moved = false;
        for &(a, b) in lines {
            if geom::dist(a, b) < 1e-9 {
                continue;
            }
            let along = geom::norm(geom::sub(b, a));
            // the way the extension line runs, and through `p`
            if geom::cross(along, dir).abs() > 1e-6 || geom::dist_to_segment(p, a, b) > eps {
                continue;
            }
            let (to, _) = geom::closest_on_segment(q, a, b);
            if geom::dot(geom::sub(to, p), dir) > eps {
                p = to;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    p
}

/// Geometry pressed into the view's plane (its depth taken away).
fn flatten(g: &mut ElementGeometry, frame: &ViewFrame) {
    let n = frame.toward_viewer;
    let flat = |p: &mut [f64; 3]| {
        let k = crate::model::v3::dot(*p, n);
        *p = v3sub(*p, crate::model::v3::mul(n, k));
    };
    match g {
        ElementGeometry::Point { at } => flat(at),
        ElementGeometry::Line { start, end } => {
            flat(start);
            flat(end);
        }
        ElementGeometry::Circle {
            center, start, end, ..
        } => {
            flat(center);
            if let Some(s) = start {
                flat(s);
            }
            if let Some(e) = end {
                flat(e);
            }
        }
        ElementGeometry::Curve { points } => points.iter_mut().for_each(flat),
        _ => {}
    }
}

/// An arc's extent as the sheet shows it (start angle, counter-clockwise
/// sweep in the sheet's angle sense), from its end points and axis; none
/// for a whole circle. `center` is the circle's centre in the view frame.
fn arc_span(
    frame: &ViewFrame,
    g: &ElementGeometry,
    center: P2,
    xform: &ViewXform,
) -> Option<(f64, f64)> {
    let ElementGeometry::Circle {
        axis,
        start: Some(a),
        end: Some(b),
        ..
    } = g
    else {
        return None;
    };
    let (pa, pb) = (frame.map(*a), frame.map(*b));
    let ang = |p: P2| (p[1] - center[1]).atan2(p[0] - center[0]);
    let (ta, tb) = (ang(pa), ang(pb));
    if geom::dist(pa, pb) < 1e-9 {
        return None;
    }
    // counter-clockwise about its axis; seen from the other side it turns
    // the other way. The sheet's y runs down: angles change sign, after
    // the view's turn.
    let ccw = crate::model::v3::dot(*axis, frame.toward_viewer) >= 0.0;
    let (s, e) = if ccw { (ta, tb) } else { (tb, ta) };
    Some((xform.angle_to_sheet(e), geom::sweep(s, e)))
}

/// The drawing's scopes for text on a sheet: system, the model the sheet
/// shows, the drawing, the sheet (with its format's fields).
pub fn sheet_resolver(d: &Drawing, sheet: &Sheet, system: &System) -> Resolver {
    let mut sys = Scope::new(words::SYSTEM.text());
    sys.text("date", &system.date, words::TODAY_YYYY_MM_DD.text())
        .text("time", &system.time, words::NOW_HH_MM.text())
        .text(
            "file_name",
            &system.file_name,
            words::THE_DRAWINGS_FILE_NAME.text(),
        );
    let model = d
        .views_on(sheet.id)
        .next()
        .map(|v| v.model)
        .or_else(|| d.models.first().map(|m| m.id));
    let mut r = Resolver::new(d.settings.precision).with(sheet_scope(d, sheet));
    r.scopes.push(drawing_scope(d, Some(sheet.id)));
    r.scopes.push(match model {
        Some(m) => model_scope(d, m),
        None => no_model_scope(),
    });
    r.scopes.push(sys);
    r
}

/// A drawing with no part yet (a blank New Drawing): the part's names are
/// blank in its title block, not problems.
fn no_model_scope() -> Scope {
    let mut s = Scope::new(words::MODEL.text());
    for k in ["title", "model_name"] {
        s.text(k, "", words::THE_PARTS_NAME_NO_PART_YET.text());
    }
    for k in ["part_number", "material", "mass", "description"] {
        s.text(k, "", words::PART_PROPERTY_NO_PART_YET.text());
    }
    s
}

/// The drawing's own names; `sheet`: on that sheet, whose template says what
/// REV reads while the drawing is a draft.
pub fn drawing_scope(d: &Drawing, sheet: Option<SheetId>) -> Scope {
    let mut s = Scope::new(words::DRAWING.text());
    // (the word is read from the sheet's template only where it is said)
    let word = d.revisions.draft().then(|| d.draft_word(sheet));
    s.text(
        "units",
        d.settings.units.suffix(),
        words::THE_DRAWINGS_UNITS.text(),
    )
    .text(
        "projection",
        d.settings.projection.label(),
        words::PROJECTION_ANGLE.text(),
    )
    .text("drawing_name", &d.name, words::THE_DRAWINGS_NAME.text())
    .text(
        "revision",
        d.revisions.label(word.as_deref().unwrap_or_default()),
        words::THE_DRAWINGS_REVISION.text(),
    );
    for v in &d.variables {
        s.user(&v.name, &v.value, &v.description);
    }
    s
}

pub fn model_scope(d: &Drawing, m: ModelId) -> Scope {
    let Some(link) = d.model(m) else {
        return Scope::new(words::MODEL.text());
    };
    let mut s = Scope::new(link.label.clone());
    s.text("title", &link.label, words::THE_PARTS_NAME.text())
        .text("model_name", &link.label, words::THE_PARTS_NAME.text());
    for k in ["part_number", "material", "mass", "description"] {
        if !link.properties.contains_key(k) {
            s.text(k, "", words::PART_PROPERTY_NOT_SET.text());
        }
    }
    // the part's own: its variables and what it knows of itself
    for n in &link.part_names {
        if n.former {
            s.former(&n.name, n.value.clone(), &n.description);
        } else {
            s.value(&n.name, n.value.clone(), &n.description);
        }
    }
    for (k, v) in &link.properties {
        s.user(k, v, words::PART_PROPERTY.text());
    }
    s
}

pub fn sheet_scope(d: &Drawing, sheet: &Sheet) -> Scope {
    let mut s = Scope::new(sheet.name.clone());
    let n = d.sheet_index(sheet.id).map(|i| i + 1).unwrap_or(1);
    s.number("sheet_number", n as f64, words::THIS_SHEETS_NUMBER.text())
        .number(
            "sheet_count",
            d.sheets.len() as f64,
            words::HOW_MANY_SHEETS.text(),
        )
        .text(
            "sheet_scale",
            sheet.scale.to_string(),
            words::THE_SHEETS_SCALE.text(),
        )
        .text("sheet_name", &sheet.name, words::THIS_SHEETS_NAME.text());
    // a template's own sheet shows its fields' names, not values
    if let Some(f) = sheet
        .template
        .as_deref()
        .filter(|_| sheet.own.is_none())
        .and_then(|_| d.sheet_format(sheet.id))
    {
        for field in f.fields {
            let value = sheet
                .fields
                .get(&field.name)
                .cloned()
                // a copy of the app's own block from before REV followed
                // the drawing's revisions
                .or_else(|| {
                    (field.name == "revision" && field.default == crate::revisions::FIRST)
                        .then(|| "{{revision}}".to_owned())
                })
                .unwrap_or(field.default);
            s.user(
                &field.name,
                &value,
                &words::title_block_label(&field.label).to_string(),
            );
        }
    }
    s
}

pub fn view_scope(d: &Drawing, v: &View) -> Scope {
    let mut s = Scope::new(v.name.clone());
    let scale = d.view_scale(v.id);
    s.text("view_name", &v.name, words::THIS_VIEWS_NAME.text())
        .text(
            "view_scale",
            scale.to_string(),
            words::THIS_VIEWS_SCALE.text(),
        )
        .text("scale", scale.to_string(), words::THIS_VIEWS_SCALE.text())
        .text(
            "view_label",
            &v.letter,
            words::SECTION_OR_DETAIL_LETTER.text(),
        );
    s
}

/// The full chain for text in a view.
pub fn view_resolver(d: &Drawing, v: &View, system: &System) -> Resolver {
    let sheet = d.sheet(v.sheet);
    let mut r = match sheet {
        Some(sh) => sheet_resolver(d, sh, system),
        None => Resolver::new(d.settings.precision),
    };
    // the view's model wins over the sheet's
    if let Some(i) = r
        .scopes
        .iter()
        .position(|s| d.models.iter().any(|m| m.label == s.label))
    {
        r.scopes[i] = model_scope(d, v.model);
    }
    r.inner(view_scope(d, v))
}

/// How a dimension of `kind` writes its numbers, its value and its
/// tolerance: the decimals, and whether trailing zeros go. The
/// dimension's own precision first, every place shown; else its
/// style's, when the style sets one; else the drawing's Precision.
/// Angles take the drawing's angle precision. The style may drop
/// trailing zeros, so 70° does not read 70.00°.
pub fn number_format(
    d: &Drawing,
    kind: DimKind,
    precision: Option<u8>,
    style: &style::Dim,
) -> (u8, bool) {
    let trim = style.trim_zeros && precision.is_none();
    let places = match kind {
        DimKind::Angle { .. } => precision.unwrap_or(d.settings.angle_precision),
        _ => precision
            .or(style.precision)
            .unwrap_or(d.settings.precision),
    };
    (places, trim)
}

/// Formats a dimension value (millimetres, an angle's radians) in the
/// drawing's units, as [`number_format`] says.
pub fn format_value(
    d: &Drawing,
    kind: DimKind,
    value: f64,
    precision: Option<u8>,
    style: &style::Dim,
) -> String {
    let (places, trim) = number_format(d, kind, precision, style);
    let shown = match kind {
        DimKind::Angle { .. } => value.to_degrees(),
        _ => d.units().shown(value, Quantity::Length),
    };
    vars::format_number(shown, places, trim)
}

/// The fewest decimals (up to six) that write `v` as it is: a typed 0.05
/// needs two, 0.127 mm in inches (0.005000…01) three.
fn decimals_needed(v: f64) -> u8 {
    (0..6u8)
        .find(|&k| {
            let f = 10f64.powi(k as i32);
            ((v * f).round() / f - v).abs() <= 1e-9 * v.abs().max(1.0)
        })
        .unwrap_or(6)
}

/// A dimension's tolerance values as its text writes them: a length's in the drawing's units (kept in
/// millimetres, as every length), an angle's in degrees with its °. To
/// the dimension's decimals, more where a value needs them (0.05 never
/// reads 0.1); with trailing zeros dropped, to as many as the values need,
/// each the same (ISO 129-1: +0.10/−0.05).
fn tolerance_values(
    d: &Drawing,
    dim: &Dimension,
    style: &style::Dim,
    values: &[f64],
) -> Vec<String> {
    let (places, trim) = number_format(d, dim.kind, dim.precision, style);
    let (per, mark) = match dim.kind {
        DimKind::Angle { .. } => (1.0, "°"),
        _ => (d.units().per(Quantity::Length), ""),
    };
    let shown: Vec<f64> = values.iter().map(|v| v / per).collect();
    let need = shown.iter().map(|v| decimals_needed(*v)).max().unwrap_or(0);
    let p = if trim { need } else { need.max(places) };
    shown
        .iter()
        .map(|v| format!("{}{mark}", vars::format_number(*v, p, false)))
        .collect()
}

/// The text a dimension of `kind` shows when it has none of its own: the
/// drawing's template for its kind (Drawing Properties).
pub fn inherited_text(d: &Drawing, kind: DimKind) -> &str {
    match kind {
        DimKind::Linear { .. } => &d.settings.linear_text,
        DimKind::Radius => &d.settings.radius_text,
        DimKind::Diameter => &d.settings.diameter_text,
        DimKind::Angle { .. } => &d.settings.angle_text,
    }
}

/// The placeholder for the measured value in a dimension's text.
pub const DIM_VALUE: &str = "{{dim}}";

/// Whether a dimension's text reads something other than what the model
/// measures: an Override value, or a text of its own
/// that never shows `{{dim}}` (typed before the value had its own
/// field). Such a value is drawn underlined, and its panel says so.
pub fn overridden(d: &Drawing, dim: &Dimension) -> bool {
    dim.value_override.is_some()
        || !vars::names_in(&template_of(d, dim))
            .iter()
            .any(|n| n == "dim")
}

/// A dimension's text template: its own, else the drawing's for its kind.
pub fn template_of(d: &Drawing, dim: &Dimension) -> String {
    if dim.text.is_empty() {
        inherited_text(d, dim.kind).to_owned()
    } else {
        dim.text.clone()
    }
}

/// A dimension's text either side of its value, as its Before and After
/// fields show it. A text with no `{{dim}}` is all
/// before: the value it lost comes back after it once edited.
pub fn text_around(template: &str) -> (String, String) {
    match template.split_once(DIM_VALUE) {
        Some((before, after)) => (before.to_owned(), after.to_owned()),
        None => (template.to_owned(), String::new()),
    }
}

/// A dimension's text: its template with `{{dim}}`, and its tolerance
/// in the drawing's units and the dimension's decimals (`style` its
/// dimension style).
pub fn dimension_text(
    d: &Drawing,
    dim: &Dimension,
    shown: &str,
    style: &style::Dim,
    r: &Resolver,
) -> (String, Vec<vars::Problem>) {
    let template = template_of(d, dim);
    let mut scope = Scope::new(words::DIMENSION.text());
    scope
        .value(
            "dim",
            Value::Text(shown.into()),
            words::THE_MEASURED_VALUE.text(),
        )
        .text(
            "dim_unit",
            d.settings.units.suffix(),
            words::ITS_UNIT.text(),
        );
    let out = r.inner(scope).render(&template);
    let tol = |values: &[f64]| tolerance_values(d, dim, style, values);
    let text = match dim.tolerance {
        Tolerance::None => out.text,
        Tolerance::Symmetric { value } => format!("{} ±{}", out.text, tol(&[value])[0]),
        Tolerance::Deviation { upper, lower } => {
            let t = tol(&[upper, lower]);
            format!("{} +{}/−{}", out.text, t[0], t[1])
        }
        Tolerance::Limits { upper, lower } => {
            let t = tol(&[upper, lower]);
            format!("{}/{}", t[0], t[1])
        }
    };
    (text, out.problems)
}

struct Ctx<'a> {
    input: &'a Input<'a>,
    d: &'a Drawing,
    /// The revisions its clouds and marks are read from: the drawing's, or
    /// those a tool is about to make them.
    revisions: &'a crate::revisions::Revisions,
    items: Vec<Item>,
    layout: Layout,
    /// What the rest of the drawing came to, for an annotation laid out
    /// alone: the one it is on, and what its view draws.
    placed: Option<&'a Layout>,
    /// Each view's straight lines on the sheet, worked out once a layout
    /// for the dimensions in it (`drawn_lines`).
    lines: BTreeMap<ViewId, Vec<(P2, P2)>>,
}

/// Lays the whole drawing out.
pub fn layout(input: &Input) -> Layout {
    let d = input.drawing;
    let mut cx = Ctx {
        input,
        d,
        revisions: &d.revisions,
        items: Vec::new(),
        layout: Layout::default(),
        placed: None,
        lines: BTreeMap::new(),
    };
    for sheet in &d.sheets {
        cx.items.clear();
        cx.sheet(sheet);
        let items = std::mem::take(&mut cx.items);
        cx.layout.sheets.push(SheetDisplay {
            sheet: sheet.id,
            name: sheet.name.clone(),
            size: sheet.size(),
            items,
        });
    }
    cx.layout
}

/// One annotation laid out as [`layout`] lays it out with the rest of the
/// drawing, whether it is in the drawing or about to be (a tool's preview
/// of what a click places, every pointer move): its sheet, its items and
/// what it says of itself. A clone of the drawing laid out whole, three
/// times a frame, was a placing tool's every move.
///
/// `revisions`: a revision's about to be made, over the drawing's.
/// `placed`: where the others are, for a symbol on one of them.
pub fn layout_annotation(
    input: &Input,
    a: &Annotation,
    revisions: Option<&crate::revisions::Revisions>,
    placed: &Layout,
) -> Option<(SheetId, Vec<Item>, AnnInfo)> {
    let d = input.drawing;
    let sheet = d.sheet(d.annotation_sheet(a)?)?;
    let mut cx = Ctx {
        input,
        d,
        revisions: revisions.unwrap_or(&d.revisions),
        items: Vec::new(),
        layout: Layout::default(),
        placed: Some(placed),
        lines: BTreeMap::new(),
    };
    cx.annotation(a, sheet);
    let info = cx.layout.annotations.remove(&a.id)?;
    Some((sheet.id, cx.items, info))
}

/// A drawing's sketch laid out as [`layout`] lays it out in its view or on
/// its sheet: its items only (a hosted sketch's preview).
pub fn layout_sketch(
    input: &Input,
    of: crate::sketches::SketchOf,
    sk: &crate::sketches::DrawingSketch,
) -> Vec<Item> {
    let d = input.drawing;
    let mut cx = Ctx {
        input,
        d,
        revisions: &d.revisions,
        items: Vec::new(),
        layout: Layout::default(),
        placed: None,
        lines: BTreeMap::new(),
    };
    match of {
        crate::sketches::SketchOf::View(v) => {
            let Some(v) = d.view(v) else {
                return Vec::new();
            };
            let r = view_resolver(d, v, &input.system);
            cx.sketch_items(of, sk, view_xform(d, v), &r);
        }
        crate::sketches::SketchOf::Sheet(s) => {
            let Some(sheet) = d.sheet(s) else {
                return Vec::new();
            };
            let r = sheet_resolver(d, sheet, &input.system);
            cx.sketch_items(of, sk, crate::sketches::SHEET_XFORM, &r);
        }
    }
    cx.items
}

fn stroke(points: Vec<P2>, line: &style::Line, ink: Ink, owner: Owner) -> Item {
    Item::Stroke(Stroke {
        points,
        exact: None,
        width: line.width,
        dash: line.dash(),
        ink,
        owner,
        color: line.rgb(),
    })
}

fn text_item(text: &str, origin: P2, size: f64, ink: Ink, owner: Owner) -> Item {
    Item::Text(Text {
        text: text.into(),
        origin,
        dir: [1.0, 0.0],
        size,
        ink,
        owner,
        color: None,
    })
}

/// A view-frame curve on the sheet: its polyline and exact shape.
pub fn curve_on_sheet(c: &Curve2, x: &ViewXform) -> (Vec<P2>, Option<Exact>) {
    let tol = PAPER_TOL / x.scale.max(1e-9);
    let pts: Vec<P2> = geom::flatten(c, tol)
        .into_iter()
        .map(|p| x.to_sheet(p))
        .collect();
    let exact = match c {
        Curve2::Circle { center, radius } => Some(Exact::Circle {
            center: x.to_sheet(*center),
            radius: radius * x.scale,
        }),
        Curve2::Arc {
            center,
            radius,
            start,
            end,
        } => Some(Exact::Arc {
            center: x.to_sheet(*center),
            radius: radius * x.scale,
            // turned with the view; y flips: angles negate and the sweep
            // turns the other way
            start: x.angle_to_sheet(*start),
            sweep: -geom::sweep(*start, *end),
        }),
        _ => None,
    };
    (pts, exact)
}

impl Ctx<'_> {
    fn styles(&self) -> &style::Styles {
        &self.d.styles
    }

    fn sheet(&mut self, sheet: &Sheet) {
        let resolver = sheet_resolver(self.d, sheet, &self.input.system);
        if let Some(f) = self.d.sheet_format(sheet.id) {
            self.format(sheet, &f, &resolver);
        }
        // what the outliner hides is not drawn, picked or exported
        let views: Vec<&View> = self
            .d
            .views_on(sheet.id)
            .filter(|v| !self.d.is_hidden(Node::View(v.id)))
            .collect();
        for v in &views {
            self.view(v);
        }
        // a hidden view's section lines too, where the sections show: `callouts` draws only children shown
        for v in self.d.views_on(sheet.id) {
            self.callouts(v);
        }
        let mut anns: Vec<&Annotation> = self
            .d
            .annotations
            .iter()
            .filter(|a| self.d.annotation_sheet(a) == Some(sheet.id))
            .filter(|a| !self.d.is_hidden(Node::Ann(a.id)))
            .collect();
        // a symbol on a dimension after it, a datum under a frame last
        anns.sort_by_key(|a| match (&a.kind, a.on_annotation()) {
            (AnnKind::Symbol(s), Some(_)) => {
                1 + u8::from(matches!(s.what, crate::symbols::What::Datum { .. }))
            }
            _ => 0,
        });
        for a in anns {
            self.annotation(a, sheet);
        }
        if let Some(sk) = &sheet.sketch
            && !self.d.is_hidden(Node::Sheet(sheet.id))
        {
            self.sketch_items(
                crate::sketches::SketchOf::Sheet(sheet.id),
                sk,
                crate::sketches::SHEET_XFORM,
                &resolver,
            );
        }
    }

    /// A view's hidden components drawn back as ghosts: every curve dashed in the
    /// ghost ink, and a "hidden" badge over each component.
    fn ghosts(&mut self, v: &View, g: &ProjectResult, x: &ViewXform, hidden: &style::Line) {
        let mut boxes: BTreeMap<String, Bounds> = BTreeMap::new();
        for (i, c) in g.curves.iter().enumerate() {
            let (pts, exact) = curve_on_sheet(&c.curve, x);
            if let Some(comp) = &c.component {
                let b = boxes.entry(comp.0.clone()).or_insert(Bounds::EMPTY);
                *b = b.union(&Bounds::of(pts.iter().copied()));
            }
            self.items.push(Item::Stroke(Stroke {
                points: pts,
                exact,
                width: hidden.width,
                dash: hidden.dash().or_else(|| Some(vec![1.5, 1.0])),
                ink: Ink::Ghost,
                owner: Owner::Ghost {
                    view: v.id,
                    curve: i as u32,
                },
                color: None,
            }));
        }
        let fnt = font();
        // small, but legible at the zoom a whole sheet shows at
        let size = fnt.size_for_cap_height(2.5);
        for (comp, b) in boxes {
            if b.is_empty() {
                continue;
            }
            let label = self
                .d
                .model(v.model)
                .and_then(|m| m.components.iter().find(|c| c.name.0 == comp))
                .map(|c| format!("{} hidden", c.display))
                .unwrap_or_else(|| "hidden".into());
            let at = [b.min[0], b.min[1] - 1.5];
            self.items.push(Item::Text(Text {
                text: label,
                origin: at,
                dir: [1.0, 0.0],
                size,
                ink: Ink::Ghost,
                owner: Owner::View(v.id),
                color: None,
            }));
        }
    }

    /// A view's or sheet's sketch: its geometry in the Sketch style
    /// (construction in the Construction style), its dimensions in the
    /// drawing's dimension style, true sizes at a scale. Externals are the
    /// model's own lines, already drawn. The box it takes on the sheet.
    fn sketch_items(
        &mut self,
        of: crate::sketches::SketchOf,
        sk: &crate::sketches::DrawingSketch,
        x: ViewXform,
        r: &Resolver,
    ) -> Bounds {
        use cad_protocol::sketch::{ConstraintKind as K, Geometry};
        use cad_sketch::dimension::{self as sd, DimSpec};
        let d = self.d;
        let mut bounds = Bounds::EMPTY;
        let normal = self.styles().line(role::SKETCH);
        let cons = self.styles().line(role::CONSTRUCTION);
        for g in &sk.state.geometry {
            let owner = Owner::SketchGeo(of, g.id.0);
            let (line, ink) = if g.construction {
                (&cons, Ink::Thin)
            } else {
                (&normal, Ink::Sketch)
            };
            if let Geometry::Point { at } = &g.geometry {
                let c = x.to_sheet(*at);
                bounds = bounds.union(&Bounds::new(c, c).inflate(0.5));
                self.items.push(Item::Fill(Fill {
                    rings: vec![geom::arc_points(c, 0.5, 0.0, TAU, 0.02)],
                    rule: FillRule::NonZero,
                    ink,
                    owner,
                    color: line.rgb(),
                }));
                continue;
            }
            let Some(c) = crate::sketches::curve(&g.geometry) else {
                continue;
            };
            let (points, exact) = curve_on_sheet(&c, &x);
            bounds = bounds.union(&Bounds::of(points.iter().copied()));
            self.items.push(Item::Stroke(Stroke {
                points,
                exact,
                width: line.width,
                dash: line.dash(),
                ink,
                owner,
                color: line.rgb(),
            }));
        }
        // its dimensions: true sizes (model mm in a view), drawn at the
        // developer's scale where the sketcher would put them
        let model = cad_sketch::model::SketchModel::new(sk.state.clone());
        let px = 0.25 / x.scale.max(1e-9);
        let standard_align = match d.settings.standard {
            crate::standard::Standard::Iso => crate::model::TextAlign::Parallel,
            crate::standard::Standard::Ansi => crate::model::TextAlign::Horizontal,
        };
        let shown = |c: &&cad_protocol::sketch::Constraint| c.active && !model.waits(c);
        for c in sk.state.constraints.iter().filter(shown) {
            let Some(spec) = DimSpec::from_constraint(c) else {
                continue;
            };
            // how it reads: the look the panel set
            let look = sk.looks.get(&c.id.0).cloned().unwrap_or_default();
            let Some(dim) = look.dimension(c.kind, standard_align) else {
                continue;
            };
            let kind = dim.kind;
            let Some(at) = sd::placed(&model, &spec, c.label, px) else {
                continue;
            };
            let owner = Owner::SketchDim(of, c.id.0);
            let t = x.to_sheet(at);
            let value = match (c.kind, kind) {
                (K::Angle, _) if look.reflex => TAU - spec.value.to_radians(),
                (K::Angle, _) => spec.value.to_radians(),
                (K::Radius, DimKind::Diameter) => spec.value * 2.0,
                (K::Diameter, DimKind::Radius) => spec.value / 2.0,
                _ => spec.value,
            };
            let align = dim.align;
            let style = self
                .styles()
                .dim(dim.style.as_deref().unwrap_or(&d.styles.dim_default));
            let shown = format_value(d, kind, value, dim.precision, &style);
            let (text, problems) = dimension_text(d, &dim, &shown, &style, r);
            for p in problems {
                self.layout.problems.push((owner, p.to_string()));
            }
            // a reference (not driving) dimension reads in brackets
            let text = if c.driving { text } else { format!("({text})") };
            let pen = Pen {
                line: self.styles().line(&style.line),
                dim: style.clone(),
                ink_line: Ink::Annotation,
                ink_text: Ink::AnnotationText,
                owner,
                dash: None,
            };
            let drawn = match c.kind {
                K::Distance | K::DistanceX | K::DistanceY => {
                    // its extension lines from where what it measures comes
                    // nearest, as the sketcher draws them
                    let Some((a, b, u)) = sd::extension_ends(&model, &spec, at) else {
                        continue;
                    };
                    Some(dims::linear(
                        &pen,
                        x.to_sheet(a),
                        x.to_sheet(b),
                        crate::sketches::dir_to_sheet(&x, u),
                        t,
                        &text,
                        dim.arrows_out,
                        align,
                        dim.place,
                    ))
                }
                K::Radius | K::Diameter => {
                    sd::round_dimension(&model, &spec, Some(at)).map(|(cc, rr, _)| {
                        dims::radial(
                            &pen,
                            x.to_sheet(cc),
                            rr * x.scale,
                            t,
                            &text,
                            dims::RadialStyle {
                                diameter: kind == DimKind::Diameter,
                                far: dim.far_side,
                                arrows_out: dim.arrows_out,
                                align,
                                span: None,
                            },
                        )
                    })
                }
                _ => {
                    let (Some(v), Some((d1, d2))) = (
                        sd::angle_vertex(&model, &spec),
                        sd::angle_dirs(&model, &spec),
                    ) else {
                        continue;
                    };
                    let l = |dd: P2| [x.to_sheet(v), x.to_sheet(geom::add(v, dd))];
                    dims::angular(
                        &pen,
                        l(d1),
                        l(d2),
                        t,
                        &text,
                        dims::AngleStyle {
                            reflex: look.reflex,
                            sides: None,
                            align,
                            arrows_out: dim.arrows_out,
                        },
                    )
                    .map(|o| o.0)
                }
            };
            if let Some(drawn) = drawn {
                bounds = bounds.union(&drawn.text_box);
                self.items.extend(drawn.items);
            }
        }
        bounds
    }

    fn format(&mut self, sheet: &Sheet, f: &format::Format, r: &Resolver) {
        let owner = Owner::Format(sheet.id);
        let thick = self.styles().line(role::FORMAT);
        let thin = self.styles().line(role::FORMAT_THIN);
        let fnt = font();
        for piece in &f.pieces {
            match &piece.shape {
                format::Shape::Stroke {
                    points,
                    exact,
                    weight,
                } => {
                    let line = match weight {
                        format::Weight::Thick => &thick,
                        format::Weight::Thin => &thin,
                    };
                    self.items.push(Item::Stroke(Stroke {
                        points: points.clone(),
                        exact: *exact,
                        width: line.width,
                        dash: line.dash(),
                        ink: Ink::Format,
                        owner,
                        color: line.rgb(),
                    }));
                }
                format::Shape::Fill { rings } => self.items.push(Item::Fill(Fill {
                    rings: rings.clone(),
                    rule: FillRule::NonZero,
                    ink: Ink::Format,
                    owner,
                    color: thin.rgb(),
                })),
                format::Shape::Text {
                    text,
                    at,
                    height,
                    align,
                    angle,
                } => {
                    // fixed text may say {{sheet_number}} and the like
                    let shown = if text.contains("{{") {
                        let out = r.render(text);
                        for p in &out.problems {
                            self.layout.problems.push((
                                owner,
                                words::the_formats_text_text_p(p, format!("{text:?}")).to_string(),
                            ));
                        }
                        out.text
                    } else {
                        text.clone()
                    };
                    for run in format::text_runs(&shown, *at, *height, *align, *angle) {
                        self.items.push(Item::Text(Text {
                            text: run.text,
                            origin: run.origin,
                            dir: run.dir,
                            size: run.size,
                            ink: Ink::FormatText,
                            owner,
                            color: None,
                        }));
                    }
                }
                format::Shape::Field(i) => {
                    let Some(field) = f.fields.get(*i) else {
                        continue;
                    };
                    let c = field.cell;
                    if field.show_label && !field.label.is_empty() {
                        let label_size = fnt.size_for_cap_height(field.label_height);
                        self.items.push(text_item(
                            &field.label,
                            [c.min[0] + 1.2, c.min[1] + 1.2 + fnt.cap_height(label_size)],
                            label_size,
                            Ink::FormatText,
                            owner,
                        ));
                    }
                    // a sheet template's own sheet shows where each value
                    // goes, by the field's name
                    let out = if sheet.own.is_some() {
                        crate::vars::Rendered {
                            text: field.name.clone(),
                            problems: Vec::new(),
                        }
                    } else {
                        r.render(&format!("{{{{{}}}}}", field.name))
                    };
                    for p in &out.problems {
                        self.layout
                            .problems
                            .push((owner, format!("{}: {p}", field.label)));
                    }
                    let label = if field.show_label && !field.label.is_empty() {
                        1.2 + field.label_height + 0.8
                    } else {
                        1.2
                    };
                    let room = [c.size()[0] - 2.4, c.size()[1] - label - 1.6];
                    // smaller to fit, as the format says, or on more lines
                    // where that keeps it larger
                    let (lines, size) =
                        fitted(&out.text, fnt.size_for_cap_height(field.height), room);
                    let step = fnt.cap_height(size) * FIELD_LINES;
                    // REV in a draft, lit until the release names it
                    let ink = if self.d.revisions.draft()
                        && out.text == self.d.draft_word(Some(sheet.id))
                    {
                        Ink::DraftText
                    } else {
                        Ink::FormatText
                    };
                    let above = lines.len().saturating_sub(1);
                    for (k, line) in lines.iter().enumerate() {
                        let w = fnt.width(line, size);
                        let x = match field.align {
                            format::HAlign::Left => c.min[0] + 1.2,
                            format::HAlign::Centre => c.center()[0] - w / 2.0,
                            format::HAlign::Right => c.max[0] - 1.2 - w,
                        };
                        self.items.push(text_item(
                            line,
                            [x, c.max[1] - 1.6 - (above - k) as f64 * step],
                            size,
                            ink,
                            owner,
                        ));
                    }
                }
                format::Shape::Symbol(cell) => {
                    let (lines, circles) = format::symbol_lines(*cell, f.projection);
                    for l in lines {
                        self.items
                            .push(stroke(l.to_vec(), &thin, Ink::Format, owner));
                    }
                    for (c, r) in circles {
                        self.items.push(Item::Stroke(Stroke {
                            points: geom::arc_points(c, r, 0.0, TAU, PAPER_TOL),
                            exact: Some(Exact::Circle {
                                center: c,
                                radius: r,
                            }),
                            width: thin.width,
                            dash: None,
                            ink: Ink::Format,
                            owner,
                            color: thin.rgb(),
                        }));
                    }
                }
                format::Shape::Picture { rect, picture } => {
                    self.items.push(Item::Picture(crate::display::Picture {
                        rect: *rect,
                        picture: picture.clone(),
                        ink: Ink::Format,
                        owner,
                    }))
                }
            }
        }
    }

    fn view(&mut self, v: &View) {
        let d = self.d;
        let x = view_xform(d, v);
        let frame = d.view_frame(v.id);
        let proj = source_projection(d, self.input.projections, v);
        let mut bounds = Bounds::EMPTY;
        let visible_line = self.styles().line(role::VISIBLE);
        let hidden_line = self.styles().line(role::HIDDEN);
        let tangent_line = self.styles().line(role::TANGENT);
        let trail_line = self.styles().line(role::EXPLODE);
        let trails = d.shows_explode_lines(v.id);
        let crop = match &v.kind {
            ViewKind::Detail { center, radius, .. } => Some((*center, *radius)),
            _ => None,
        };
        if let Some(p) = proj {
            // Hidden lines under tangent lines under visible ones, where
            // they cross or overlap.
            let mut curves: Vec<_> = p
                .curves
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    let (line, ink) = match (c.visible, c.class, v.hidden_lines, v.tangent) {
                        (_, EdgeClass::Trail, ..) if !trails => return None,
                        (_, EdgeClass::Trail, ..) => (&trail_line, Ink::ExplodeLine),
                        (_, EdgeClass::Tangent, _, TangentEdges::Removed) => return None,
                        (false, _, HiddenLines::Removed, _) => return None,
                        (false, _, HiddenLines::Visible, _) => (&hidden_line, Ink::Hidden),
                        (_, EdgeClass::Tangent, _, TangentEdges::Font) => {
                            (&tangent_line, Ink::Thin)
                        }
                        _ => (&visible_line, Ink::Visible),
                    };
                    // a line style applied to the edge or the view wins; the ink stays what the line is
                    let element = c.source.as_ref().map(|e| e.0.as_str());
                    let line = match d.line_style_of(v.id, element) {
                        Some(name) if c.class != EdgeClass::Trail => self.styles().line(name),
                        _ => line.clone(),
                    };
                    Some((i, c, line, ink))
                })
                .collect();
            curves.sort_by_key(|(_, _, _, ink)| match ink {
                Ink::Hidden | Ink::ExplodeLine => 0,
                Ink::Thin => 1,
                _ => 2,
            });
            for (i, c, line, ink) in curves {
                let owner = Owner::Curve {
                    view: v.id,
                    curve: i as u32,
                };
                match crop {
                    None => {
                        let (pts, exact) = curve_on_sheet(&c.curve, &x);
                        bounds = bounds.union(&Bounds::of(pts.iter().copied()));
                        self.items.push(Item::Stroke(Stroke {
                            points: pts,
                            exact,
                            width: line.width,
                            dash: line.dash(),
                            ink,
                            owner,
                            color: line.rgb(),
                        }));
                    }
                    Some((center, radius)) => {
                        let fine = geom::flatten(&c.curve, PAPER_TOL / x.scale);
                        for piece in geom::clip_to_circle(&fine, center, radius) {
                            let pts: Vec<P2> = piece.into_iter().map(|q| x.to_sheet(q)).collect();
                            self.items.push(Item::Stroke(Stroke {
                                points: pts,
                                exact: None,
                                width: line.width,
                                dash: line.dash(),
                                ink,
                                owner,
                                color: line.rgb(),
                            }));
                        }
                    }
                }
            }
            // Section hatching: each body's regions as its place in the
            // part says, each component's as its place in the assembly, so
            // it hatches alike in every section and its neighbours apart, or
            // in a style of its own. A
            // detail shows its section's, cut to
            // its circle
            let mut source = v;
            while let ViewKind::Detail { parent, .. } = source.kind
                && let Some(from) = d.view(parent)
            {
                source = from;
            }
            if matches!(source.kind, ViewKind::Section { .. }) {
                let view_hatch = v
                    .hatch
                    .as_ref()
                    .or(source.hatch.as_ref())
                    .map_or(role::HATCH, String::as_str);
                let order: Vec<&str> = self
                    .input
                    .drawing
                    .model(v.model)
                    .filter(|m| m.assembly)
                    .map(|m| m.components.iter().map(|c| c.name.as_str()).collect())
                    .unwrap_or_default();
                let mut bodies: Vec<Option<String>> = Vec::new();
                for reg in &p.regions {
                    let body = reg.body.as_ref().map(|b| b.0.clone());
                    let seen = match bodies.iter().position(|b| *b == body) {
                        Some(k) => k,
                        None => {
                            bodies.push(body.clone());
                            bodies.len() - 1
                        }
                    };
                    let own = body.as_ref().and_then(|b| source.part_hatches.get(b));
                    let place = |b: &str| order.iter().position(|c| *c == b);
                    let k = match own {
                        Some(_) => 0,
                        None => body
                            .as_deref()
                            .and_then(place)
                            .or(reg.nth.map(|n| n as usize))
                            .unwrap_or(seen),
                    };
                    let hatch = self
                        .styles()
                        .hatch(own.map(String::as_str).unwrap_or(view_hatch));
                    let hl = self.styles().line(&hatch.line);
                    let rings: Vec<Vec<P2>> = reg
                        .loops
                        .iter()
                        .map(|lp| {
                            let tol = PAPER_TOL / x.scale;
                            let ring = geom::ring(lp, tol);
                            match crop {
                                Some((o, r)) => geom::clip_ring_to_circle(&ring, o, r, tol),
                                None => ring,
                            }
                        })
                        .filter(|ring| ring.len() > 2)
                        .map(|ring| ring.into_iter().map(|q| x.to_sheet(q)).collect())
                        .collect();
                    if rings.is_empty() {
                        continue;
                    }
                    let angle = -(hatch.angle + hatch.alternate_angle * k as f64).to_radians();
                    match hatch.pattern {
                        style::HatchPattern::None => {}
                        style::HatchPattern::Solid => self.items.push(Item::Fill(Fill {
                            rings: rings.clone(),
                            rule: FillRule::EvenOdd,
                            ink: Ink::Thin,
                            owner: Owner::View(v.id),
                            color: hl.rgb(),
                        })),
                        pat => {
                            // a fraction of a spacing, however far into
                            // the assembly the component is
                            let phase = (0.37 * k as f64).fract();
                            let mut segs = hatch::lines(&rings, angle, hatch.spacing, phase);
                            if pat == style::HatchPattern::Cross {
                                segs.extend(hatch::lines(
                                    &rings,
                                    angle + std::f64::consts::FRAC_PI_2,
                                    hatch.spacing,
                                    0.0,
                                ));
                            }
                            for s in segs {
                                self.items.push(stroke(
                                    s.to_vec(),
                                    &hl,
                                    Ink::Thin,
                                    Owner::View(v.id),
                                ));
                            }
                        }
                    }
                }
            }
        }
        // a flat pattern's bend lines, each with its note, or its tag when a
        // bend table lists the view's bends
        if matches!(v.kind, ViewKind::Flat { .. })
            && let Some(p) = proj
        {
            bounds = bounds.union(&self.bend_lines(v, &p.bends, &x));
        }
        // an assembly's components hidden here, as ghosts: faint and
        // dashed, each with a badge, to be picked and shown again
        if v.ghosts
            && !v.hidden_parts.is_empty()
            && crop.is_none()
            && let Some(g) = self.input.ghosts.get(&v.id)
        {
            self.ghosts(v, g, &x, &hidden_line);
        }
        if let Some((center, radius)) = crop {
            // the detail's own boundary
            let c = x.to_sheet(center);
            let r = radius * x.scale;
            let pts = geom::arc_points(c, r, 0.0, TAU, PAPER_TOL);
            bounds = bounds.union(&Bounds::of(pts.iter().copied()));
            self.items.push(Item::Stroke(Stroke {
                points: pts,
                exact: Some(Exact::Circle {
                    center: c,
                    radius: r,
                }),
                width: tangent_line.width,
                dash: None,
                ink: Ink::Thin,
                owner: Owner::View(v.id),
                color: tangent_line.rgb(),
            }));
        }
        // its sketch, in the view frame: in the view's box
        if let Some(sk) = &v.sketch {
            let r = view_resolver(d, v, &self.input.system);
            let b = self.sketch_items(crate::sketches::SketchOf::View(v.id), sk, x, &r);
            bounds = bounds.union(&b);
        }
        let ready = proj.is_some();
        if bounds.is_empty() {
            bounds = Bounds::new(v.at, v.at).inflate(10.0);
        }
        if v.show_label {
            self.label(v, &bounds);
        }
        self.layout.views.insert(
            v.id,
            ViewInfo {
                sheet: v.sheet,
                xform: x,
                frame,
                bounds,
                ready,
            },
        );
    }

    /// A flat pattern view's bend lines (the standard's bend line styles,
    /// up and down) and beside each its note ("UP 90° R3"), or its tag when
    /// a bend table lists the view's bends; what they cover.
    fn bend_lines(&mut self, v: &View, bends: &[FlatBendLine], x: &ViewXform) -> Bounds {
        let d = self.d;
        let tagged = d
            .annotations
            .iter()
            .any(|a| matches!(&a.kind, AnnKind::BendTable(t) if t.view == v.id));
        let up = self.styles().line(role::BEND_UP);
        let down = self.styles().line(role::BEND_DOWN);
        let fs = self.styles().font(role::TEXT);
        let fnt = font();
        let size = fnt.size_for_cap_height(fs.height);
        let mut covered = Bounds::EMPTY;
        let owner = Owner::View(v.id);
        for (b, i) in bends.iter().zip(crate::bends::numbers(bends)) {
            let (a, c) = (x.to_sheet(b.from), x.to_sheet(b.to));
            covered = covered.union(&Bounds::of([a, c]));
            self.items.push(stroke(
                vec![a, c],
                if b.up { &up } else { &down },
                Ink::Thin,
                owner,
            ));
            let text = if tagged {
                crate::bends::tag(i)
            } else {
                crate::bends::note(b)
            };
            // along the line, reading from the left or upward, just off it
            let mut dir = geom::sub(c, a);
            let len = geom::len(dir);
            if len < 1e-9 {
                continue;
            }
            dir = [dir[0] / len, dir[1] / len];
            if dir[0] < -1e-9 || (dir[0].abs() <= 1e-9 && dir[1] > 0.0) {
                dir = [-dir[0], -dir[1]];
            }
            let up_dir = [dir[1], -dir[0]];
            let w = fnt.width(&text, size);
            let cap = fnt.cap_height(size);
            let mid = geom::mid(a, c);
            let gap = cap * 0.6;
            // a note reads along its line; a tag stands upright beside it
            let (origin, dir) = if tagged {
                let reach = gap + 0.5 * (w * up_dir[0].abs() + cap * up_dir[1].abs());
                let centre = [mid[0] + up_dir[0] * reach, mid[1] + up_dir[1] * reach];
                ([centre[0] - w / 2.0, centre[1] + cap / 2.0], [1.0, 0.0])
            } else {
                (
                    [
                        mid[0] - dir[0] * w / 2.0 + up_dir[0] * gap,
                        mid[1] - dir[1] * w / 2.0 + up_dir[1] * gap,
                    ],
                    dir,
                )
            };
            self.items.push(Item::Text(Text {
                text,
                origin,
                dir,
                size,
                ink: Ink::AnnotationText,
                owner,
                color: None,
            }));
        }
        covered
    }

    fn label(&mut self, v: &View, bounds: &Bounds) {
        let d = self.d;
        let lines: Vec<String> = match &v.kind {
            ViewKind::Section { .. } => {
                let mut l = vec![format!("SECTION {0}-{0}", v.letter)];
                if d.view_scale(v.id) != d.sheet(v.sheet).map(|s| s.scale).unwrap_or_default() {
                    l.push(format!("SCALE {}", d.view_scale(v.id)));
                }
                l
            }
            ViewKind::Detail { .. } => vec![
                format!("DETAIL {}", v.letter),
                format!("SCALE {}", d.view_scale(v.id)),
            ],
            // a developed view says so, and its scale where not the sheet's
            ViewKind::Flat { .. } => {
                let mut l = vec!["FLAT PATTERN".to_owned()];
                if d.view_scale(v.id) != d.sheet(v.sheet).map(|s| s.scale).unwrap_or_default() {
                    l.push(format!("SCALE {}", d.view_scale(v.id)));
                }
                l
            }
            _ => vec![v.name.to_uppercase()],
        };
        let font_style = self.styles().font(role::LABEL_TEXT);
        let fnt = font();
        let size = fnt.size_for_cap_height(font_style.height);
        let small = fnt.size_for_cap_height(font_style.height * 0.7);
        let mut y = bounds.max[1] + 5.0 + fnt.cap_height(size);
        // where the user put it, from where it would sit
        let off = v.label_at.unwrap_or([0.0, 0.0]);
        for (i, l) in lines.iter().enumerate() {
            let s = if i == 0 { size } else { small };
            let w = fnt.width(l, s);
            let item = text_item(
                l,
                [bounds.center()[0] - w / 2.0 + off[0], y + off[1]],
                s,
                Ink::AnnotationText,
                Owner::Label(v.id),
            );
            self.items.push(item);
            y += fnt.cap_height(s) * 1.8;
        }
    }

    /// Section lines and detail circles a view's children put on it: those
    /// shown, the view itself hidden or not (a section outlives it).
    fn callouts(&mut self, parent: &View) {
        let d = self.d;
        let x = match self.layout.views.get(&parent.id) {
            Some(info) => info.xform,
            None => view_xform(d, parent),
        };
        let cut = self.styles().line(role::CUT);
        let thin = self.styles().line(role::TANGENT);
        let dim = self.styles().default_dim();
        let fnt = font();
        let size = fnt.size_for_cap_height(self.styles().font(role::LABEL_TEXT).height);
        for kid in d.children_of(parent.id) {
            let Some(k) = d.view(kid) else { continue };
            if d.is_hidden(Node::View(kid)) {
                continue;
            }
            let owner = Owner::Callout(kid);
            match &k.kind {
                ViewKind::Section { a, b, flip, .. } => {
                    let (sa, sb) = (x.to_sheet(*a), x.to_sheet(*b));
                    let u = geom::norm(geom::sub(sb, sa));
                    // thin chain between thick ends (ISO 128-40)
                    let ext = 4.0;
                    let ea = geom::sub(sa, geom::mul(u, ext));
                    let eb = geom::add(sb, geom::mul(u, ext));
                    self.items
                        .push(stroke(vec![ea, eb], &cut, Ink::Callout, owner));
                    let mut heavy = cut.clone();
                    heavy.width = cut.width * 2.0;
                    heavy.line_type = style::LineType::Continuous;
                    for (p, toward) in [(ea, 1.0), (eb, -1.0)] {
                        self.items.push(stroke(
                            vec![p, geom::add(p, geom::mul(u, 6.0 * toward))],
                            &heavy,
                            Ink::Callout,
                            owner,
                        ));
                    }
                    // Arrows look the way the viewer looks: away from the
                    // side they stand on.
                    let n_view = geom::perp(geom::norm(geom::sub(*b, *a)));
                    let n_view = if *flip {
                        geom::mul(n_view, -1.0)
                    } else {
                        n_view
                    };
                    let look = geom::mul(x.dir_to_sheet(n_view), -1.0);
                    let pen = Pen {
                        dim: dim.clone(),
                        line: heavy.clone(),
                        ink_line: Ink::Callout,
                        ink_text: Ink::AnnotationText,
                        owner,
                        dash: None,
                    };
                    for p in [ea, eb] {
                        let tail = geom::sub(p, geom::mul(look, 8.0));
                        self.items.push(stroke(
                            vec![tail, p],
                            &cut_solid(&cut),
                            Ink::Callout,
                            owner,
                        ));
                        let mut big = pen.clone();
                        big.dim.arrow_length = 4.0;
                        big.dim.arrow_width = 1.6;
                        self.items.extend(big.arrow(p, look));
                        let lp = geom::sub(tail, geom::mul(look, 1.5 + fnt.cap_height(size) / 2.0));
                        let (origin, _) = dims::centred_text(&k.letter, lp, [1.0, 0.0], size);
                        self.items.push(text_item(
                            &k.letter,
                            origin,
                            size,
                            Ink::AnnotationText,
                            owner,
                        ));
                    }
                }
                ViewKind::Detail { center, radius, .. } => {
                    let c = x.to_sheet(*center);
                    let r = radius * x.scale;
                    self.items.push(Item::Stroke(Stroke {
                        points: geom::arc_points(c, r, 0.0, TAU, PAPER_TOL),
                        exact: Some(Exact::Circle {
                            center: c,
                            radius: r,
                        }),
                        width: thin.width * 1.4,
                        dash: None,
                        ink: Ink::Callout,
                        owner,
                        color: thin.rgb(),
                    }));
                    let lp = geom::add(c, [r * 0.75 + 2.0, -(r * 0.75 + 2.0)]);
                    let (origin, _) = dims::centred_text(&k.letter, lp, [1.0, 0.0], size);
                    self.items.push(text_item(
                        &k.letter,
                        origin,
                        size,
                        Ink::AnnotationText,
                        owner,
                    ));
                }
                _ => {}
            }
        }
    }

    /// The display state `view` shows hides component `c`.
    fn component_hidden(&self, c: &cad_core::ids::ObjectName, view: Option<&View>) -> bool {
        view.and_then(|v| self.d.state_of(v.id))
            .is_some_and(|s| s.hides.components.contains(c))
    }

    /// The display state `view` shows hides what `a` is on: its component,
    /// or its body.
    fn hidden_in_state(&self, a: &crate::model::Anchor, view: Option<&View>) -> bool {
        let Some(state) = view.and_then(|v| self.d.state_of(v.id)) else {
            return false;
        };
        a.component
            .as_ref()
            .is_some_and(|c| state.hides.components.contains(c))
            || self
                .input
                .refs
                .get(&a.reference)
                .and_then(|r| r.body.as_ref())
                .is_some_and(|b| state.hides.hides(a.component.as_ref(), b))
    }

    /// An anchor's geometry: the engine's current answer, or the last one
    /// seen when lost, or hidden in the view's display state.
    /// `(geometry, lost)`. Where the view draws it, exploded or not.
    fn anchor_geometry(
        &self,
        a: &crate::model::Anchor,
        view: Option<&View>,
    ) -> Option<(ElementGeometry, bool)> {
        self.anchor_at(a, view, true)
    }

    /// Its geometry where the view draws it (`drawn`), or where the assembly
    /// has it, as its reference and `Anchor::last` do: what a dimension reads
    /// in an exploded view.
    fn anchor_at(
        &self,
        a: &crate::model::Anchor,
        view: Option<&View>,
        drawn: bool,
    ) -> Option<(ElementGeometry, bool)> {
        let hidden = self.hidden_in_state(a, view);
        let by = view.map_or([0.0; 3], |v| self.moved(a, v));
        let (g, lost) = self.anchor_found(a, view, by, drawn)?;
        let g = if drawn {
            crate::model::moved_geometry(g, by)
        } else {
            g
        };
        Some((g, lost || hidden))
    }

    /// How far `view` draws what `a` is on from where the assembly has it.
    fn moved(&self, a: &crate::model::Anchor, view: &View) -> [f64; 3] {
        self.d
            .exploded_by(view.id, a.component.as_ref(), &a.element)
    }

    /// An anchor's geometry where the assembly has it, the view drawing it `by`
    /// away; an intersection of the drawing's own, of its edges as `drawn` or
    /// as assembled.
    fn anchor_found(
        &self,
        a: &crate::model::Anchor,
        view: Option<&View>,
        by: [f64; 3],
        drawn: bool,
    ) -> Option<(ElementGeometry, bool)> {
        // the drawing's own sketch geometry: found in the drawing, live
        if crate::sketch_geo::is_sketch(&a.element) {
            let v = view?;
            let frame = self.d.view_frame(v.id);
            // an intersection's point, from its two edges as they are now
            if let Some((ann, false, 0)) = crate::sketch_geo::parse(&a.element)
                && let Some(x) = self.d.annotation(ann)
                && matches!(x.kind, AnnKind::Intersection { .. })
            {
                return match self.intersection(x, v, drawn) {
                    Some((p, lost, _)) => Some((
                        ElementGeometry::Point {
                            at: crate::sketch_geo::lift(&frame, p),
                        },
                        lost,
                    )),
                    None => a.last.clone().map(|g| (g, true)),
                };
            }
            return a.last.clone().map(|g| (g, true));
        }
        let found = match self.input.refs.get(&a.reference) {
            Some(RefInfo {
                state: RefState::Ok,
                geometry: Some(g),
                ..
            }) => Some((g.clone(), false)),
            Some(RefInfo { state, .. }) => a.last.clone().map(|g| (g, *state != RefState::Ok)),
            // on an assembly's line with no component: made before they took
            // references through one, it never follows and
            // could be any use of the part, so it is lost, to re-attach
            None if a.component.is_none()
                && view
                    .and_then(|v| self.d.model(v.model))
                    .is_some_and(|m| m.assembly) =>
            {
                a.last.clone().map(|g| (g, true))
            }
            None => a.last.clone().map(|g| (g, false)),
        };
        // a curved outline's extreme, found again on the outline drawn now, else where it was last seen
        if let AnchorAt::Outline(k) = a.at {
            let lost = found.as_ref().is_none_or(|f| f.1);
            if !lost
                && let Some(v) = view
                && let Some(p) = self.outline_extreme(a, v, k, found.as_ref().map(|f| &f.0), by)
            {
                return Some((p, false));
            }
            return a
                .last
                .clone()
                .filter(|g| matches!(g, ElementGeometry::Point { .. }))
                .map(|g| (g, lost));
        }
        if a.at != AnchorAt::Silhouette {
            return found;
        }
        let lost = found.as_ref().is_none_or(|f| f.1);
        if !lost
            && let Some(v) = view
            && let Some(line) = self.silhouette(a, v, found.as_ref().map(|f| &f.0), by)
        {
            return Some((line, false));
        }
        // the line as last seen
        a.last
            .clone()
            .filter(|g| matches!(g, ElementGeometry::Line { .. }))
            .map(|g| (g, lost))
    }

    /// Where an intersection's two edges meet, carried on (view frame),
    /// whether either is lost, and each edge as seen (for its extension).
    /// The edges as the view draws them, or as assembled (`drawn` false).
    fn intersection(
        &self,
        a: &Annotation,
        v: &View,
        drawn: bool,
    ) -> Option<(P2, bool, [Segment; 2])> {
        let AnnKind::Intersection { a: aa, b: bb } = &a.kind else {
            return None;
        };
        if a.placement != crate::model::Placement::View(v.id) {
            return None;
        }
        let f = self.d.view_frame(v.id);
        let (ga, la) = self.anchor_at(aa, Some(v), drawn)?;
        let (gb, lb) = self.anchor_at(bb, Some(v), drawn)?;
        let (Some((Seen::Line(a1, a2), _)), Some((Seen::Line(b1, b2), _))) =
            (seen(&f, &ga, aa.at), seen(&f, &gb, bb.at))
        else {
            return None;
        };
        let p = geom::line_intersection(a1, a2, b1, b2)?;
        Some((p, la || lb, [(a1, a2), (b1, b2)]))
    }

    /// A curved face's outline's extreme as the view shows it now: of the face's outline runs (`outline_runs`), the
    /// one nearest the point last seen, and its farthest point along `k`'s
    /// direction in the view's own frame, at the face's depth.
    fn outline_extreme(
        &self,
        a: &crate::model::Anchor,
        v: &View,
        k: u8,
        face: Option<&ElementGeometry>,
        by: [f64; 3],
    ) -> Option<ElementGeometry> {
        let d = self.d;
        let proj = source_projection(d, self.input.projections, v)?;
        let frame = d.view_frame(v.id);
        let Some(ElementGeometry::Point { at }) = &a.last else {
            return None;
        };
        // looked for where it is drawn, and given where it is assembled
        let by = frame.map(by);
        let hint = geom::add(frame.map(*at), by);
        // of the anchor's component only, in a view of an assembly; of that, the run nearest where it was
        let runs = outline_runs_of(&proj.curves, &a.element, Some(&a.component), 0.01);
        let near = |r: &OutlineRun| {
            r.points
                .iter()
                .map(|p| geom::dist(*p, hint))
                .fold(f64::MAX, f64::min)
        };
        let best = runs.iter().min_by(|x, y| near(x).total_cmp(&near(y)))?;
        let p = geom::sub(best.extremes()[usize::from(k % 4)], by);
        let depth = face
            .and_then(|g| point3(g, AnchorAt::Centre, None, &frame))
            .map(|p| frame.depth(p))
            .unwrap_or(0.0);
        let up = frame.up();
        let m = crate::model::v3::add(
            crate::model::v3::mul(frame.right, p[0]),
            crate::model::v3::mul(up, p[1]),
        );
        Some(ElementGeometry::Point {
            at: crate::model::v3::add(m, crate::model::v3::mul(frame.toward_viewer, depth)),
        })
    }

    /// A face's outline as the view shows it now: the projection's
    /// silhouette of that face nearest the line last seen, its collinear
    /// pieces joined (hidden and visible parts come apart), at the face's
    /// depth so true lengths stay true.
    fn silhouette(
        &self,
        a: &crate::model::Anchor,
        v: &View,
        face: Option<&ElementGeometry>,
        by: [f64; 3],
    ) -> Option<ElementGeometry> {
        let d = self.d;
        let proj = source_projection(d, self.input.projections, v)?;
        let frame = d.view_frame(v.id);
        let Some(ElementGeometry::Line { start, end }) = &a.last else {
            return None;
        };
        // looked for where it is drawn, and given where it is assembled
        let by = frame.map(by);
        let hint = geom::add(geom::mid(frame.map(*start), frame.map(*end)), by);
        let lines: Vec<(P2, P2)> = proj
            .curves
            .iter()
            .filter(|c| {
                c.class == EdgeClass::Silhouette
                    && c.source.as_ref() == Some(&a.element)
                    && c.component == a.component
            })
            .filter_map(|c| match c.curve {
                Curve2::Line { start, end } => Some((start, end)),
                _ => None,
            })
            .collect();
        let off = |l: &(P2, P2)| geom::dist(geom::closest_on_segment(hint, l.0, l.1).0, hint);
        let best = *lines.iter().min_by(|x, y| off(x).total_cmp(&off(y)))?;
        let dir = geom::norm(geom::sub(best.1, best.0));
        let along = |p: P2| geom::dot(geom::sub(p, best.0), dir);
        let across = |p: P2| geom::cross(dir, geom::sub(p, best.0)).abs();
        let (mut lo, mut hi) = (0.0f64, along(best.1));
        for l in &lines {
            if across(l.0) < 1e-3 && across(l.1) < 1e-3 {
                for p in [l.0, l.1] {
                    lo = lo.min(along(p));
                    hi = hi.max(along(p));
                }
            }
        }
        let depth = face
            .and_then(|g| point3(g, AnchorAt::Centre, None, &frame))
            .map(|p| frame.depth(p))
            .unwrap_or(0.0);
        let up = frame.up();
        let to3 = |p: P2| {
            let p = geom::sub(p, by);
            let m = crate::model::v3::add(
                crate::model::v3::mul(frame.right, p[0]),
                crate::model::v3::mul(up, p[1]),
            );
            crate::model::v3::add(m, crate::model::v3::mul(frame.toward_viewer, depth))
        };
        Some(ElementGeometry::Line {
            start: to3(geom::add(best.0, geom::mul(dir, lo))),
            end: to3(geom::add(best.0, geom::mul(dir, hi))),
        })
    }

    /// The straight lines `view` draws on the sheet, worked out once.
    fn view_lines(&mut self, view: Option<&View>, x: &ViewXform) -> &[(P2, P2)] {
        let Some(v) = view else {
            return &[];
        };
        let (d, projections) = (self.d, self.input.projections);
        self.lines.entry(v.id).or_insert_with(|| {
            source_projection(d, projections, v)
                .map(|p| drawn_lines(p, v, x))
                .unwrap_or_default()
        })
    }

    fn annotation(&mut self, a: &Annotation, sheet: &Sheet) {
        let d = self.d;
        let owner = Owner::Annotation(a.id);
        let view = match a.placement {
            Placement::View(v) => d.view(v),
            Placement::Sheet(_) => None,
        };
        let r = match view {
            Some(v) => view_resolver(d, v, &self.input.system),
            None => sheet_resolver(d, sheet, &self.input.system),
        };
        let xform = view.map(|v| view_xform(d, v));
        let frame = view.map(|v| d.view_frame(v.id));
        let sh = |p: P2| to_sheet(d, a.placement, p);
        let mut lost = false;
        let mut info = AnnInfo {
            sheet: sheet.id,
            resolved: None,
            leaders: Vec::new(),
            bounds: Bounds::EMPTY,
            lost: false,
            state_hides: false,
            value: None,
            text: None,
            text_box: None,
            centre: None,
            point: None,
            ends: None,
        };
        let start = self.items.len();
        match &a.kind {
            AnnKind::Dimension(dim) => {
                let (Some(x), Some(f)) = (xform, frame) else {
                    return;
                };
                let mut geo = Vec::new();
                // parts drawn apart are still measured as assembled
                let mut assembled = Vec::new();
                let apart = view.is_some_and(|v| {
                    d.exploded_of(v.id).is_some()
                        && dim.anchors.iter().any(|a| {
                            a.component != dim.anchors[0].component
                                || self.moved(a, v) != self.moved(&dim.anchors[0], v)
                        })
                });
                for anc in &dim.anchors {
                    if apart && let Some((g, _)) = self.anchor_at(anc, view, false) {
                        assembled.push((g, anc.at));
                    }
                    match self.anchor_geometry(anc, view) {
                        Some((g, l)) => {
                            lost |= l;
                            geo.push((g, anc.at));
                        }
                        None => lost = true,
                    }
                }
                // a dimension measures in the view's plane, as it is drawn,
                // but in a pictorial view, where lengths and angles are true; with the drawing's sketch
                // geometry in it, always (the sketch has no depth)
                if !view.is_some_and(|v| d.pictorial(v.id))
                    || dim
                        .anchors
                        .iter()
                        .any(|x| crate::sketch_geo::is_sketch(&x.element))
                {
                    for (g, _) in geo.iter_mut().chain(&mut assembled) {
                        flatten(g, &f);
                    }
                }
                let style = self
                    .styles()
                    .dim(dim.style.as_deref().unwrap_or(&d.styles.dim_default));
                let pen = Pen {
                    line: self.styles().line(&style.line),
                    dim: style.clone(),
                    ink_line: if lost { Ink::Lost } else { Ink::Annotation },
                    ink_text: if lost { Ink::Lost } else { Ink::AnnotationText },
                    owner,
                    dash: lost.then(|| vec![1.5, 1.0]),
                };
                let t = x.to_sheet(dim.text_at);
                if let Some(mut m) = measure(&f, &x, dim.kind, &geo, t) {
                    if apart {
                        read_as(&mut m, &f, &x, dim.kind, &assembled, t);
                    }
                    let value = match &m {
                        Measured::Linear { value, .. }
                        | Measured::Radial { value, .. }
                        | Measured::Angle { value, .. } => *value,
                    };
                    let shown_value = match (&m, dim.kind) {
                        (Measured::Angle { l1, l2, value }, DimKind::Angle { reflex, sides }) => {
                            // fold the true angle the way the sector is drawn
                            let sector = dims::angle_sector(
                                geom::line_intersection(l1[0], l1[1], l2[0], l2[1]).unwrap_or(t),
                                *l1,
                                *l2,
                                t,
                                false,
                                sides,
                            )
                            .map(|s| s.1)
                            .unwrap_or(*value);
                            let base = if sector > std::f64::consts::FRAC_PI_2 + 1e-6 {
                                std::f64::consts::PI - value
                            } else {
                                *value
                            };
                            if reflex { TAU - base } else { base }
                        }
                        _ => value,
                    };
                    // an override shows in its place, the measured value
                    // still the panel's
                    let written = match (dim.value_override, dim.kind) {
                        (Some(v), DimKind::Angle { .. }) => v.to_radians(),
                        (Some(v), _) => v,
                        (None, _) => shown_value,
                    };
                    let shown = format_value(d, dim.kind, written, dim.precision, &style);
                    let (text, problems) = dimension_text(d, dim, &shown, &style, &r);
                    for p in problems {
                        self.layout.problems.push((owner, p.to_string()));
                    }
                    let mut resolved = dim.kind;
                    let drawn = match m {
                        Measured::Linear {
                            s1,
                            s2,
                            dir,
                            measure,
                            ..
                        } => {
                            resolved = DimKind::Linear { measure };
                            // put outside the view, it is as far outside it
                            // as it was, whatever the model came to since
                            let outline = view.and_then(|v| {
                                let views = self.placed.map_or(&self.layout, |p| p);
                                views.views.get(&v.id).filter(|i| i.ready)
                            });
                            let t = match (dim.beyond, outline) {
                                (Some(b), Some(v)) => b.place(geom::norm(dir), t, &v.bounds),
                                _ => t,
                            };
                            // the middle between the extension lines' feet
                            let n = geom::perp(geom::norm(dir));
                            let foot =
                                |s: P2| geom::add(s, geom::mul(n, geom::dot(geom::sub(t, s), n)));
                            let (f1, f2) = (foot(s1), foot(s2));
                            let mut t = t;
                            if geom::dist(f1, f2) > 1e-9 {
                                let mid = geom::mid(f1, f2);
                                if dim.centred {
                                    t = mid;
                                }
                                let dir = geom::norm(geom::sub(f2, f1));
                                // the measured points' middle, on the line
                                // through the dimension's middle
                                let m = geom::mid(s1, s2);
                                let base = geom::add(
                                    mid,
                                    geom::mul(
                                        geom::perp(dir),
                                        geom::dot(geom::sub(m, mid), geom::perp(dir)),
                                    ),
                                );
                                info.centre = Some(TextCentre::Along { mid, dir, base });
                                info.ends = Some([f1, f2]);
                            }
                            // each extension line carried along an edge of
                            // the view that runs its way, to the edge's end
                            // nearest the dimension line: never drawn over
                            // the model's lines (a cylinder's
                            // diameter by its rim seen edge-on, placed below
                            // it, ran down its sides)
                            let n = geom::perp(geom::norm(dir));
                            let foot =
                                |s: P2| geom::add(s, geom::mul(n, geom::dot(geom::sub(t, s), n)));
                            let lines = self.view_lines(view, &x);
                            let (s1, s2) = (
                                off_lines(s1, foot(s1), lines),
                                off_lines(s2, foot(s2), lines),
                            );
                            Some(dims::linear(
                                &pen,
                                s1,
                                s2,
                                dir,
                                t,
                                &text,
                                dim.arrows_out,
                                dim.align,
                                dim.place,
                            ))
                        }
                        Measured::Radial {
                            center,
                            radius,
                            span,
                            ..
                        } => {
                            if dim.kind == DimKind::Diameter {
                                let u = geom::mul(geom::norm(geom::sub(t, center)), radius);
                                info.ends = Some([geom::sub(center, u), geom::add(center, u)]);
                            }
                            Some(dims::radial(
                                &pen,
                                center,
                                radius,
                                t,
                                &text,
                                dims::RadialStyle {
                                    diameter: dim.kind == DimKind::Diameter,
                                    far: dim.far_side,
                                    arrows_out: dim.arrows_out,
                                    align: dim.align,
                                    span,
                                },
                            ))
                        }
                        Measured::Angle { l1, l2, .. } => {
                            let DimKind::Angle { reflex, sides } = dim.kind else {
                                unreachable!("an angle measures an angle")
                            };
                            let mut t = t;
                            if let Some(v) = geom::line_intersection(l1[0], l1[1], l2[0], l2[1])
                                && let Some((start, sweep, _)) =
                                    dims::angle_sector(v, l1, l2, t, reflex, sides)
                            {
                                if dim.centred {
                                    t = geom::polar(v, geom::dist(t, v), start + sweep / 2.0);
                                }
                                info.centre = Some(TextCentre::Bisector {
                                    vertex: v,
                                    angle: start + sweep / 2.0,
                                });
                            }
                            dims::angular(
                                &pen,
                                l1,
                                l2,
                                t,
                                &text,
                                dims::AngleStyle {
                                    reflex,
                                    sides,
                                    align: dim.align,
                                    arrows_out: dim.arrows_out,
                                },
                            )
                            .map(|(drawn, _, sides)| {
                                resolved = DimKind::Angle {
                                    reflex,
                                    sides: Some(sides),
                                };
                                drawn
                            })
                        }
                    };
                    info.resolved = Some(resolved);
                    if let Some(mut drawn) = drawn {
                        if overridden(d, dim) {
                            drawn.underline();
                        }
                        info.text_box = Some(drawn.text_box);
                        self.items.extend(drawn.items);
                    }
                    info.value = Some(match dim.kind {
                        DimKind::Angle { .. } => shown_value.to_degrees(),
                        _ => d.units().shown(shown_value, Quantity::Length),
                    });
                    info.text = Some(text);
                }
            }
            AnnKind::Note(note) => {
                let fs = self
                    .styles()
                    .font(note.style.as_deref().unwrap_or(role::TEXT));
                let fnt = font();
                let size = fnt.size_for_cap_height(note.height.unwrap_or(fs.height));
                // on a hole: what its callout says
                let refs = self.input.refs;
                let on = crate::holes::of_note(note, |x| refs.get(x)?.hole.as_ref());
                let out = match on {
                    Some(h) => {
                        let mut scope = Scope::new(words::HOLE.text());
                        scope.text(
                            crate::holes::FIELD,
                            crate::holes::said(h, d),
                            words::ITS_CALLOUT.text(),
                        );
                        r.inner(scope).render(&note.text)
                    }
                    None => r.render(&note.text),
                };
                for p in &out.problems {
                    self.layout.problems.push((owner, p.to_string()));
                }
                let text = match fs.case {
                    style::TextCase::Upper => out.text.to_uppercase(),
                    style::TextCase::AsTyped => out.text.clone(),
                };
                let top_left = sh(note.at);
                let step = fnt.cap_height(size) * 1.7;
                // lines left, centred or right in the widest one's width
                let widest = text
                    .split('\n')
                    .map(|l| crate::holes::runs(l, fnt, size).1)
                    .fold(0.0, f64::max);
                let mut b = Bounds::new(top_left, top_left);
                let annotation = self.styles().line(role::ANNOTATION);
                for (i, line) in text.split('\n').enumerate() {
                    let (runs, w) = crate::holes::runs(line, fnt, size);
                    let x = match note.align {
                        NoteAlign::Left => 0.0,
                        NoteAlign::Center => (widest - w) / 2.0,
                        NoteAlign::Right => widest - w,
                    };
                    let base = [
                        top_left[0] + x,
                        top_left[1] + fnt.cap_height(size) + i as f64 * step,
                    ];
                    for (along, run) in runs {
                        let at = [base[0] + along, base[1]];
                        let sign = match run {
                            crate::holes::Run::Text(t) => {
                                let item = text_item(&t, at, size, Ink::AnnotationText, owner);
                                b = b.union(&item.bounds());
                                self.items.push(item);
                                continue;
                            }
                            crate::holes::Run::Sign(c) => c,
                        };
                        for p in crate::holes::sign(sign, at, fnt.cap_height(size)) {
                            let item = match p {
                                crate::symbols::Prim::Fill(p) => Item::Fill(Fill {
                                    rings: vec![p],
                                    rule: FillRule::NonZero,
                                    ink: Ink::AnnotationText,
                                    owner,
                                    color: annotation.rgb(),
                                }),
                                crate::symbols::Prim::Line(p) | crate::symbols::Prim::Dashed(p) => {
                                    let mut st = stroke(p, &annotation, Ink::AnnotationText, owner);
                                    // as heavy as the letters beside it
                                    if let Item::Stroke(s) = &mut st {
                                        s.width = fnt.cap_height(size) * 0.11;
                                    }
                                    st
                                }
                                crate::symbols::Prim::Text { .. } => continue,
                            };
                            b = b.union(&item.bounds());
                            self.items.push(item);
                        }
                    }
                }
                if text.is_empty() {
                    b = Bounds::new(
                        top_left,
                        [top_left[0] + 10.0, top_left[1] + fnt.cap_height(size)],
                    );
                }
                // the box leaders meet: the border, or the text itself
                let edge = if note.border { b.inflate(1.2) } else { b };
                if note.border {
                    self.items.push(stroke(
                        vec![
                            edge.min,
                            [edge.max[0], edge.min[1]],
                            edge.max,
                            [edge.min[0], edge.max[1]],
                            edge.min,
                        ],
                        &annotation,
                        Ink::Annotation,
                        owner,
                    ));
                }
                let dim = self.styles().default_dim();
                let mut tips = Vec::new();
                for tip in &note.leaders {
                    let (p, arrow, l) = match tip {
                        Tip::Free { at, .. } => (sh(*at), false, false),
                        // the tip follows the model: the point of its edge,
                        // vertex or circle nearest where it was put
                        Tip::Model { anchor, at, .. } => match self.anchor_geometry(anchor, view) {
                            Some((g, l)) => {
                                let on = frame
                                    .and_then(|f| seen(&f, &g, anchor.at))
                                    .map(|s| s.0.closest_to(*at))
                                    .unwrap_or(*at);
                                (sh(on), true, l)
                            }
                            None => (sh(*at), true, true),
                        },
                    };
                    lost |= l;
                    tips.push((p, arrow, l, tip.bend().map(sh)));
                }
                if !note.hide_leaders {
                    // leader: from the tip to a bend, then a shoulder level with
                    // the box's corner facing it
                    let corner = note.corner.unwrap_or_else(|| {
                        let c = edge.center();
                        let tip = tips.first().map(|t| t.0).unwrap_or(c);
                        match (tip[0] <= c[0], tip[1] <= c[1]) {
                            (true, true) => Corner::TopLeft,
                            (false, true) => Corner::TopRight,
                            (true, false) => Corner::BottomLeft,
                            (false, false) => Corner::BottomRight,
                        }
                    });
                    for (p, arrow, l, bend) in tips {
                        let pen = Pen {
                            dim: dim.clone(),
                            line: annotation.clone(),
                            ink_line: if l { Ink::Lost } else { Ink::Annotation },
                            ink_text: Ink::AnnotationText,
                            owner,
                            dash: None,
                        };
                        let (attach, bend) = dims::leader_path(&edge, corner, bend);
                        info.leaders.push((p, bend));
                        self.items
                            .extend(dims::leader(&pen, attach, bend, p, arrow));
                    }
                }
                info.text = Some(text);
                info.text_box = Some(b);
            }
            AnnKind::CentreMark { anchor } => {
                let (Some(x), Some(f)) = (xform, frame) else {
                    return;
                };
                match self.anchor_geometry(anchor, view) {
                    Some((g, l)) => {
                        lost |= l;
                        let (c, rr) = match seen(&f, &g, AnchorAt::Whole).map(|s| s.0) {
                            Some(Seen::Circle { center, radius }) => {
                                (x.to_sheet(center), radius * x.scale)
                            }
                            Some(other) => (x.to_sheet(other.point_near([0.0, 0.0])), 2.0),
                            None => return,
                        };
                        let centre = self
                            .styles()
                            .line(a.line.as_deref().unwrap_or(role::CENTRE));
                        let ink = if l { Ink::Lost } else { Ink::Thin };
                        let e = rr + 2.5;
                        self.items.push(stroke(
                            vec![[c[0] - e, c[1]], [c[0] + e, c[1]]],
                            &centre,
                            ink,
                            owner,
                        ));
                        self.items.push(stroke(
                            vec![[c[0], c[1] - e], [c[0], c[1] + e]],
                            &centre,
                            ink,
                            owner,
                        ));
                    }
                    None => lost = true,
                }
            }
            AnnKind::Centreline { a: aa, b: bb } => {
                let (Some(x), Some(f)) = (xform, frame) else {
                    return;
                };
                let pa = self.anchor_geometry(aa, view);
                let pb = self.anchor_geometry(bb, view);
                if let (Some((ga, la)), Some((gb, lb))) = (pa, pb) {
                    lost |= la || lb;
                    let sa = seen(&f, &ga, AnchorAt::Centre).map(|s| s.0);
                    let sb = seen(&f, &gb, AnchorAt::Centre).map(|s| s.0);
                    let ends = match (sa, sb) {
                        (Some(Seen::Line(a1, b1)), Some(Seen::Line(a2, b2))) => {
                            // the midline of two edges
                            Some((geom::mid(a1, a2), geom::mid(b1, b2)))
                        }
                        (Some(p), Some(q)) => {
                            let p0 = p.point_near([0.0, 0.0]);
                            Some((p0, q.point_near(p0)))
                        }
                        _ => None,
                    };
                    if let Some((p, q)) = ends {
                        let (p, q) = (x.to_sheet(p), x.to_sheet(q));
                        let u = geom::norm(geom::sub(q, p));
                        let centre = self
                            .styles()
                            .line(a.line.as_deref().unwrap_or(role::CENTRE));
                        self.items.push(stroke(
                            vec![
                                geom::sub(p, geom::mul(u, 2.5)),
                                geom::add(q, geom::mul(u, 2.5)),
                            ],
                            &centre,
                            if lost { Ink::Lost } else { Ink::Thin },
                            owner,
                        ));
                    }
                } else {
                    lost = true;
                }
            }
            AnnKind::Bom(bom) => {
                let Some(link) = d.model(bom.model) else {
                    return;
                };
                let (rows, table, size) = crate::bom::laid_out(d, bom, sh(bom.at));
                let line = self
                    .styles()
                    .line(a.line.as_deref().unwrap_or(role::ANNOTATION));
                // an assembly not open: what it last said, dashed
                let stale = link.components.is_empty();
                for [p, q] in &table.lines {
                    let mut st = stroke(vec![*p, *q], &line, Ink::Annotation, owner);
                    if stale && let Item::Stroke(s) = &mut st {
                        s.dash = Some(vec![1.0, 1.0]);
                    }
                    self.items.push(st);
                }
                for (_, _, text, at) in &table.cells {
                    self.items
                        .push(text_item(text, *at, size, Ink::AnnotationText, owner));
                }
                info.text_box = Some(Bounds::new(table.min, table.max));
                // the parts it lists, not the bodies listed under them
                let n = rows.iter().filter(|r| r.sub.is_none()).count();
                info.text = Some(words::n_part_else(n).to_string());
            }
            AnnKind::BendTable(t) => {
                let bends: &[FlatBendLine] = d
                    .view(t.view)
                    .and_then(|v| source_projection(d, self.input.projections, v))
                    .map_or(&[], |p| p.bends.as_slice());
                let rows = crate::bends::rows(bends);
                let fs = self.styles().font(role::TEXT);
                let fnt = font();
                let size = fnt.size_for_cap_height(fs.height);
                let table = crate::bends::table(&rows, sh(t.at), size);
                let line = self
                    .styles()
                    .line(a.line.as_deref().unwrap_or(role::ANNOTATION));
                // its view gone: an empty table, dashed
                let stale = d.view(t.view).is_none();
                for [p, q] in &table.lines {
                    let mut st = stroke(vec![*p, *q], &line, Ink::Annotation, owner);
                    if stale && let Item::Stroke(s) = &mut st {
                        s.dash = Some(vec![1.0, 1.0]);
                    }
                    self.items.push(st);
                }
                for (_, _, text, at) in &table.cells {
                    self.items
                        .push(text_item(text, *at, size, Ink::AnnotationText, owner));
                }
                info.text_box = Some(Bounds::new(table.min, table.max));
                info.text = Some(words::count_bend_else(rows.len()).to_string());
            }
            AnnKind::RevisionTable(t) => {
                let rows = crate::revisions::rows(&d.revisions, t);
                let fs = self.styles().font(role::TEXT);
                let size = font().size_for_cap_height(fs.height);
                let table = crate::revisions::table(&rows, t, sh(t.at), size);
                let line = self
                    .styles()
                    .line(a.line.as_deref().unwrap_or(role::ANNOTATION));
                for [p, q] in &table.lines {
                    self.items
                        .push(stroke(vec![*p, *q], &line, Ink::Annotation, owner));
                }
                for (r, _, text, at) in &table.cells {
                    let draft = *r > 0 && rows.get(r - 1).is_some_and(|x| x.draft);
                    let ink = if draft {
                        Ink::DraftText
                    } else {
                        Ink::AnnotationText
                    };
                    self.items.push(text_item(text, *at, size, ink, owner));
                }
                info.text_box = Some(Bounds::new(table.min, table.max));
            }
            AnnKind::RevisionCloud(c) => {
                if !self.revisions.shows(&c.of) {
                    return;
                }
                let line = self
                    .styles()
                    .line(a.line.as_deref().unwrap_or(role::ANNOTATION));
                let outline: Vec<P2> = c.outline.iter().map(|p| sh(*p)).collect();
                for (center, radius, start, sweep) in crate::revisions::bumps(&outline) {
                    self.items.push(Item::Stroke(Stroke {
                        points: geom::arc_points(center, radius, start, sweep, PAPER_TOL),
                        exact: Some(Exact::Arc {
                            center,
                            radius,
                            start,
                            sweep,
                        }),
                        width: line.width,
                        dash: None,
                        ink: Ink::Revision,
                        owner,
                        color: line.rgb(),
                    }));
                }
            }
            AnnKind::RevisionMark(m) => {
                if !self.revisions.shows(&m.of) {
                    return;
                }
                let letter = self.revisions.letter(&m.of);
                let fs = self.styles().font(role::TEXT);
                let size = font().size_for_cap_height(fs.height);
                let ([p, q, r], text_at) = crate::revisions::mark(letter, sh(m.at), size);
                let line = self
                    .styles()
                    .line(a.line.as_deref().unwrap_or(role::ANNOTATION));
                self.items
                    .push(stroke(vec![p, q, r, p], &line, Ink::Revision, owner));
                self.items
                    .push(text_item(letter, text_at, size, Ink::Revision, owner));
                info.text_box = Some(Bounds::of([p, q, r]));
                info.text = Some(letter.to_owned());
            }
            AnnKind::Symbol(s) => match self.symbol(s, a, view, &r, &mut info) {
                Some(l) => lost |= l,
                // what it is on is hidden: so is it
                None => return,
            },
            AnnKind::Balloon(b) => {
                let (Some(x), Some(v)) = (xform, view) else {
                    return;
                };
                let comps = d
                    .model(v.model)
                    .map(|m| m.components.as_slice())
                    .unwrap_or_default();
                let item = crate::bom::item_of(comps, &b.component);
                lost |= item.is_none() || self.component_hidden(&b.component, view);
                // the tip follows its component's edge in the view
                let tip = match (&b.element, source_projection(d, self.input.projections, v)) {
                    (Some(e), Some(p)) => p
                        .curves
                        .iter()
                        .filter(|c| {
                            c.component.as_ref() == Some(&b.component)
                                && c.source.as_ref() == Some(e)
                        })
                        .flat_map(|c| {
                            let pts = geom::flatten(&c.curve, 0.05 / x.scale.max(1e-9));
                            pts.windows(2)
                                .map(|w| geom::closest_on_segment(b.tip, w[0], w[1]).0)
                                .collect::<Vec<_>>()
                        })
                        .min_by(|p, q| geom::dist(*p, b.tip).total_cmp(&geom::dist(*q, b.tip)))
                        .unwrap_or(b.tip),
                    _ => b.tip,
                };
                let fs = self.styles().font(role::TEXT);
                let fnt = font();
                let size = fnt.size_for_cap_height(fs.height);
                let text = item.map(|n| n.to_string()).unwrap_or_else(|| "?".into());
                let views = &self.placed.unwrap_or(&self.layout).views;
                let c = views
                    .get(&v.id)
                    .map_or_else(|| x.to_sheet(b.at), |i| i.balloon_at(b));
                let w = fnt.width(&text, size);
                let radius = (w / 2.0 + fnt.cap_height(size) * 0.9).max(fnt.cap_height(size) * 1.6);
                let line = self
                    .styles()
                    .line(a.line.as_deref().unwrap_or(role::ANNOTATION));
                let ink = if lost { Ink::Lost } else { Ink::Annotation };
                self.items.push(Item::Stroke(Stroke {
                    points: geom::arc_points(c, radius, 0.0, TAU, PAPER_TOL),
                    exact: Some(Exact::Circle { center: c, radius }),
                    width: line.width,
                    dash: lost.then(|| vec![1.5, 1.0]),
                    ink,
                    owner,
                    color: line.rgb(),
                }));
                self.items.push(text_item(
                    &text,
                    [c[0] - w / 2.0, c[1] + fnt.cap_height(size) / 2.0],
                    size,
                    if lost { Ink::Lost } else { Ink::AnnotationText },
                    owner,
                ));
                let t = x.to_sheet(tip);
                let to = geom::sub(t, c);
                if geom::len(to) > radius + 0.5 {
                    let attach = geom::add(c, geom::mul(geom::norm(to), radius));
                    let pen = Pen {
                        dim: self.styles().default_dim(),
                        line: line.clone(),
                        ink_line: ink,
                        ink_text: Ink::AnnotationText,
                        owner,
                        dash: None,
                    };
                    // on an edge an arrow, on a face a dot
                    let arrow = b
                        .element
                        .as_ref()
                        .is_some_and(|e| e.as_str().starts_with("Edge"));
                    self.items
                        .extend(dims::leader(&pen, attach, attach, t, arrow));
                    info.leaders.push((t, attach));
                }
                info.text = Some(text);
                info.point = Some(c);
            }
            AnnKind::Intersection { .. } => {
                let (Some(x), Some(v)) = (xform, view) else {
                    return;
                };
                match self.intersection(a, v, true) {
                    Some((p, l, lines)) => {
                        lost |= l;
                        let thin = self
                            .styles()
                            .line(a.line.as_deref().unwrap_or(role::ANNOTATION));
                        let ink = if lost { Ink::Lost } else { Ink::Thin };
                        let at = x.to_sheet(p);
                        // each edge carried on to where they meet, from its
                        // nearer end, a gap off it (the drafting virtual
                        // sharp), and a small cross at the point
                        for (e1, e2) in lines {
                            let (s1, s2) = (x.to_sheet(e1), x.to_sheet(e2));
                            let near = if geom::dist(s1, at) < geom::dist(s2, at) {
                                s1
                            } else {
                                s2
                            };
                            let l = geom::dist(near, at);
                            if l > 1.0 {
                                let u = geom::norm(geom::sub(at, near));
                                self.items.push(stroke(
                                    vec![
                                        geom::add(near, geom::mul(u, 1.0)),
                                        geom::add(at, geom::mul(u, 1.5)),
                                    ],
                                    &thin,
                                    ink,
                                    owner,
                                ));
                            }
                        }
                        let k = 1.2;
                        self.items.push(stroke(
                            vec![[at[0] - k, at[1] - k], [at[0] + k, at[1] + k]],
                            &thin,
                            ink,
                            owner,
                        ));
                        self.items.push(stroke(
                            vec![[at[0] - k, at[1] + k], [at[0] + k, at[1] - k]],
                            &thin,
                            ink,
                            owner,
                        ));
                        info.point = Some(at);
                    }
                    None => lost = true,
                }
            }
        }
        for it in &self.items[start..] {
            info.bounds = info.bounds.union(&it.bounds());
        }
        info.lost = lost;
        info.state_hides = lost
            && match &a.kind {
                AnnKind::Balloon(b) => self.component_hidden(&b.component, view),
                _ => a.anchors().iter().any(|x| self.hidden_in_state(x, view)),
            };
        self.layout.annotations.insert(a.id, info);
    }
}

/// Where a symbol meets what it is on (sheet mm).
struct Foot {
    at: P2,
    /// Square to the edge there; none: a point.
    normal: Option<P2>,
    /// It follows the model.
    model: bool,
    lost: bool,
    /// The edge's end it is carried on from, past it.
    beyond: Option<P2>,
}

impl Ctx<'_> {
    /// Where `tip` is. `slide`: the edge's point nearest here rather than
    /// the one picked, for a symbol that sits on the edge itself.
    fn foot(&self, tip: &Tip, a: &Annotation, view: Option<&View>, slide: Option<P2>) -> Foot {
        let d = self.d;
        let sh = |p: P2| to_sheet(d, a.placement, p);
        let picked = sh(tip.at());
        let mut out = Foot {
            at: picked,
            normal: None,
            model: false,
            lost: false,
            beyond: None,
        };
        let Tip::Model { anchor, .. } = tip else {
            return out;
        };
        out.model = true;
        let near = slide.unwrap_or(picked);
        let found = view.zip(self.anchor_geometry(anchor, view));
        let Some((v, (g, lost))) = found else {
            out.lost = true;
            return out;
        };
        out.lost = lost;
        let frame = d.view_frame(v.id);
        if let ElementGeometry::Curve { points } = &g
            && anchor.at == AnchorAt::Whole
        {
            let pts: Vec<P2> = points.iter().map(|p| sh(frame.map(*p))).collect();
            let best = pts
                .windows(2)
                .map(|w| (geom::closest_on_segment(near, w[0], w[1]).0, w))
                .min_by(|p, q| geom::dist(p.0, near).total_cmp(&geom::dist(q.0, near)));
            if let Some((p, w)) = best {
                out.at = p;
                out.normal = Some(geom::perp(geom::norm(geom::sub(w[1], w[0]))));
            }
            return out;
        }
        match seen(&frame, &g, anchor.at).map(|s| s.0) {
            Some(Seen::Line(p, q)) => {
                let (p, q) = (sh(p), sh(q));
                let l = geom::dist(p, q);
                if l < 1e-9 {
                    out.at = p;
                    return out;
                }
                let u = geom::norm(geom::sub(q, p));
                let along = geom::dot(geom::sub(near, p), u);
                out.at = geom::add(p, geom::mul(u, along));
                out.normal = Some(geom::perp(u));
                // a plane's stand-in line has no ends
                if !matches!(g, ElementGeometry::Plane { .. }) {
                    if along < -1e-6 {
                        out.beyond = Some(p);
                    } else if along > l + 1e-6 {
                        out.beyond = Some(q);
                    }
                }
            }
            Some(Seen::Circle { center, .. }) => {
                let on = seen(&frame, &g, anchor.at)
                    .map(|s| s.0.closest_to(from_sheet(d, a.placement, near)))
                    .unwrap_or(center);
                out.at = sh(on);
                let n = geom::sub(out.at, sh(center));
                if geom::len(n) > 1e-9 {
                    out.normal = Some(geom::norm(n));
                }
            }
            Some(Seen::Point(p)) => out.at = sh(p),
            None => out.lost = true,
        }
        out
    }

    /// A symbol, laid out. `None`: it is on an annotation that is not shown.
    /// Else whether something it is on is lost.
    fn symbol(
        &mut self,
        s: &crate::symbols::Symbol,
        a: &Annotation,
        view: Option<&View>,
        r: &Resolver,
        info: &mut AnnInfo,
    ) -> Option<bool> {
        use crate::symbols::{self as sy, On, What};
        let d = self.d;
        let owner = Owner::Annotation(a.id);
        let form = s.form.unwrap_or(sy::Form::of(d.settings.standard));
        // its words with their variables filled in
        let mut said = s.clone();
        for t in said.what.texts_mut() {
            let out = r.render(t);
            for p in &out.problems {
                self.layout.problems.push((owner, p.to_string()));
            }
            *t = out.text;
        }
        let dim = self.styles().default_dim();
        let line = self
            .styles()
            .line(a.line.as_deref().unwrap_or(role::ANNOTATION));
        let h = dim.text_height;
        let host = match &s.on {
            On::Tip(_) => None,
            On::Annotation(id) => Some(
                self.layout
                    .annotations
                    .get(id)
                    .or_else(|| self.placed?.annotations.get(id))?
                    .clone(),
            ),
        };
        let at = match &host {
            Some(i) => geom::add(sy::home(&said.what, i, h), s.at),
            None => to_sheet(d, a.placement, s.at),
        };
        let mut lost = false;
        // leaders: from where on the symbol, its bend, and to what
        let mut leaders: Vec<(P2, P2, Foot)> = Vec::new();
        let mut carried: Vec<Foot> = Vec::new();
        // the picture, and the way it is turned (its text's direction)
        let mut turn: P2 = [1.0, 0.0];
        let tips: Vec<&Tip> = s.tips().collect();
        let picture = match &said.what {
            What::Tolerance(t) => {
                let pic = sy::tolerance(t, form, h);
                let pic = pic.moved(at);
                let b = pic.frame.unwrap_or(Bounds::new(at, at));
                for tip in &tips {
                    let f = self.foot(tip, a, view, None);
                    let left = f.at[0] < b.center()[0];
                    let from = if left {
                        [b.min[0], b.min[1] + h]
                    } else {
                        let row = sy::longest_row(t, form, h) as f64;
                        [b.max[0], b.min[1] + (2.0 * row + 1.0) * h]
                    };
                    let out = if left { -1.5 * h } else { 1.5 * h };
                    let bend = tip
                        .bend()
                        .map_or([from[0] + out, from[1]], |p| to_sheet(d, a.placement, p));
                    leaders.push((from, bend, f));
                }
                info.text_box = Some(b);
                pic
            }
            What::Datum { letter } => {
                let pic = match (&host, &s.on) {
                    (Some(i), _) => {
                        // in line with a dimension, at the end nearer; else
                        // under (or over) a tolerance frame
                        let (base, out) = match i.ends {
                            Some([p, q]) => {
                                let (e, o) = if geom::dist(at, p) < geom::dist(at, q) {
                                    (p, q)
                                } else {
                                    (q, p)
                                };
                                (e, geom::norm(geom::sub(e, o)))
                            }
                            None => {
                                let b = i.text_box.unwrap_or(i.bounds);
                                let x = at[0].clamp(
                                    b.min[0] + h.min(b.size()[0] / 2.0),
                                    b.max[0] - h.min(b.size()[0] / 2.0),
                                );
                                if at[1] < b.min[1] {
                                    ([x, b.min[1]], [0.0, -1.0])
                                } else {
                                    ([x, b.max[1]], [0.0, 1.0])
                                }
                            }
                        };
                        let off = geom::dot(geom::sub(at, base), out);
                        sy::datum(base, out, off, letter, h)
                    }
                    (None, On::Tip(tip)) => {
                        let f = self.foot(tip, a, view, Some(at));
                        let to = geom::sub(at, f.at);
                        // a point has no way out of its own
                        let out = match f.normal {
                            Some(n) if geom::dot(n, to) < 0.0 => geom::mul(n, -1.0),
                            Some(n) => n,
                            None if geom::len(to) > 1e-6 => geom::norm(to),
                            None => [0.0, 1.0],
                        };
                        let pic = sy::datum(f.at, out, geom::dot(to, out), letter, h);
                        lost |= f.lost;
                        carried.push(f);
                        pic
                    }
                    (None, On::Annotation(_)) => return None,
                };
                info.text_box = pic.frame;
                pic
            }
            What::Weld(w) => {
                let f = tips.first().map(|t| self.foot(t, a, view, None));
                let flip = f.as_ref().is_some_and(|f| f.at[0] > at[0]);
                let pic = sy::weld(w, form, h, flip).moved(at);
                for tip in &tips {
                    leaders.push((at, at, self.foot(tip, a, view, None)));
                }
                info.text_box = pic.frame;
                pic
            }
            What::Finish(x) => {
                let pic = sy::finish(x, form, h);
                let place = match (&host, &s.on) {
                    (Some(_), _) => at,
                    (None, On::Tip(tip)) => {
                        let f = self.foot(tip, a, view, Some(at));
                        let to = geom::sub(at, f.at);
                        let near = geom::len(to) < 3.0 * h;
                        let up = f.normal.map(|n| {
                            if geom::dot(n, to) < 0.0 {
                                geom::mul(n, -1.0)
                            } else {
                                n
                            }
                        });
                        let free = !f.model;
                        // the way its text runs, standing on the edge
                        let along = up.map(|n| [-n[1], n[0]]);
                        match along {
                            Some(u) if near && dims::upright(u) == geom::norm(u) => {
                                turn = u;
                                let p = f.at;
                                lost |= f.lost;
                                carried.push(f);
                                p
                            }
                            // a point on a face it is put on
                            _ if free && near => {
                                carried.push(f);
                                at
                            }
                            // not read from the bottom or the right there, or
                            // away from the edge: upright, with a leader
                            _ => {
                                let f = self.foot(tip, a, view, None);
                                let tall = pic.frame.map_or(3.0 * h, |b| b.size()[1]);
                                let at = match up {
                                    // beside the way down to it, which its
                                    // leader takes
                                    Some(n) if near && n[1] > 0.0 => geom::add(
                                        geom::add(f.at, geom::mul(n, tall + 2.0 * h)),
                                        [3.0 * h, 0.0],
                                    ),
                                    Some(n) if near => geom::add(f.at, geom::mul(n, 3.0 * h)),
                                    _ => at,
                                };
                                let side = if f.at[0] < at[0] { -1.0 } else { 1.0 };
                                let from = [at[0] - side * 0.9 * h, at[1]];
                                leaders.push((from, [at[0] + side * 1.4 * h, at[1]], f));
                                at
                            }
                        }
                    }
                    (None, On::Annotation(_)) => return None,
                };
                for tip in &s.more {
                    let f = self.foot(tip, a, view, None);
                    leaders.push((place, place, f));
                }
                let n = geom::perp(turn);
                let map =
                    |p: P2| geom::add(place, geom::add(geom::mul(turn, p[0]), geom::mul(n, p[1])));
                info.text_box = pic.frame.map(|b| Bounds::of(b.corners().map(map)));
                sy::Picture {
                    prims: pic.prims.into_iter().map(|p| p.map(&map)).collect(),
                    frame: None,
                }
            }
        };
        for f in carried.iter().chain(leaders.iter().map(|l| &l.2)) {
            lost |= f.lost;
        }
        let ink = if lost || host.is_some_and(|h| h.lost) {
            Ink::Lost
        } else {
            Ink::Annotation
        };
        let pen = Pen {
            dim: dim.clone(),
            line: line.clone(),
            ink_line: ink,
            ink_text: Ink::AnnotationText,
            owner,
            dash: None,
        };
        for f in carried.iter().chain(leaders.iter().map(|l| &l.2)) {
            if let Some(end) = f.beyond {
                let u = geom::norm(geom::sub(f.at, end));
                let past = geom::add(f.at, geom::mul(u, dim.overshoot + 0.85 * h));
                let from = geom::add(end, geom::mul(u, dim.gap));
                self.items.push(stroke(vec![from, past], &line, ink, owner));
            }
        }
        for (from, bend, f) in &leaders {
            // onto a line an arrow, onto a face or a point in space a dot
            let arrow = f.model;
            info.leaders.push((f.at, *bend));
            self.items
                .extend(dims::leader(&pen, *from, *bend, f.at, arrow));
        }
        for p in picture.prims {
            self.items.push(match p {
                sy::Prim::Line(p) => stroke(p, &line, ink, owner),
                sy::Prim::Dashed(p) => {
                    let mut st = stroke(p, &line, ink, owner);
                    if let Item::Stroke(s) = &mut st {
                        s.dash = Some(vec![0.8 * h, 0.4 * h]);
                    }
                    st
                }
                sy::Prim::Fill(p) => Item::Fill(Fill {
                    rings: vec![p],
                    rule: FillRule::NonZero,
                    ink,
                    owner,
                    color: line.rgb(),
                }),
                sy::Prim::Text { text, at, size } => {
                    let mut item = text_item(
                        &text,
                        at,
                        size,
                        if ink == Ink::Lost {
                            Ink::Lost
                        } else {
                            Ink::AnnotationText
                        },
                        owner,
                    );
                    if let Item::Text(t) = &mut item {
                        t.dir = turn;
                    }
                    item
                }
            });
        }
        info.text = Some(said.said(form));
        Some(lost)
    }
}

fn cut_solid(cut: &style::Line) -> style::Line {
    let mut l = cut.clone();
    l.line_type = style::LineType::Continuous;
    l
}

/// A smooth curve through points (centripetal-free uniform Catmull-Rom),
/// for free splines.
pub fn catmull_rom(points: &[P2]) -> Vec<P2> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut out = Vec::new();
    let n = points.len();
    for i in 0..n - 1 {
        let p0 = points[i.saturating_sub(1)];
        let p1 = points[i];
        let p2 = points[i + 1];
        let p3 = points[(i + 2).min(n - 1)];
        let steps = 16;
        for s in 0..steps {
            let t = s as f64 / steps as f64;
            let t2 = t * t;
            let t3 = t2 * t;
            let f = |a: f64, b: f64, c: f64, d: f64| {
                0.5 * ((2.0 * b)
                    + (-a + c) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (-a + 3.0 * b - 3.0 * c + d) * t3)
            };
            out.push([f(p0[0], p1[0], p2[0], p3[0]), f(p0[1], p1[1], p2[1], p3[1])]);
        }
    }
    out.push(points[n - 1]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_title_block_value_goes_on_to_more_lines_before_it_is_too_small() {
        let f = font();
        let size = f.size_for_cap_height(2.5);
        assert_eq!(
            fitted("Steel", size, [45.0, 5.0]),
            (vec!["Steel".to_owned()], size)
        );
        let long = "Glass Fibre, Polycarbonate, ABS, Rubber, Aluminium, EPP Foam, Nylon, Steel";
        let (lines, small) = fitted(long, size, [45.0, 5.0]);
        assert!(lines.len() > 1, "{lines:?}");
        assert_eq!(lines.join(" "), long);
        assert!(small > size * 45.0 / f.width(long, size) * 1.1);
        for l in &lines {
            assert!(f.width(l, small) <= 45.0 + 1e-9, "{l}");
        }
        let tall = f.cap_height(small) * (1.0 + (lines.len() - 1) as f64 * FIELD_LINES);
        assert!(tall <= 5.0 + 1e-9);
        // one word cannot be broken: smaller
        assert_eq!(fitted(&"x".repeat(80), size, [45.0, 5.0]).0.len(), 1);
    }

    #[test]
    fn line_styles_go_on_an_edge_or_a_whole_view() {
        // The edge's own style over the view's over the
        // drawing's; a detail takes what it enlarges
        use crate::style::role;
        let (mut d, v) = drawing();
        let strokes = |d: &Drawing, view: ViewId| -> Vec<(String, bool)> {
            let l = lay(d, v, &BTreeMap::new());
            l.sheets[0]
                .items
                .iter()
                .filter_map(|i| match i {
                    Item::Stroke(s) => match s.owner {
                        Owner::Curve { view: w, curve } if w == view => {
                            Some((format!("{curve}"), s.dash.is_some()))
                        }
                        _ => None,
                    },
                    _ => None,
                })
                .collect()
        };
        let plain = strokes(&d, v);
        assert!(plain.iter().all(|(_, dashed)| !dashed), "{plain:?}");
        // the circle (Edge9) dashed alone
        d.view_mut(v)
            .unwrap()
            .edge_lines
            .insert("Edge9".into(), role::HIDDEN.into());
        let one = strokes(&d, v);
        assert_eq!(
            one.iter().filter(|(_, dashed)| *dashed).count(),
            1,
            "{one:?}"
        );
        // the whole view in centre lines, the circle keeping its own
        d.view_mut(v).unwrap().line = Some(role::CENTRE.into());
        let l = lay(&d, v, &BTreeMap::new());
        let widths: Vec<f64> = l.sheets[0]
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Stroke(s) if matches!(s.owner, Owner::Curve { .. }) => Some(s.width),
                _ => None,
            })
            .collect();
        let centre = d.styles.line(role::CENTRE).width;
        let hidden = d.styles.line(role::HIDDEN).width;
        assert_eq!(
            widths.iter().filter(|w| **w == hidden).count(),
            1,
            "{widths:?}"
        );
        assert!(
            widths.iter().filter(|w| **w == centre).count() >= 3,
            "{widths:?}"
        );
        // deleting the style sends both back to the drawing's
        d.clear_style(crate::style::StyleKind::Line, role::HIDDEN);
        assert!(d.view(v).unwrap().edge_lines.is_empty());
        assert_eq!(d.line_style_of(v, Some("Edge9")), Some(role::CENTRE));
    }

    #[test]
    fn a_dimensions_own_precision_keeps_its_zeros() {
        // The fin's 70° read 70 at any precision.
        let (d, _) = drawing();
        let style = d.styles.dim(&d.styles.dim_default);
        let angle = DimKind::Angle {
            reflex: false,
            sides: Default::default(),
        };
        let a = 70f64.to_radians();
        assert_eq!(format_value(&d, angle, a, None, &style), "70");
        assert_eq!(format_value(&d, angle, a, Some(2), &style), "70.00");
        let linear = DimKind::Linear {
            measure: crate::model::Measure::Auto,
        };
        assert_eq!(format_value(&d, linear, 40.0, Some(1), &style), "40.0");
        assert_eq!(format_value(&d, linear, 40.0, None, &style), "40");
    }

    /// Drawing Properties' Precision sets the decimals; a
    /// style that sets its own overrides it, a dimension's own both. An
    /// ANSI drawing shows inches to .123, its zeros kept (ASME Y14.5).
    #[test]
    fn precision_sets_the_decimals_and_ansi_shows_three() {
        let linear = DimKind::Linear {
            measure: crate::model::Measure::Auto,
        };
        let mut ansi = Drawing::new("Inch", "D2", Standard::Ansi);
        let style = ansi.styles.default_dim();
        assert_eq!(style.precision, None, "the drawing's");
        assert_eq!(format_value(&ansi, linear, 31.75, None, &style), "1.250");
        assert_eq!(format_value(&ansi, linear, 25.4, None, &style), "1.000");
        ansi.settings.precision = 2;
        assert_eq!(format_value(&ansi, linear, 31.75, None, &style), "1.25");
        let (mut iso, _) = drawing();
        let style = iso.styles.default_dim();
        assert_eq!(format_value(&iso, linear, 12.345, None, &style), "12.3");
        iso.settings.precision = 2;
        assert_eq!(format_value(&iso, linear, 12.345, None, &style), "12.35");
        assert_eq!(format_value(&iso, linear, 12.5, None, &style), "12.5");
        // a style that says its own decimals wins over the drawing's
        let name = iso.styles.dim_default.clone();
        if let Some(s) = iso.styles.dims.iter_mut().find(|s| s.name == name) {
            s.precision = Some(0);
        }
        let own = iso.styles.default_dim();
        assert_eq!(format_value(&iso, linear, 12.6, None, &own), "13");
        // and the dimension's own over both
        assert_eq!(format_value(&iso, linear, 12.5, Some(2), &own), "12.50");
    }

    /// A tolerance is in the drawing's units (kept in
    /// millimetres) and the dimension's decimals, more where it needs them;
    /// an angle's is degrees.
    #[test]
    fn tolerances_are_in_the_drawings_units_and_decimals() {
        let linear = DimKind::Linear {
            measure: crate::model::Measure::Auto,
        };
        let dim = |kind: DimKind, tolerance: Tolerance| Dimension {
            kind,
            anchors: Vec::new(),
            text_at: [0.0, 0.0],
            centred: false,
            beyond: None,
            text: String::new(),
            tolerance,
            align: TextAlign::Parallel,
            place: Default::default(),
            arrows_out: false,
            value_override: None,
            far_side: false,
            precision: None,
            style: None,
        };
        let text = |d: &Drawing, x: &Dimension, value: f64| {
            let style = d.styles.default_dim();
            let shown = format_value(d, x.kind, value, x.precision, &style);
            dimension_text(d, x, &shown, &style, &Resolver::new(d.settings.precision)).0
        };
        let ansi = Drawing::new("Inch", "D2", Standard::Ansi);
        let sym = dim(linear, Tolerance::Symmetric { value: 0.127 });
        assert_eq!(text(&ansi, &sym, 31.75), "1.250 ±0.005");
        let dev = dim(
            linear,
            Tolerance::Deviation {
                upper: 0.254,
                lower: 0.127,
            },
        );
        assert_eq!(text(&ansi, &dev, 31.75), "1.250 +0.010/−0.005");
        let (iso, _) = drawing();
        let sym = dim(linear, Tolerance::Symmetric { value: 0.05 });
        assert_eq!(text(&iso, &sym, 20.0), "20 ±0.05", "never rounded to 0.1");
        let dev = dim(
            linear,
            Tolerance::Deviation {
                upper: 0.1,
                lower: 0.05,
            },
        );
        assert_eq!(text(&iso, &dev, 20.0), "20 +0.10/−0.05");
        let angle = dim(
            DimKind::Angle {
                reflex: false,
                sides: Default::default(),
            },
            Tolerance::Symmetric { value: 0.5 },
        );
        assert_eq!(text(&ansi, &angle, 45f64.to_radians()), "45° ±0.5°");
    }

    #[test]
    fn a_views_sketch_draws_at_true_size_with_its_dimensions() {
        use crate::sketches::{DrawingSketch, SketchOf};
        use cad_protocol::sketch::{
            Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem,
            PointPos, SketchState,
        };
        let (mut d, v) = drawing();
        let state = SketchState {
            geometry: vec![
                GeometryItem {
                    id: GeoId(0),
                    geometry: Geometry::Line {
                        start: [0.0, 0.0],
                        end: [20.0, 0.0],
                    },
                    construction: false,
                },
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Line {
                        start: [0.0, 5.0],
                        end: [20.0, 5.0],
                    },
                    construction: true,
                },
            ],
            constraints: vec![Constraint {
                id: ConstraintId(0),
                kind: ConstraintKind::Distance,
                first: GeoRef {
                    geo: GeoId(0),
                    pos: PointPos::None,
                },
                second: None,
                third: None,
                value: Some(20.0),
                name: None,
                driving: true,
                active: true,
                label: None,
                expression: None,
            }],
            ..Default::default()
        };
        d.view_mut(v).unwrap().sketch = Some(DrawingSketch {
            state,
            ..Default::default()
        });
        d.view_mut(v).unwrap().scale =
            crate::model::ViewScale::Custom(crate::standard::Scale::new(2.0, 1.0));
        let l = lay(&d, v, &BTreeMap::new());
        let items = &l.sheets[0].items;
        let geo = |id: i32| {
            items
                .iter()
                .find_map(|i| match i {
                    Item::Stroke(s) if s.owner == Owner::SketchGeo(SketchOf::View(v), id) => {
                        Some(s.clone())
                    }
                    _ => None,
                })
                .unwrap()
        };
        // view origin at (100, 150), 2:1, y up in the view
        assert_eq!(geo(0).points.first().copied(), Some([100.0, 150.0]));
        assert_eq!(geo(0).points.last().copied(), Some([140.0, 150.0]));
        assert_eq!(geo(0).ink, Ink::Sketch);
        // construction in the Construction style
        assert_eq!(geo(1).ink, Ink::Thin);
        assert_eq!(geo(1).dash, d.styles.line(role::CONSTRUCTION).dash());
        // the dimension reads the true 20, in the drawing's style
        let text: Vec<&str> = items
            .iter()
            .filter_map(|i| match i {
                Item::Text(t) if t.owner == Owner::SketchDim(SketchOf::View(v), 0) => {
                    Some(t.text.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(text, vec!["20"]);
        // the view's box takes its sketch in
        assert!(l.views[&v].bounds.max[0] >= 140.0);
        // its look is a view dimension's: text, tolerance
        let sk = d.view_mut(v).unwrap().sketch.as_mut().unwrap();
        sk.looks.insert(
            0,
            crate::sketches::DimLook {
                text: "{{dim}} TYP".into(),
                tolerance: Tolerance::Symmetric { value: 0.1 },
                ..Default::default()
            },
        );
        let l = lay(&d, v, &BTreeMap::new());
        let text: Vec<String> = l.sheets[0]
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text(t) if t.owner == Owner::SketchDim(SketchOf::View(v), 0) => {
                    Some(t.text.clone())
                }
                _ => None,
            })
            .collect();
        let all = text.join(" ");
        assert!(all.contains("20 TYP") && all.contains('±'), "{all}");
    }

    #[test]
    fn a_line_styles_colour_reaches_the_lines_and_the_exports() {
        let (mut d, v) = drawing();
        if let Some(x) = d.styles.lines.iter_mut().find(|x| x.name == role::VISIBLE) {
            x.color = Some("#1565c0".into());
        }
        let l = lay(&d, v, &BTreeMap::new());
        let sheet = &l.sheets[0];
        let curve = sheet
            .items
            .iter()
            .find(|i| matches!(i.owner(), Owner::Curve { .. }))
            .expect("the view's lines");
        assert_eq!(curve.color(), Some([0x15, 0x65, 0xc0]));
        // in colour on paper; monochrome stays black
        let colour = crate::export::ExportOptions {
            monochrome: false,
            ..Default::default()
        };
        assert!(crate::export::svg::svg(sheet, &colour).contains("stroke=\"#1565c0\""));
        let mono = crate::export::svg::svg(sheet, &Default::default());
        assert!(!mono.contains("#1565c0"));
        // R12 DXF: the nearest colour index, blue
        let dxf = crate::export::dxf::dxf(std::slice::from_ref(sheet), &colour);
        assert!(
            dxf.contains("\n  8\nVISIBLE\n 62\n5\n"),
            "an entity on VISIBLE in blue"
        );
    }

    #[test]
    fn text_snaps_to_the_middle_or_the_bisector() {
        let along = TextCentre::Along {
            mid: [10.0, 0.0],
            dir: [1.0, 0.0],
            base: [10.0, -8.0],
        };
        assert_eq!(along.snap([11.0, 5.0], 2.0).unwrap().0, [10.0, 5.0]);
        assert!(along.snap([13.0, 5.0], 2.0).is_none());
        let bis = TextCentre::Bisector {
            vertex: [0.0, 0.0],
            angle: std::f64::consts::FRAC_PI_4,
        };
        let (at, _) = bis.snap(geom::polar([0.0, 0.0], 20.0, 0.8), 2.0).unwrap();
        assert!(
            geom::dist(
                at,
                geom::polar([0.0, 0.0], 20.0, std::f64::consts::FRAC_PI_4)
            ) < 1e-9
        );
        assert!(bis.snap(geom::polar([0.0, 0.0], 20.0, 1.2), 2.0).is_none());
    }
    use crate::model::{Anchor, Orient, TextAlign};
    use crate::standard::{Orientation, Paper, Standard};
    use cad_core::ids::ElementName;
    use cad_protocol::methods::drawing::ProjectedCurve;

    fn square_projection() -> ProjectResult {
        let l = |a: P2, b: P2, vis: bool| ProjectedCurve {
            curve: Curve2::Line { start: a, end: b },
            visible: vis,
            class: EdgeClass::Sharp,
            source: Some(ElementName("Edge1".into())),
            component: None,
            edge_on: false,
        };
        ProjectResult {
            hidden_left_out: false,
            revision: "r1".into(),
            curves: vec![
                l([0.0, 0.0], [40.0, 0.0], true),
                l([40.0, 0.0], [40.0, 20.0], true),
                l([40.0, 20.0], [0.0, 20.0], true),
                l([0.0, 20.0], [0.0, 0.0], true),
                l([10.0, 0.0], [10.0, 20.0], false),
                ProjectedCurve {
                    curve: Curve2::Circle {
                        center: [20.0, 10.0],
                        radius: 5.0,
                    },
                    visible: true,
                    class: EdgeClass::Sharp,
                    source: Some(ElementName("Edge9".into())),
                    component: None,
                    edge_on: false,
                },
            ],
            points: vec![],
            regions: vec![],
            bends: Vec::new(),
            bounds: [[0.0, 0.0], [40.0, 20.0]],
        }
    }

    fn drawing() -> (Drawing, ViewId) {
        let mut d = Drawing::new("Showcase", "D1", Standard::Iso);
        let m = d.add_model("Showcase", "Body".into());
        let s = d.add_sheet(Paper::A3, Orientation::Landscape, Some("iso".into()));
        let v = d.add_view(
            s,
            m,
            ViewKind::Model {
                orient: Orient::Front,
            },
            [100.0, 150.0],
        );
        (d, v)
    }

    fn lay(d: &Drawing, v: ViewId, refs: &BTreeMap<String, RefInfo>) -> Layout {
        let mut projections = BTreeMap::new();
        projections.insert(v, square_projection());
        layout(&Input {
            ghosts: &Default::default(),
            drawing: d,
            projections: &projections,
            refs,
            system: System {
                date: "2026-10-11".into(),
                time: "12:00".into(),
                file_name: "showcase.vola".into(),
            },
        })
    }

    fn front() -> (ViewFrame, ViewXform) {
        (
            ViewFrame {
                toward_viewer: [0.0, -1.0, 0.0],
                right: [1.0, 0.0, 0.0],
            },
            ViewXform {
                origin: [100.0, 100.0],
                scale: 1.0,
                turn: 0.0,
            },
        )
    }

    #[test]
    fn a_circle_seen_edge_on_measures_as_the_line_it_draws() {
        // a horizontal disc from the front: a line 50 long
        let (f, x) = front();
        let circle = |start, end| ElementGeometry::Circle {
            center: [30.0, 0.0, 5.0],
            axis: [0.0, 0.0, 1.0],
            radius: 25.0,
            start,
            end,
        };
        let linear = |g: ElementGeometry, m| {
            let Some(Measured::Linear { value, s1, s2, .. }) = measure(
                &f,
                &x,
                DimKind::Linear { measure: m },
                &[(g, AnchorAt::Whole)],
                [130.0, 120.0],
            ) else {
                panic!("a linear measure")
            };
            (value, s1, s2)
        };
        for m in [Measure::Auto, Measure::Horizontal, Measure::Aligned] {
            let (value, s1, s2) = linear(circle(None, None), m);
            assert!((value - 50.0).abs() < 1e-9, "{m:?}: {value}");
            assert!((geom::dist(s1, s2) - 50.0).abs() < 1e-9);
        }
        let (value, ..) = linear(circle(None, None), Measure::Vertical);
        assert!(value.abs() < 1e-9, "no height edge-on");
        // a quarter of it, +x round to +y: only what it spans
        let (value, ..) = linear(
            circle(Some([55.0, 0.0, 5.0]), Some([30.0, 25.0, 5.0])),
            Measure::Auto,
        );
        assert!((value - 25.0).abs() < 1e-9, "{value}");
        // seen face-on it is still a circle
        let top = ViewFrame {
            toward_viewer: [0.0, 0.0, 1.0],
            right: [1.0, 0.0, 0.0],
        };
        assert!(matches!(
            seen(&top, &circle(None, None), AnchorAt::Whole),
            Some((Seen::Circle { .. }, _))
        ));
    }

    /// A view turned is turned about the middle of what it draws, which
    /// stays where it was on the sheet (not about the model's origin, which
    /// swings a part modelled away from it across the sheet); a detail of
    /// it turns with it; a radius's arc in it is turned with it.
    #[test]
    fn a_view_turns_in_place_and_what_hangs_from_it_turns_with_it() {
        let (mut d, v) = drawing();
        let s = d.sheets[0].id;
        let m = d.models[0].id;
        let detail = d.add_view(
            s,
            m,
            ViewKind::Detail {
                parent: v,
                center: [20.0, 10.0],
                radius: 5.0,
            },
            [300.0, 100.0],
        );
        let l = lay(&d, v, &BTreeMap::new());
        let before = l.views[&v].bounds;
        turn_view(&mut d, v, 90.0, Some(before.center()));
        let l = lay(&d, v, &BTreeMap::new());
        let after = l.views[&v].bounds;
        let near = |a: P2, b: P2| geom::dist(a, b) < 1e-6;
        assert!(
            near(after.center(), before.center()),
            "{before:?} to {after:?}"
        );
        assert!(near(after.size(), [20.0, 40.0]), "{after:?}");
        let x = view_xform(&d, d.view(detail).unwrap());
        assert!(
            (x.turn - std::f64::consts::FRAC_PI_2).abs() < 1e-12,
            "{}",
            x.turn
        );
        // the middle of what it enlarges stays at its place
        assert!(near(x.to_sheet([20.0, 10.0]), [300.0, 100.0]));
        // a quarter arc, +x round to +z seen from the front: from 0 to 90
        // degrees in the view, so it starts at -90 on the sheet, and at
        // -180 turned a quarter turn
        let (f, mut x) = front();
        let arc = [(
            ElementGeometry::Circle {
                center: [0.0, 0.0, 0.0],
                axis: [0.0, -1.0, 0.0],
                radius: 10.0,
                start: Some([10.0, 0.0, 0.0]),
                end: Some([0.0, 0.0, 10.0]),
            },
            AnchorAt::Whole,
        )];
        let span = |x: &ViewXform| match measure(&f, x, DimKind::Radius, &arc, [120.0, 90.0]) {
            Some(Measured::Radial { span, .. }) => span.expect("an arc's span"),
            other => panic!("{other:?}"),
        };
        let quarter = std::f64::consts::FRAC_PI_2;
        let (start, sweep) = span(&x);
        assert!((start + quarter).abs() < 1e-9 && (sweep - quarter).abs() < 1e-9);
        x.turn = quarter;
        let (start, sweep) = span(&x);
        let start = geom::wrap_pi(start);
        assert!(
            (start.abs() - 2.0 * quarter).abs() < 1e-9 && (sweep - quarter).abs() < 1e-9,
            "turned: {start} {sweep}"
        );
    }

    /// In a view turned a quarter turn, Horizontal measures across the
    /// sheet, which is the view's height, and Vertical down it: two points 30 apart along x and 20 along z, seen
    /// from the front.
    #[test]
    fn a_turned_views_horizontal_and_vertical_are_the_sheets() {
        let (f, mut x) = front();
        let points = [
            (
                ElementGeometry::Point {
                    at: [0.0, 0.0, 0.0],
                },
                AnchorAt::Whole,
            ),
            (
                ElementGeometry::Point {
                    at: [30.0, 0.0, 20.0],
                },
                AnchorAt::Whole,
            ),
        ];
        let value = |x: &ViewXform, m| {
            let Some(Measured::Linear { value, .. }) = measure(
                &f,
                x,
                DimKind::Linear { measure: m },
                &points,
                [140.0, 60.0],
            ) else {
                panic!("a linear measure")
            };
            value
        };
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(near(value(&x, Measure::Horizontal), 30.0));
        assert!(near(value(&x, Measure::Vertical), 20.0));
        x.turn = std::f64::consts::FRAC_PI_2;
        let (h, v) = (value(&x, Measure::Horizontal), value(&x, Measure::Vertical));
        assert!(
            near(h, 20.0) && near(v, 30.0),
            "turned: {h} across, {v} down"
        );
    }

    #[test]
    fn a_point_to_a_line_measures_to_the_foot() {
        let (f, x) = front();
        let pt = ElementGeometry::Point {
            at: [10.0, 0.0, 5.0],
        };
        let line = ElementGeometry::Line {
            start: [0.0, 0.0, 0.0],
            end: [20.0, 0.0, 0.0],
        };
        let m = measure(
            &f,
            &x,
            DimKind::Linear {
                measure: Measure::Auto,
            },
            &[(pt, AnchorAt::Whole), (line, AnchorAt::Whole)],
            [130.0, 97.0],
        )
        .unwrap();
        let Measured::Linear { s1, s2, value, .. } = m else {
            panic!()
        };
        assert!((value - 5.0).abs() < 1e-9);
        // the text past the line's end: the line's extension from its end,
        // never along it from under the point
        assert_eq!((s1, s2), ([110.0, 95.0], [120.0, 100.0]));
    }

    #[test]
    fn parallel_edges_keep_their_feet_on_the_edges() {
        let (f, x) = front();
        let l = |z: f64| ElementGeometry::Line {
            start: [0.0, 0.0, z],
            end: [10.0, 0.0, z],
        };
        // the text well past the edges' ends
        let m = measure(
            &f,
            &x,
            DimKind::Linear {
                measure: Measure::Auto,
            },
            &[(l(0.0), AnchorAt::Whole), (l(5.0), AnchorAt::Whole)],
            [140.0, 97.0],
        )
        .unwrap();
        let Measured::Linear { s1, s2, value, .. } = m else {
            panic!()
        };
        assert!((value - 5.0).abs() < 1e-9);
        assert_eq!((s1[0], s2[0]), (110.0, 110.0), "on the edges' ends");
    }

    #[test]
    fn what_the_outliner_hides_is_not_laid_out() {
        let (mut d, v) = drawing();
        let s = d.sheets[0].id;
        let n = d.add_annotation(
            Placement::Sheet(s),
            AnnKind::Note(crate::model::Note {
                text: "A note".into(),
                at: [10.0, 10.0],
                ..Default::default()
            }),
        );
        d.set_hidden(Node::View(v), true);
        d.set_hidden(Node::Ann(n), true);
        let l = lay(&d, v, &BTreeMap::new());
        assert!(!l.views.contains_key(&v));
        let owners: Vec<_> = l.sheets[0].items.iter().map(|i| i.owner()).collect();
        assert!(
            !owners
                .iter()
                .any(|o| o.view() == Some(v) || *o == Owner::Annotation(n))
        );
        d.set_hidden(Node::View(v), false);
        assert!(lay(&d, v, &BTreeMap::new()).views.contains_key(&v));
    }

    /// A view turned a quarter turn lies on the sheet turned: the 40 x 20
    /// rectangle stands 20 wide and 40 tall, its circle's middle turned
    /// with it, and the line of a section cut from it turns with it, its
    /// letters beside its turned ends. Views did not turn.
    #[test]
    fn a_turned_view_and_its_section_line_turn_on_the_sheet() {
        let (mut d, v) = drawing();
        let s = d.sheets[0].id;
        let m = d.models[0].id;
        let sec = d.add_view(
            s,
            m,
            ViewKind::Section {
                parent: v,
                a: [-5.0, 10.0],
                b: [45.0, 10.0],
                flip: false,
            },
            [300.0, 150.0],
        );
        d.view_mut(sec).unwrap().aligned = false;
        let span = |l: &Layout, owner: Owner, ink: Ink| {
            let pts: Vec<P2> = l.sheets[0]
                .items
                .iter()
                .filter(|i| i.owner() == owner && i.ink() == ink)
                .filter_map(|i| match i {
                    Item::Stroke(st) => Some(st.points.clone()),
                    _ => None,
                })
                .flatten()
                .collect();
            let b = pts
                .iter()
                .fold(Bounds::EMPTY, |acc, p| acc.union(&Bounds::new(*p, *p)));
            [b.max[0] - b.min[0], b.max[1] - b.min[1]]
        };
        let near = |a: f64, b: f64| (a - b).abs() < 0.5;
        let size = |l: &Layout| {
            let b = l.views[&v].bounds;
            [b.max[0] - b.min[0], b.max[1] - b.min[1]]
        };
        let l = lay(&d, v, &BTreeMap::new());
        let [w, h] = size(&l);
        assert!(near(w, 40.0) && near(h, 20.0), "as drawn: {w} x {h}");
        let [cw, ch] = span(&l, Owner::Callout(sec), Ink::Callout);
        // its arrows stand off it
        assert!(
            cw > 40.0 && ch < 10.0,
            "the section line across: {cw} x {ch}"
        );
        d.view_mut(v).unwrap().turn = 90.0;
        let l = lay(&d, v, &BTreeMap::new());
        let [w, h] = size(&l);
        assert!(near(w, 20.0) && near(h, 40.0), "turned: {w} x {h}");
        // the circle's middle, (20, 10) in the view, at (-10, 20) turned:
        // left of the view's origin by 10 and up the sheet by 20
        let circle = l.sheets[0].items.iter().find_map(|i| match i {
            Item::Stroke(Stroke {
                exact: Some(Exact::Circle { center, .. }),
                owner: Owner::Curve { .. },
                ..
            }) => Some(*center),
            _ => None,
        });
        let c = circle.expect("its circle");
        assert!(near(c[0], 90.0) && near(c[1], 130.0), "{c:?}");
        let [cw, ch] = span(&l, Owner::Callout(sec), Ink::Callout);
        assert!(
            cw < 10.0 && ch > 40.0,
            "the section line turned with it: {cw} x {ch}"
        );
    }

    #[test]
    fn views_draw_their_curves_on_the_sheet() {
        let (mut d, v) = drawing();
        let l = lay(&d, v, &BTreeMap::new());
        let info = &l.views[&v];
        assert!(info.ready);
        assert_eq!(info.bounds.min, [100.0, 130.0]);
        assert_eq!(info.bounds.max, [140.0, 150.0]);
        let curves = l.sheets[0]
            .items
            .iter()
            .filter(|i| matches!(i.owner(), Owner::Curve { .. }))
            .count();
        assert_eq!(curves, 5); // the hidden edge is removed
        d.view_mut(v).unwrap().hidden_lines = HiddenLines::Visible;
        let l = lay(&d, v, &BTreeMap::new());
        let hidden: Vec<_> = l.sheets[0]
            .items
            .iter()
            .filter(|i| i.ink() == Ink::Hidden)
            .collect();
        assert_eq!(hidden.len(), 1);
        let Item::Stroke(h) = hidden[0] else { panic!() };
        assert!(h.dash.is_some());
        // drawn first, under the visible lines
        let curves: Vec<Ink> = l.sheets[0]
            .items
            .iter()
            .filter(|i| matches!(i.owner(), Owner::Curve { .. }))
            .map(|i| i.ink())
            .collect();
        assert_eq!(curves[0], Ink::Hidden, "{curves:?}");
        // the circle keeps its exact shape for exports
        assert!(l.sheets[0].items.iter().any(|i| matches!(i, Item::Stroke(Stroke { exact: Some(Exact::Circle { radius, .. }), .. }) if (*radius - 5.0).abs() < 1e-9)));
    }

    #[test]
    fn the_title_block_fills_itself() {
        let (mut d, v) = drawing();
        d.models[0]
            .properties
            .insert("part_number".into(), "PAL-0001".into());
        let l = lay(&d, v, &BTreeMap::new());
        let texts: Vec<String> = l.sheets[0]
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text(t) if matches!(t.owner, Owner::Format(_)) => Some(t.text.clone()),
                _ => None,
            })
            .collect();
        for want in [
            "Showcase",
            "PAL-0001",
            "1:1",
            "1 / 1",
            "2026-10-11",
            "TITLE",
        ] {
            assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
        }
        assert!(l.problems.is_empty(), "{:?}", l.problems);
    }

    /// The title block's MATERIAL, MASS and PART NO. read
    /// what the part says of itself (its bodies' materials, its mass as
    /// weighed, its part number), live; a value typed for the part in the
    /// drawing wins, and one cleared goes back to the part's.
    #[test]
    fn the_title_block_reads_material_mass_and_number_from_the_part() {
        use crate::model::PartName;
        use crate::vars::Value;
        let (mut d, v) = drawing();
        let texts = |d: &Drawing| -> Vec<String> {
            lay(d, v, &BTreeMap::new()).sheets[0]
                .items
                .iter()
                .filter_map(|i| match i {
                    Item::Text(t) if matches!(t.owner, Owner::Format(_)) => Some(t.text.clone()),
                    _ => None,
                })
                .collect()
        };
        let blank = texts(&d);
        assert!(!blank.iter().any(|t| t.contains("Steel")), "{blank:?}");
        let name = |n: &str, v: &str| PartName {
            name: n.into(),
            value: Value::Text(v.into()),
            description: String::new(),
            former: false,
        };
        d.models[0].part_names = vec![
            name("material", "Steel, Aluminium 6061-T6"),
            name("mass", "182.4 g"),
            name("part_number", "PL-1001"),
        ];
        let read = texts(&d);
        for want in ["Steel, Aluminium 6061-T6", "182.4 g", "PL-1001"] {
            assert!(read.iter().any(|t| t == want), "{want} in {read:?}");
        }
        // typed in the drawing, it wins; cleared, the part's is back
        d.models[0]
            .properties
            .insert("mass".into(), "0.2 kg (approx.)".into());
        let typed = texts(&d);
        assert!(typed.iter().any(|t| t == "0.2 kg (approx.)"), "{typed:?}");
        assert!(!typed.iter().any(|t| t == "182.4 g"), "{typed:?}");
        d.models[0].properties.remove("mass");
        assert!(texts(&d).iter().any(|t| t == "182.4 g"));
    }

    fn line_ref(name: &str, a: [f64; 3], b: [f64; 3]) -> (Anchor, RefInfo) {
        (
            Anchor {
                reference: name.into(),
                element: ElementName("Edge1".into()),
                at: AnchorAt::Whole,
                last: Some(ElementGeometry::Line { start: a, end: b }),
                component: None,
                hole: None,
            },
            RefInfo {
                state: RefState::Ok,
                geometry: Some(ElementGeometry::Line { start: a, end: b }),
                candidates: vec![],
                body: None,
                hole: None,
            },
        )
    }

    #[test]
    fn a_leader_on_an_edge_follows_the_edge() {
        let (mut d, v) = drawing();
        let (anchor, info) = line_ref("D1:1", [0.0, 0.0, 0.0], [40.0, 0.0, 0.0]);
        let mut refs = BTreeMap::new();
        refs.insert("D1:1".to_string(), info);
        let n = d.add_annotation(
            Placement::View(v),
            AnnKind::Note(crate::model::Note {
                at: [60.0, 30.0],
                text: "EDGE".into(),
                leaders: vec![Tip::Model {
                    anchor,
                    at: [10.0, 0.0],
                    bend: None,
                }],
                border: false,
                style: None,
                ..Default::default()
            }),
        );
        let tip_on = |l: &Layout, y: f64| {
            let want = to_sheet(&d, Placement::View(v), [10.0, y]);
            l.sheets[0].items.iter().any(|i| {
                i.owner() == Owner::Annotation(n)
                    && match i {
                        Item::Fill(f) => f.rings[0].iter().any(|p| geom::dist(*p, want) < 1e-6),
                        _ => false,
                    }
            })
        };
        assert!(tip_on(&lay(&d, v, &refs), 0.0));
        // the part changes: the edge is 4 mm higher, and so is the arrow
        refs.get_mut("D1:1").unwrap().geometry = Some(ElementGeometry::Line {
            start: [0.0, 0.0, 4.0],
            end: [40.0, 0.0, 4.0],
        });
        assert!(tip_on(&lay(&d, v, &refs), 4.0));
    }

    /// An extension line starts off the view's lines it
    /// would lie on: from a rectangle's top corner down past its bottom it
    /// starts at the bottom corner, a side in two followed on; going up,
    /// away from the side, it stays; a line across it is not one it lies on.
    /// A hidden line counts only where the view shows hidden lines.
    #[test]
    fn an_extension_line_starts_off_the_view_lines_it_would_lie_on() {
        let lines = [
            ([0.0, 0.0], [40.0, 0.0]),
            ([40.0, 0.0], [40.0, 20.0]),
            ([0.0, 20.0], [0.0, 8.0]),
            ([0.0, 8.0], [0.0, 0.0]),
        ];
        let at = |p: P2, q: P2, want: P2| {
            let got = off_lines(p, q, &lines);
            assert!(geom::dist(got, want) < 1e-9, "{p:?} to {q:?}: {got:?}");
        };
        at([0.0, 20.0], [0.0, -10.0], [0.0, 0.0]);
        at([40.0, 20.0], [40.0, -10.0], [40.0, 0.0]);
        at([0.0, 20.0], [0.0, 30.0], [0.0, 20.0]);
        at([20.0, 0.0], [20.0, -10.0], [20.0, 0.0]);
        let (mut d, v) = drawing();
        let p = square_projection();
        let x = view_xform(&d, d.view(v).unwrap());
        d.view_mut(v).unwrap().hidden_lines = HiddenLines::Removed;
        let shown = drawn_lines(&p, d.view(v).unwrap(), &x).len();
        assert_eq!(shown, 4, "the square's sides, not its circle");
        d.view_mut(v).unwrap().hidden_lines = HiddenLines::Visible;
        assert_eq!(
            drawn_lines(&p, d.view(v).unwrap(), &x).len(),
            shown + 1,
            "and its hidden line"
        );
    }

    #[test]
    fn dimensions_measure_the_model_and_follow_it() {
        let (mut d, v) = drawing();
        let (anchor, info) = line_ref("D1:1", [0.0, 0.0, 0.0], [40.0, 0.0, 0.0]);
        let mut refs = BTreeMap::new();
        refs.insert("D1:1".to_string(), info);
        let a = d.add_annotation(
            Placement::View(v),
            AnnKind::Dimension(Dimension {
                kind: DimKind::Linear {
                    measure: Measure::Horizontal,
                },
                anchors: vec![anchor],
                text_at: [20.0, -10.0],
                centred: false,
                beyond: None,
                text: String::new(),
                tolerance: Tolerance::None,
                align: TextAlign::Parallel,
                place: Default::default(),
                arrows_out: false,
                value_override: None,
                far_side: false,
                precision: None,
                style: None,
            }),
        );
        let l = lay(&d, v, &refs);
        assert_eq!(l.annotations[&a].text.as_deref(), Some("40"));
        assert!(!l.annotations[&a].lost);
        // the model changes: the value follows
        refs.get_mut("D1:1").unwrap().geometry = Some(ElementGeometry::Line {
            start: [0.0, 0.0, 0.0],
            end: [52.5, 0.0, 0.0],
        });
        let l = lay(&d, v, &refs);
        assert_eq!(l.annotations[&a].text.as_deref(), Some("52.5"));
        // lost: drawn from the last geometry, flagged
        refs.get_mut("D1:1").unwrap().state = RefState::Lost;
        let l = lay(&d, v, &refs);
        assert!(l.annotations[&a].lost);
        assert_eq!(l.annotations[&a].text.as_deref(), Some("40"));
        assert!(l.sheets[0].items.iter().any(|i| i.ink() == Ink::Lost));
        // a view's scale changes the drawing, not the value
        refs.get_mut("D1:1").unwrap().state = RefState::Ok;
        d.view_mut(v).unwrap().scale =
            crate::model::ViewScale::Custom(crate::standard::Scale::new(1.0, 2.0));
        let l = lay(&d, v, &refs);
        assert_eq!(l.annotations[&a].text.as_deref(), Some("52.5"));
    }

    /// A view turned a quarter turn keeps what its Horizontal dimension
    /// measured: it is Vertical on the sheet now, and back again when turned
    /// back; before, it measured the edge across the
    /// sheet, where it is nothing long.
    #[test]
    fn a_turned_views_dimensions_keep_their_values() {
        let (mut d, v) = drawing();
        let (anchor, info) = line_ref("D1:1", [0.0, 0.0, 0.0], [40.0, 0.0, 0.0]);
        let mut refs = BTreeMap::new();
        refs.insert("D1:1".to_string(), info);
        let a = d.add_annotation(
            Placement::View(v),
            AnnKind::Dimension(Dimension {
                kind: DimKind::Linear {
                    measure: Measure::Horizontal,
                },
                anchors: vec![anchor],
                text_at: [20.0, -10.0],
                centred: false,
                beyond: None,
                text: String::new(),
                tolerance: Tolerance::None,
                align: TextAlign::Parallel,
                place: Default::default(),
                arrows_out: false,
                value_override: None,
                far_side: false,
                precision: None,
                style: None,
            }),
        );
        let text = |d: &Drawing| lay(d, v, &refs).annotations[&a].text.clone();
        assert_eq!(text(&d).as_deref(), Some("40"));
        let centre = lay(&d, v, &refs).views[&v].bounds.center();
        turn_view(&mut d, v, 90.0, Some(centre));
        assert_eq!(text(&d).as_deref(), Some("40"), "turned");
        let measure = |d: &Drawing| match &d.annotation(a).unwrap().kind {
            AnnKind::Dimension(Dimension {
                kind: DimKind::Linear { measure },
                ..
            }) => *measure,
            other => panic!("{other:?}"),
        };
        assert_eq!(measure(&d), Measure::Vertical);
        turn_view(&mut d, v, 0.0, Some(centre));
        assert_eq!(measure(&d), Measure::Horizontal, "turned back");
        // a detail turns with the view it enlarges, its dimensions too
        let s = d.sheets[0].id;
        let m = d.models[0].id;
        let detail = d.add_view(
            s,
            m,
            ViewKind::Detail {
                parent: v,
                center: [20.0, 0.0],
                radius: 8.0,
            },
            [300.0, 100.0],
        );
        let mut on_detail = d.annotation(a).unwrap().clone();
        on_detail.placement = Placement::View(detail);
        let b = d.add_annotation(on_detail.placement, on_detail.kind);
        turn_view(&mut d, v, 90.0, Some(centre));
        let detail_measure = match &d.annotation(b).unwrap().kind {
            AnnKind::Dimension(Dimension {
                kind: DimKind::Linear { measure },
                ..
            }) => *measure,
            other => panic!("{other:?}"),
        };
        assert_eq!(detail_measure, Measure::Vertical, "the detail's");
        assert_eq!(text(&d).as_deref(), Some("40"));
    }

    /// An override is a value of its own, shown in place
    /// of the measured one (which the layout still reports) and drawn
    /// underlined; text either side of the value is not an override, a
    /// text that never shows `{{dim}}` is.
    #[test]
    fn an_overridden_value_shows_in_place_of_the_measured_one_underlined() {
        let (mut d, v) = drawing();
        let (anchor, info) = line_ref("D1:1", [0.0, 0.0, 0.0], [40.0, 0.0, 0.0]);
        let mut refs = BTreeMap::new();
        refs.insert("D1:1".to_string(), info);
        let dim = Dimension {
            kind: DimKind::Linear {
                measure: Measure::Horizontal,
            },
            anchors: vec![anchor],
            text_at: [20.0, -10.0],
            centred: false,
            beyond: None,
            text: "2X {{dim}}".into(),
            tolerance: Tolerance::None,
            align: TextAlign::Parallel,
            place: Default::default(),
            arrows_out: false,
            value_override: None,
            far_side: false,
            precision: None,
            style: None,
        };
        let a = d.add_annotation(Placement::View(v), AnnKind::Dimension(dim.clone()));
        let underlines = |l: &Layout| {
            l.sheets[0]
                .items
                .iter()
                .filter(|i| {
                    i.owner() == Owner::Annotation(a)
                        && matches!(i, Item::Stroke(s) if s.ink == Ink::AnnotationText)
                })
                .count()
        };
        let l = lay(&d, v, &refs);
        assert_eq!(l.annotations[&a].text.as_deref(), Some("2X 40"));
        assert!(!overridden(&d, &dim));
        assert_eq!(underlines(&l), 0, "text around the value marks nothing");
        let set = |d: &mut Drawing, f: &dyn Fn(&mut Dimension)| {
            if let Some(AnnKind::Dimension(x)) = d.annotation_mut(a).map(|x| &mut x.kind) {
                f(x);
            }
        };
        set(&mut d, &|x| x.value_override = Some(25.0));
        let l = lay(&d, v, &refs);
        assert_eq!(l.annotations[&a].text.as_deref(), Some("2X 25"));
        assert_eq!(
            l.annotations[&a].value,
            Some(40.0),
            "still what it measures"
        );
        assert_eq!(underlines(&l), 1, "the value is underlined");
        // a text of its own with no {{dim}}: as overridden
        set(&mut d, &|x| {
            x.value_override = None;
            x.text = "25".into();
        });
        let l = lay(&d, v, &refs);
        assert_eq!(underlines(&l), 1);
        assert_eq!(text_around("2X {{dim}} TYP"), ("2X ".into(), " TYP".into()));
        assert_eq!(text_around("25"), ("25".into(), String::new()));
    }

    #[test]
    fn diameters_use_the_template() {
        let (mut d, v) = drawing();
        let circle = ElementGeometry::Circle {
            center: [20.0, 0.0, 10.0],
            axis: [0.0, 1.0, 0.0],
            radius: 5.0,
            start: None,
            end: None,
        };
        let mut refs = BTreeMap::new();
        refs.insert(
            "c".to_string(),
            RefInfo {
                state: RefState::Ok,
                geometry: Some(circle.clone()),
                candidates: vec![],
                body: None,
                hole: None,
            },
        );
        let a = d.add_annotation(
            Placement::View(v),
            AnnKind::Dimension(Dimension {
                kind: DimKind::Diameter,
                anchors: vec![Anchor {
                    reference: "c".into(),
                    element: ElementName("Edge9".into()),
                    at: AnchorAt::Whole,
                    last: Some(circle),
                    component: None,
                    hole: None,
                }],
                text_at: [35.0, 25.0],
                centred: false,
                beyond: None,
                text: "2X {{dim}} THRU".into(),
                tolerance: Tolerance::Symmetric { value: 0.1 },
                align: TextAlign::Parallel,
                place: Default::default(),
                arrows_out: false,
                value_override: None,
                far_side: false,
                precision: None,
                style: None,
            }),
        );
        let l = lay(&d, v, &refs);
        assert_eq!(l.annotations[&a].text.as_deref(), Some("2X 10 THRU ±0.1"));
    }

    /// A part's bodies hatch by their place in it: a lid apart from its box,
    /// and alike in a section that cuts the lid alone.
    #[test]
    fn a_parts_bodies_hatch_apart_and_each_alike_in_every_section() {
        use cad_protocol::methods::drawing::SectionRegion;
        let region = |x: f64, nth: u32| {
            let c = [[x, 0.0], [x + 20.0, 0.0], [x + 20.0, 20.0], [x, 20.0]];
            SectionRegion {
                loops: vec![
                    (0..4)
                        .map(|k| Curve2::Line {
                            start: c[k],
                            end: c[(k + 1) % 4],
                        })
                        .collect(),
                ],
                body: Some(format!("Body{nth}").as_str().into()),
                nth: Some(nth),
            }
        };
        // which way the hatching runs: up to the right, or down
        let ways = |regions: Vec<SectionRegion>| -> Vec<bool> {
            let (mut d, v) = drawing();
            let (s, m) = (d.sheets[0].id, d.models[0].id);
            let kind = ViewKind::Section {
                parent: v,
                a: [-5.0, 10.0],
                b: [45.0, 10.0],
                flip: false,
            };
            let sec = d.add_view(s, m, kind, [100.0, 60.0]);
            let mut cut = square_projection();
            cut.curves.clear();
            cut.regions = regions;
            let projections = BTreeMap::from([(v, square_projection()), (sec, cut)]);
            let l = layout(&Input {
                ghosts: &Default::default(),
                drawing: &d,
                projections: &projections,
                refs: &BTreeMap::new(),
                system: System::default(),
            });
            let mut ways: Vec<bool> = l.sheets[0]
                .items
                .iter()
                .filter(|i| i.owner() == Owner::View(sec) && i.ink() == Ink::Thin)
                .filter_map(|i| match i {
                    Item::Stroke(s) => {
                        let (a, b) = (s.points.first()?, s.points.last()?);
                        Some((b[0] - a[0]) * (b[1] - a[1]) > 0.0)
                    }
                    _ => None,
                })
                .collect();
            ways.sort();
            ways.dedup();
            ways
        };
        assert_eq!(ways(vec![region(0.0, 0), region(20.0, 1)]).len(), 2);
        let (first, second) = (ways(vec![region(0.0, 0)]), ways(vec![region(20.0, 1)]));
        assert_eq!((first.len(), second.len()), (1, 1));
        assert_ne!(first, second, "the second body as beside the first");
    }

    #[test]
    fn sections_hatch_and_callouts_appear_on_the_parent() {
        let (mut d, v) = drawing();
        let s = d.sheets[0].id;
        let m = d.models[0].id;
        let sec = d.add_view(
            s,
            m,
            ViewKind::Section {
                parent: v,
                a: [-5.0, 10.0],
                b: [45.0, 10.0],
                flip: false,
            },
            [100.0, 60.0],
        );
        let mut projections = BTreeMap::new();
        projections.insert(v, square_projection());
        let mut sp = square_projection();
        sp.regions = vec![cad_protocol::methods::drawing::SectionRegion {
            loops: vec![vec![
                Curve2::Line {
                    start: [0.0, 0.0],
                    end: [40.0, 0.0],
                },
                Curve2::Line {
                    start: [40.0, 0.0],
                    end: [40.0, 20.0],
                },
                Curve2::Line {
                    start: [40.0, 20.0],
                    end: [0.0, 20.0],
                },
                Curve2::Line {
                    start: [0.0, 20.0],
                    end: [0.0, 0.0],
                },
            ]],
            body: None,
            nth: None,
        }];
        projections.insert(sec, sp);
        let l = layout(&Input {
            ghosts: &Default::default(),
            drawing: &d,
            projections: &projections,
            refs: &BTreeMap::new(),
            system: System::default(),
        });
        let items = &l.sheets[0].items;
        let hatch = items
            .iter()
            .filter(|i| i.owner() == Owner::View(sec) && i.ink() == Ink::Thin)
            .count();
        assert!(hatch > 5, "{hatch}");
        let callouts = items
            .iter()
            .filter(|i| i.owner() == Owner::Callout(sec) && i.ink() == Ink::Callout)
            .count();
        assert!(callouts >= 3);
        let label = items
            .iter()
            .any(|i| matches!(i, Item::Text(t) if t.text == "SECTION A-A"));
        assert!(label);
        // the view it was cut from hidden: the section, its label and its
        // line on the view stay, the view does not; they
        // went with it
        d.set_hidden(Node::View(v), true);
        let l = layout(&Input {
            ghosts: &Default::default(),
            drawing: &d,
            projections: &projections,
            refs: &BTreeMap::new(),
            system: System::default(),
        });
        let items = &l.sheets[0].items;
        assert!(
            !items.iter().any(|i| i.owner() == Owner::View(v)),
            "the plan hidden"
        );
        let count = |owner: Owner, ink: Ink| {
            items
                .iter()
                .filter(|i| i.owner() == owner && i.ink() == ink)
                .count()
        };
        assert_eq!(count(Owner::View(sec), Ink::Thin), hatch, "its hatch");
        assert_eq!(
            count(Owner::Callout(sec), Ink::Callout),
            callouts,
            "its line"
        );
        assert!(
            items
                .iter()
                .any(|i| matches!(i, Item::Text(t) if t.text == "SECTION A-A")),
            "its label"
        );
    }

    #[test]
    fn notes_fill_variables_and_report_unknown_ones() {
        let (mut d, v) = drawing();
        d.models[0]
            .properties
            .insert("material".into(), "Aluminium 6061-T6".into());
        let s = d.sheets[0].id;
        let a = d.add_annotation(
            Placement::Sheet(s),
            AnnKind::Note(crate::model::Note {
                at: [30.0, 30.0],
                text: "MATERIAL: {{material}}\n{{nope}}".into(),
                leaders: vec![Tip::Free {
                    at: [20.0, 50.0],
                    bend: None,
                }],
                border: true,
                style: None,
                ..Default::default()
            }),
        );
        let l = lay(&d, v, &BTreeMap::new());
        assert_eq!(
            l.annotations[&a].text.as_deref(),
            Some("MATERIAL: Aluminium 6061-T6\n{{nope}}")
        );
        assert_eq!(l.problems.len(), 1);
    }

    /// Part variables are the model scope's: `{{width}}`
    /// in a view of the part reads the part's, live; a property the
    /// drawing sets for the part wins over the part's own.
    #[test]
    fn the_parts_own_names_fill_text() {
        use crate::model::PartName;
        use crate::vars::Value;
        let (mut d, v) = drawing();
        let link = &mut d.models[0];
        link.part_names = vec![
            PartName {
                name: "width".into(),
                value: Value::Number(40.0),
                description: "part variable".into(),
                former: false,
            },
            PartName {
                name: "material".into(),
                value: Value::Text("Steel".into()),
                description: "the part's bodies".into(),
                former: false,
            },
            // width was called breadth when the drawing was saved: it reads width, and is never offered
            PartName {
                name: "breadth".into(),
                value: Value::Number(40.0),
                description: "now width".into(),
                former: true,
            },
        ];
        let system = System::default();
        let view = d.view(v).unwrap().clone();
        let r = view_resolver(&d, &view, &system);
        assert_eq!(r.render("W {{width/2}} {{material}}").text, "W 20 Steel");
        assert_eq!(r.render("{{breadth}}").text, "40");
        assert!(r.suggest("b").is_empty(), "{:?}", r.suggest("b"));
        d.models[0]
            .properties
            .insert("material".into(), "6061".into());
        let r = view_resolver(&d, &view, &system);
        assert_eq!(r.render("{{material}}").text, "6061", "the drawing's wins");
    }

    #[test]
    fn an_assemblys_bom_balloons_and_ghosts_lay_out_and_ghosts_stay_off_paper() {
        use crate::model::{Balloon, Bom, ComponentInfo};
        let (mut d, v) = drawing();
        let m = d.models[0].id;
        let comp = |name: &str, part: &str| ComponentInfo {
            name: name.into(),
            part: part.into(),
            label: part.into(),
            display: format!("{name}<1>"),
            properties: Default::default(),
            ..Default::default()
        };
        d.models[0].assembly = true;
        d.models[0].components = vec![
            comp("Plate", "plate"),
            comp("Pin", "pin"),
            comp("Pin001", "pin"),
        ];
        let s = d.sheets[0].id;
        let bom = d.add_annotation(
            Placement::Sheet(s),
            AnnKind::Bom(Bom {
                model: m,
                at: [410.0, 10.0],
                stands: false,
                cells: BTreeMap::new(),
                expanded: Default::default(),
                columns: Default::default(),
                rows_per_column: None,
            }),
        );
        let balloon = d.add_annotation(
            Placement::View(v),
            AnnKind::Balloon(Balloon {
                component: "Pin001".into(),
                element: Some(ElementName("Edge1".into())),
                tip: [20.0, 3.0],
                at: [60.0, 40.0],
                beyond: None,
            }),
        );
        if let Some(view) = d.view_mut(v) {
            view.hidden_parts = vec!["Pin".into()];
            view.ghosts = true;
        }
        let mut projections = BTreeMap::new();
        let mut p = square_projection();
        for c in &mut p.curves {
            c.component = Some("Plate".into());
        }
        projections.insert(v, p);
        let mut ghosts = BTreeMap::new();
        let mut g = square_projection();
        for c in &mut g.curves {
            c.component = Some("Pin".into());
        }
        ghosts.insert(v, g);
        let refs = BTreeMap::new();
        let lay = |d: &Drawing| {
            layout(&Input {
                ghosts: &ghosts,
                drawing: d,
                projections: &projections,
                refs: &refs,
                system: System::default(),
            })
        };
        let l = lay(&d);
        // the BOM: a header and a row a part, the pins counted once
        assert_eq!(l.annotations[&bom].text.as_deref(), Some("2 parts"));
        let texts: Vec<&str> = l.sheets[0]
            .items
            .iter()
            .filter(|i| i.owner() == Owner::Annotation(bom))
            .filter_map(|i| match i {
                Item::Text(t) => Some(t.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            texts.contains(&"ITEM NO.") && texts.contains(&"QTY."),
            "{texts:?}"
        );
        // the balloon: its part's number, its leader on the edge it named
        // although that edge is not its component's here (the tip stays)
        assert_eq!(l.annotations[&balloon].text.as_deref(), Some("2"));
        assert!(!l.annotations[&balloon].lost);
        // ghosts on screen, faint and dashed; never on paper
        let ghost_items = l.sheets[0]
            .items
            .iter()
            .filter(|i| i.ink() == Ink::Ghost)
            .count();
        assert!(ghost_items >= 6, "the ghost's curves and its label");
        let svg = crate::export::svg::svg(&l.sheets[0], &Default::default());
        assert!(svg.contains("ITEM NO."));
        assert!(!svg.contains("hidden"), "no ghost label on paper");
        let dxf = crate::export::dxf::dxf(std::slice::from_ref(&l.sheets[0]), &Default::default());
        assert!(!dxf.contains("GHOST"));
        // the BOM's assembly lost a component: the balloon on it dangles
        d.models[0].components.retain(|c| c.name.0 != "Pin001");
        let l = lay(&d);
        assert!(l.annotations[&balloon].lost);
        assert_eq!(l.annotations[&bom].text.as_deref(), Some("2 parts"));
    }

    /// A curved face's outline cut in two by hidden-line removal is one run,
    /// its pieces chained end to end whatever their order, its extremes the
    /// farthest points of both; a straight silhouette of the face and another
    /// face's outline are not in it, and the face as another component draws
    /// it is a run of its own.
    #[test]
    fn a_curved_outline_cut_in_two_is_one_run_with_its_extremes() {
        use cad_core::ids::{ElementName, ObjectName};
        use cad_protocol::methods::drawing::{Curve2, EdgeClass, ProjectedCurve};
        let piece = |curve: Curve2, face: &str, component: Option<&str>| ProjectedCurve {
            curve,
            visible: true,
            class: EdgeClass::Silhouette,
            source: Some(ElementName(face.into())),
            component: component.map(|c| ObjectName(c.into())),
            edge_on: false,
        };
        let line = |points: Vec<P2>| Curve2::Polyline { points };
        let curves = vec![
            piece(
                line(vec![[5.0, 8.0], [8.0, 6.0], [10.0, 0.5]]),
                "Face1",
                None,
            ),
            piece(
                Curve2::Line {
                    start: [0.0, -5.0],
                    end: [10.0, -5.0],
                },
                "Face1",
                None,
            ),
            piece(
                line(vec![[0.0, 0.0], [2.0, 6.0], [5.0, 8.0]]),
                "Face1",
                None,
            ),
            piece(line(vec![[20.0, 0.0], [25.0, 3.0]]), "Face2", None),
            piece(
                line(vec![[0.0, 20.0], [5.0, 28.0], [10.0, 20.0]]),
                "Face1",
                Some("Peg<2>"),
            ),
        ];
        let runs = outline_runs(&curves, &ElementName("Face1".into()), 0.01);
        assert_eq!(runs.len(), 2, "{runs:?}");
        let own = runs
            .iter()
            .find(|r| r.component.is_none())
            .expect("its own run");
        let mut pieces = own.pieces.clone();
        pieces.sort_unstable();
        assert_eq!(pieces, vec![0, 2]);
        let [right, top, left, bottom] = own.extremes();
        assert_eq!(
            (right, top, left, bottom),
            ([10.0, 0.5], [5.0, 8.0], [0.0, 0.0], [0.0, 0.0])
        );
    }
}
