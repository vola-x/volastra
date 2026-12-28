//! Automode Dimension: what dimension a selection makes, chosen by
//! what is picked and where the cursor is, its measured value, and how a
//! dimension is drawn (extension lines, dimension line, arrows, where the
//! value reads). Placement is a sketch point the user clicked; it sets the
//! side and offset, the value reads at the middle. The first dimension of
//! a part's first sketch can scale all of it ([`scaled_to_first`]).
//!
//! An arc or circle with something else measures from its centre, or from
//! its rim where it comes nearest (the arc condition, Centre or
//! Min: [`ArcCondition`]); the rim distances are the
//! engine's own (FreeCAD's distance from a point to a circle, from a
//! circle to a line, between two circles). A radius shows as a diameter
//! and back ([`as_round`]).

use crate::autoconstrain::{at, edge, origin};
use crate::edit::Transform;
use crate::geometry::{self as g};
use crate::items::SketchItem;
use crate::model::SketchModel;
use cad_core::units::{Quantity, Units};
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, DimLabel, GeoId, GeoRef, Geometry, Point2, PointPos,
    SketchOp, SketchState,
};
use cad_words::sketch::dimension as words;

/// Why a selection makes no dimension; its message is what the status bar
/// says.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    #[error("{}", cad_words::sketch::dimension::CANNOT_MEASURE_THAT)]
    Unmeasurable,
    #[error(
        "{}",
        cad_words::sketch::dimension::AUTOMODE_DIMENSION_WORKS_ON_LINES_ARCS
    )]
    NotDimensionable,
    #[error("{}", cad_words::sketch::dimension::PICK_TWO_DIFFERENT_POINTS)]
    SamePoint,
    #[error("{}", cad_words::sketch::dimension::THOSE_POINTS_ARE_IN_THE_SAME)]
    Coincident,
    #[error("{}", cad_words::sketch::dimension::THAT_POINT_IS_ON_THE_ORIGIN)]
    OnOrigin,
    #[error("{}", cad_words::sketch::dimension::PICK_ONE_OR_TWO_LINES_ARCS)]
    Unsupported,
    /// Nothing between a point and the rim it is on.
    #[error("{}", cad_words::sketch::dimension::THAT_POINT_IS_ON_THE_ARC)]
    OnRim,
    /// Nothing between a rim and what it touches.
    #[error("{}", cad_words::sketch::dimension::THEY_TOUCH_AT_THE_RIM_MEASURE)]
    Touches,
    /// Two circles crossing each other have no gap to measure.
    #[error(
        "{}",
        cad_words::sketch::dimension::THOSE_CIRCLES_OVERLAP_MEASURE_BETWEEN_THEIR
    )]
    Overlap,
    /// A pick the sketch no longer has.
    #[error("{}", cad_words::sketch::dimension::that_value_is_not_in_the(.0))]
    Gone(&'static str),
}

impl PlanError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::Unmeasurable => cad_words::sketch::dimension::CANNOT_MEASURE_THAT.into(),
            Self::NotDimensionable => {
                cad_words::sketch::dimension::AUTOMODE_DIMENSION_WORKS_ON_LINES_ARCS.into()
            }
            Self::SamePoint => cad_words::sketch::dimension::PICK_TWO_DIFFERENT_POINTS.into(),
            Self::Coincident => cad_words::sketch::dimension::THOSE_POINTS_ARE_IN_THE_SAME.into(),
            Self::OnOrigin => cad_words::sketch::dimension::THAT_POINT_IS_ON_THE_ORIGIN.into(),
            Self::Unsupported => cad_words::sketch::dimension::PICK_ONE_OR_TWO_LINES_ARCS.into(),
            Self::OnRim => cad_words::sketch::dimension::THAT_POINT_IS_ON_THE_ARC.into(),
            Self::Touches => cad_words::sketch::dimension::THEY_TOUCH_AT_THE_RIM_MEASURE.into(),
            Self::Overlap => {
                cad_words::sketch::dimension::THOSE_CIRCLES_OVERLAP_MEASURE_BETWEEN_THEIR.into()
            }
            Self::Gone(what) => cad_words::sketch::dimension::that_value_is_not_in_the(what),
        }
    }
}

/// A dimension, planned or existing: enough to measure and draw it.
#[derive(Clone, Debug, PartialEq)]
pub struct DimSpec {
    pub kind: ConstraintKind,
    pub refs: Vec<GeoRef>,
    /// Displayed value: positive mm, or degrees.
    pub value: f64,
    pub driving: bool,
}

impl DimSpec {
    pub fn from_constraint(c: &Constraint) -> Option<Self> {
        // an offset's ties: its first curve's alone, from the curve to its
        // offset, the distance without its side
        if !c.is_dimension() {
            return None;
        }
        let mut refs = vec![c.first];
        refs.extend(c.second);
        if c.kind != ConstraintKind::Offset {
            refs.extend(c.third);
        }
        let value = match c.kind {
            ConstraintKind::Offset => c.value.unwrap_or(0.0).abs(),
            _ => c.value.unwrap_or(0.0),
        };
        // An angle the engine holds negative (a driven angle it measured
        // clockwise, a file's) is the same sector taken from the other
        // line: shown so, its arc, label and typed value agree with what
        // the engine solves.
        if c.kind == ConstraintKind::Angle && value < 0.0 && refs.len() == 2 {
            refs.swap(0, 1);
        }
        Some(Self {
            kind: c.kind,
            refs,
            value: value.abs(),
            driving: c.driving,
        })
    }

    /// The op that adds this dimension with `value`.
    pub fn op(&self, value: f64) -> SketchOp {
        SketchOp::AddConstraint {
            kind: self.kind,
            first: self.refs[0],
            second: self.refs.get(1).copied(),
            third: self.refs.get(2).copied(),
            value: Some(value),
            driving: self.driving,
            picked_first: None,
        }
    }

    /// "Horizontal distance", for the panel.
    pub fn describe(&self, model: &SketchModel) -> &'static str {
        let rims = self.refs.iter().filter(|r| is_rim(model, **r)).count();
        let centre = self.refs.iter().any(|r| is_centre(model, *r));
        let to_line = self
            .refs
            .get(1)
            .is_some_and(|r| r.pos == PointPos::None && is_line(model, Some(r.geo)));
        match self.kind {
            ConstraintKind::Distance if self.refs.len() == 1 => words::LENGTH.text(),
            ConstraintKind::Distance if rims > 0 && to_line => words::RIM_TO_LINE.text(),
            ConstraintKind::Distance if rims == 2 => words::RIM_TO_RIM.text(),
            ConstraintKind::Distance if rims > 0 => words::DISTANCE_TO_RIM.text(),
            ConstraintKind::Distance if centre && to_line => words::CENTRE_TO_LINE.text(),
            ConstraintKind::Distance if to_line => words::DISTANCE_TO_LINE.text(),
            ConstraintKind::Distance if centre => words::CENTRE_DISTANCE.text(),
            ConstraintKind::Distance => words::DISTANCE.text(),
            ConstraintKind::DistanceX => words::HORIZONTAL_DISTANCE.text(),
            ConstraintKind::DistanceY => words::VERTICAL_DISTANCE.text(),
            ConstraintKind::Angle => words::ANGLE.text(),
            ConstraintKind::Radius => words::RADIUS.text(),
            ConstraintKind::Diameter if self.refs.len() == 2 => {
                words::WIDTH_ABOUT_THE_CENTRELINE.text()
            }
            ConstraintKind::Diameter => words::DIAMETER.text(),
            _ => words::DIMENSION.text(),
        }
    }

    pub fn is_angle(&self) -> bool {
        self.kind == ConstraintKind::Angle
    }
}

fn is_line(model: &SketchModel, geo: Option<GeoId>) -> bool {
    geo.and_then(|g| model.geometry(g))
        .is_some_and(|g| matches!(g.geometry, Geometry::Line { .. }))
}

fn line(model: &SketchModel, geo: GeoId) -> Option<(Point2, Point2)> {
    match model.geometry(geo)?.geometry {
        Geometry::Line { start, end } => Some((start, end)),
        _ => None,
    }
}

/// An arc an angle measures alone (its sweep: a circular pattern's step): its centre, radius and the ways to its start and end.
fn swept(model: &SketchModel, s: &DimSpec) -> Option<(Point2, f64, Point2, Point2)> {
    let [e] = s.refs.as_slice() else {
        return None;
    };
    match model.geometry(e.geo)?.geometry {
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => Some((
            center,
            radius,
            [start_angle.cos(), start_angle.sin()],
            [end_angle.cos(), end_angle.sin()],
        )),
        _ => None,
    }
}

/// A line of an angle, the way it is measured: from its end when the
/// reference is its end ([`plan`]), else as drawn.
fn directed(model: &SketchModel, r: GeoRef) -> Option<(Point2, Point2)> {
    let (a, b) = line(model, r.geo)?;
    Some(if r.pos == PointPos::End {
        (b, a)
    } else {
        (a, b)
    })
}

/// An arc's or circle's centre and radius, and for an arc the angle at
/// its middle (where its dimension goes if not placed).
fn round(model: &SketchModel, geo: GeoId) -> Option<(Point2, f64, Option<f64>)> {
    match model.geometry(geo)?.geometry {
        Geometry::Circle { center, radius } => Some((center, radius, None)),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let mut end = end_angle;
            if end < start_angle {
                end += std::f64::consts::TAU;
            }
            Some((center, radius, Some((start_angle + end) / 2.0)))
        }
        _ => None,
    }
}

fn point(model: &SketchModel, r: GeoRef) -> Option<Point2> {
    model.point(r.geo, r.pos)
}

/// An arc or circle itself (its edge): a distance to it is to its rim.
fn is_rim(model: &SketchModel, r: GeoRef) -> bool {
    r.pos == PointPos::None && round(model, r.geo).is_some()
}

/// An arc's or circle's centre.
fn is_centre(model: &SketchModel, r: GeoRef) -> bool {
    r.pos == PointPos::Mid && round(model, r.geo).is_some()
}

/// A distance to an arc's or circle's rim where it comes nearest, as the
/// engine measures it (FreeCAD's point to circle, circle to line, circle
/// to circle; the refs in that order): the nearest points of each and the
/// distance between them. A line crossing a circle measures how far the
/// circle reaches past it, a point inside one how far in from the rim it
/// is, a circle inside another the gap between them; two circles crossing
/// each other measure negative, by how much they overlap.
fn rim_ends(model: &SketchModel, refs: &[GeoRef]) -> Option<(Point2, Point2, f64)> {
    match *refs {
        [p, c] if p.pos != PointPos::None && is_rim(model, c) => {
            let at = point(model, p)?;
            let (centre, r, _) = round(model, c.geo)?;
            let u = g::normalize(g::sub(at, centre)).unwrap_or([1.0, 0.0]);
            let rim = g::add(centre, g::scale(u, r));
            Some((at, rim, (g::distance(at, centre) - r).abs()))
        }
        [c, l] if is_rim(model, c) && l.pos == PointPos::None && line(model, l.geo).is_some() => {
            let (a, b) = line(model, l.geo)?;
            let (centre, r, _) = round(model, c.geo)?;
            let foot = g::project_on_line(centre, a, b);
            let h = g::distance(centre, foot);
            // a centre on the line: either side reads the same
            let u = g::normalize(g::sub(foot, centre))
                .or_else(|| g::normalize(g::perp(g::sub(b, a))))
                .unwrap_or([0.0, 1.0]);
            Some((foot, g::add(centre, g::scale(u, r)), (h - r).abs()))
        }
        [c1, c2] if is_rim(model, c1) && is_rim(model, c2) => {
            let (p1, r1, _) = round(model, c1.geo)?;
            let (p2, r2, _) = round(model, c2.geo)?;
            let d = g::distance(p1, p2);
            let u = g::normalize(g::sub(p2, p1)).unwrap_or([1.0, 0.0]);
            let on = |p: Point2, r: f64| g::add(p, g::scale(u, r));
            Some(if d >= r1 && d >= r2 {
                // each centre outside the other: across the gap between
                (on(p1, r1), on(p2, -r2), d - r1 - r2)
            } else if r1 >= r2 {
                // the second inside the first: out from it to the first
                (on(p1, r1), on(p2, r2), r1 - r2 - d)
            } else {
                (on(p1, -r1), on(p2, -r2), r2 - r1 - d)
            })
        }
        _ => None,
    }
}

/// Two points ordered so that `b - a` is positive along `axis` (0 x, 1 y).
fn ordered(model: &SketchModel, a: GeoRef, b: GeoRef, axis: usize) -> Option<[GeoRef; 2]> {
    let (pa, pb) = (point(model, a)?, point(model, b)?);
    Some(if pb[axis] >= pa[axis] { [a, b] } else { [b, a] })
}

/// The references of a dimension of `kind` in the order, and an angle's
/// lines the way, that come nearest `value` as the sketch is drawn. The
/// engine's horizontal and vertical distances and its angles are signed,
/// first to second, and a dimension placed in the view takes the side it
/// is on ([`ordered`], an angle's sector); this is the same for one a
/// program gives by its value, so nothing jumps to the other side. A value below 0 says its own side.
pub fn as_drawn(
    model: &SketchModel,
    kind: ConstraintKind,
    refs: &[GeoRef],
    value: f64,
) -> Vec<GeoRef> {
    let said = refs.to_vec();
    if value < 0.0 {
        return said;
    }
    let tried = match kind {
        ConstraintKind::DistanceX | ConstraintKind::DistanceY => {
            let axis = usize::from(kind == ConstraintKind::DistanceY);
            match *refs {
                [l] if l.pos == PointPos::None => line(model, l.geo)
                    .filter(|(a, b)| b[axis] < a[axis])
                    .map(|_| vec![at(l.geo, PointPos::End), at(l.geo, PointPos::Start)]),
                [p] => point(model, p)
                    .filter(|at| at[axis] < 0.0)
                    .map(|_| vec![p, origin()]),
                [p, q] => ordered(model, p, q, axis).map(|o| o.to_vec()),
                _ => None,
            }
        }
        ConstraintKind::Angle => angle_as_drawn(model, refs, value),
        _ => None,
    };
    tried.unwrap_or(said)
}

/// [`as_drawn`] of an angle: of two lines, or of one, from the x axis to the
/// way it runs.
fn angle_as_drawn(model: &SketchModel, refs: &[GeoRef], value: f64) -> Option<Vec<GeoRef>> {
    let axis = |r: GeoRef| r.geo == GeoId::H_AXIS || r.geo == GeoId::V_AXIS;
    let way = |r: GeoRef| -> Option<f64> {
        if axis(r) {
            return Some(if r.geo == GeoId::H_AXIS { 0.0 } else { 90.0 });
        }
        let (a, b) = directed(model, r)?;
        Some(g::angle(a, b).to_degrees())
    };
    let mut tries = vec![refs.to_vec()];
    match *refs {
        [l] => tries.push(vec![l, edge(GeoId::H_AXIS)]),
        [a, b] => {
            tries.push(vec![b, a]);
            // a line measured the other way along is by the ends of both
            // (an axis has none)
            let whole = |r: GeoRef| r.pos == PointPos::None && !axis(r);
            if whole(a) && whole(b) {
                let (a, b) = (at(a.geo, PointPos::Start), at(b.geo, PointPos::End));
                tries.extend([vec![a, b], vec![b, a]]);
            }
        }
        _ => return None,
    }
    let off = |t: &[GeoRef]| -> Option<f64> {
        let turns = match *t {
            [l] => way(l)?,
            [a, b] => way(b)? - way(a)?,
            _ => return None,
        };
        let d = (turns - value).rem_euclid(360.0);
        Some(d.min(360.0 - d))
    };
    let mut best: Option<(f64, Vec<GeoRef>)> = None;
    for t in tries {
        let d = off(&t)?;
        // as it was said, unless another is nearer by more than a rounding
        if best.as_ref().is_none_or(|(b, _)| d < b - 1e-6) {
            best = Some((d, t));
        }
    }
    best.map(|(_, t)| t)
}

/// Where a dimension to an arc or circle measures from (the arc
/// condition): its centre, or its rim where it comes nearest. Max, the
/// far side of the rim, the engine has no distance for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArcCondition {
    Centre,
    Min,
}

impl ArcCondition {
    pub fn other(self) -> Self {
        match self {
            Self::Centre => Self::Min,
            Self::Min => Self::Centre,
        }
    }

    /// As a command's argument: `centre`, `min`.
    pub fn from_arg(s: &str) -> Option<Self> {
        match s {
            "centre" | "center" => Some(Self::Centre),
            "min" | "rim" => Some(Self::Min),
            _ => None,
        }
    }

    pub fn arg(self) -> &'static str {
        match self {
            Self::Centre => "centre",
            Self::Min => "min",
        }
    }
}

/// The one curve `items` are, picked whole or by its middle point: an arc's
/// or a circle's centre ([`plan_to`]).
fn alone(items: &[SketchItem]) -> Option<GeoId> {
    match items {
        [SketchItem::Edge { geo }]
        | [
            SketchItem::Point {
                geo,
                pos: PointPos::Mid,
            },
        ] => Some(*geo),
        _ => None,
    }
}

/// The dimension a selection makes with the cursor at `cursor`; an arc or
/// circle with something else from its centre (the default).
pub fn plan(
    model: &SketchModel,
    items: &[SketchItem],
    cursor: Point2,
) -> Result<DimSpec, PlanError> {
    plan_to(model, items, cursor, &[])
}

/// [`plan`], with the arcs and circles of `rims` measured to their rims
/// where they come nearest rather than from their centres (the
/// Min arc condition, Shift as Automode Dimension picks them).
pub fn plan_to(
    model: &SketchModel,
    items: &[SketchItem],
    cursor: Point2,
    rims: &[GeoId],
) -> Result<DimSpec, PlanError> {
    let spec = |kind, refs: Vec<GeoRef>| -> Result<DimSpec, PlanError> {
        // Of the model, other sketches and the origin only, it can drive
        // nothing: a reference from the start.
        let driving = refs.iter().any(|r| r.geo.0 >= 0);
        let mut s = DimSpec {
            kind,
            refs,
            value: 0.0,
            driving,
        };
        s.value = measure(model, &s).ok_or(PlanError::Unmeasurable)?;
        Ok(s)
    };
    // An arc alone is its radius, a circle its diameter, picked by its
    // centre too: all a click on one small on screen takes.
    if let Some(geo) = alone(items)
        && let Some((_, _, arc)) = round(model, geo)
    {
        let kind = if arc.is_some() {
            ConstraintKind::Radius
        } else {
            ConstraintKind::Diameter
        };
        return spec(kind, vec![edge(geo)]);
    }
    // An arc or circle with something else is its centre, or its rim.
    let mut points = vec![];
    let mut lines = vec![];
    let mut rim = vec![];
    for item in items {
        match *item {
            SketchItem::Point { geo, pos } => points.push(at(geo, pos)),
            SketchItem::Edge { geo } if line(model, geo).is_some() => lines.push(geo),
            SketchItem::Edge { geo } if round(model, geo).is_some() => {
                if rims.contains(&geo) {
                    rim.push(geo);
                } else {
                    points.push(at(geo, PointPos::Mid));
                }
            }
            _ => return Err(PlanError::NotDimensionable),
        }
    }
    if !rim.is_empty() {
        // the engine's order: a point, then the curve; the curve, then a
        // line; aligned only (it has no horizontal rim distance)
        let refs = match (points.as_slice(), lines.as_slice(), rim.as_slice()) {
            ([p], [], [c]) => vec![*p, edge(*c)],
            ([], [l], [c]) => vec![edge(*c), edge(*l)],
            ([], [], [c1, c2]) if c1 != c2 => vec![edge(*c1), edge(*c2)],
            _ => return Err(PlanError::Unsupported),
        };
        let (_, _, d) =
            rim_ends(model, &refs).ok_or(PlanError::Gone(words::ARC_OR_CIRCLE.text()))?;
        let eps = 1e-9 * (1.0 + d.abs());
        if d < -eps {
            return Err(PlanError::Overlap);
        }
        if d <= eps {
            return Err(if points.is_empty() {
                PlanError::Touches
            } else {
                PlanError::OnRim
            });
        }
        return spec(ConstraintKind::Distance, refs);
    }
    match (points.as_slice(), lines.as_slice()) {
        ([], [l]) => {
            let (a, b) = line(model, *l).ok_or(PlanError::Gone(words::LINE.text()))?;
            let axis_aligned = (a[0] - b[0]).abs() < 1e-9 || (a[1] - b[1]).abs() < 1e-9;
            match if axis_aligned {
                Mode::Aligned
            } else {
                linear_mode(a, b, cursor)
            } {
                Mode::Aligned => spec(ConstraintKind::Distance, vec![edge(*l)]),
                Mode::Horizontal => spec(
                    ConstraintKind::DistanceX,
                    ordered(model, at(*l, PointPos::Start), at(*l, PointPos::End), 0)
                        .ok_or(PlanError::Gone(words::POINT.text()))?
                        .to_vec(),
                ),
                Mode::Vertical => spec(
                    ConstraintKind::DistanceY,
                    ordered(model, at(*l, PointPos::Start), at(*l, PointPos::End), 1)
                        .ok_or(PlanError::Gone(words::POINT.text()))?
                        .to_vec(),
                ),
            }
        }
        ([p, q], []) => {
            if p == q {
                return Err(PlanError::SamePoint);
            }
            let (a, b) = (
                point(model, *p).ok_or(PlanError::Gone(words::POINT.text()))?,
                point(model, *q).ok_or(PlanError::Gone(words::POINT.text()))?,
            );
            if g::distance(a, b) < 1e-9 {
                return Err(PlanError::Coincident);
            }
            match linear_mode(a, b, cursor) {
                Mode::Aligned => spec(ConstraintKind::Distance, vec![*p, *q]),
                Mode::Horizontal => spec(
                    ConstraintKind::DistanceX,
                    ordered(model, *p, *q, 0)
                        .ok_or(PlanError::Gone(words::POINT.text()))?
                        .to_vec(),
                ),
                Mode::Vertical => spec(
                    ConstraintKind::DistanceY,
                    ordered(model, *p, *q, 1)
                        .ok_or(PlanError::Gone(words::POINT.text()))?
                        .to_vec(),
                ),
            }
        }
        ([p], [l]) => {
            // a line's end, its own or one held there (a control point at a
            // leg's end): from the line it is nothing, so the
            // line's length
            if p.geo == *l || crate::relations::at_end_of_line(model, *p, *l) {
                return spec(ConstraintKind::Distance, vec![edge(*l)]);
            }
            // past a centreline, the whole width about it
            if let Some(at_p) = point(model, *p)
                && across_centreline(model, *l, at_p, cursor)
            {
                return spec(ConstraintKind::Diameter, vec![*p, edge(*l)]);
            }
            spec(ConstraintKind::Distance, vec![*p, edge(*l)])
        }
        ([], [l1, l2]) => {
            let (a1, b1) = line(model, *l1).ok_or(PlanError::Gone(words::LINE.text()))?;
            let (a2, b2) = line(model, *l2).ok_or(PlanError::Gone(words::LINE.text()))?;
            let d1 = g::sub(b1, a1);
            let d2 = g::sub(b2, a2);
            let sin = g::cross(d1, d2) / (g::length(d1) * g::length(d2)).max(1e-12);
            if sin.abs() < 1e-6 {
                // a line and a centreline beside it, the cursor past the
                // centreline: the whole width about it
                let centre = |l: GeoId| centreline(model, l);
                let across = match (centre(*l1), centre(*l2)) {
                    (true, false) => Some((*l1, *l2, a2)),
                    (false, true) => Some((*l2, *l1, a1)),
                    _ => None,
                }
                .filter(|(c, _, start)| across_centreline(model, *c, *start, cursor));
                if let Some((c, other, _)) = across {
                    return spec(
                        ConstraintKind::Diameter,
                        vec![at(other, PointPos::Start), edge(c)],
                    );
                }
                // Parallel: the distance from one line's start to the other.
                spec(
                    ConstraintKind::Distance,
                    vec![at(*l2, PointPos::Start), edge(*l1)],
                )
            } else {
                // Of the four angles the lines make, the one
                // the cursor is in. A line measured the other way runs
                // from its end (FreeCAD's Angle on two lines' ends).
                let v = g::intersect_lines(a1, b1, a2, b2).unwrap_or(a1);
                let c = g::sub(cursor, v);
                let cross = g::cross(d1, d2);
                let flip1 = g::cross(c, d2) / cross < 0.0;
                let flip2 = g::cross(d1, c) / cross < 0.0;
                let (r1, r2, s1, s2) = if flip1 || flip2 {
                    let end =
                        |l: GeoId, flip| at(l, if flip { PointPos::End } else { PointPos::Start });
                    (
                        end(*l1, flip1),
                        end(*l2, flip2),
                        if flip1 { -1.0 } else { 1.0 },
                        if flip2 { -1.0 } else { 1.0 },
                    )
                } else {
                    (edge(*l1), edge(*l2), 1.0, 1.0)
                };
                if sin * s1 * s2 > 0.0 {
                    spec(ConstraintKind::Angle, vec![r1, r2])
                } else {
                    spec(ConstraintKind::Angle, vec![r2, r1])
                }
            }
        }
        ([p], []) if p.geo != GeoId::H_AXIS => {
            // One point and nothing else: measure from the origin.
            let o = origin();
            let (a, b) = (
                point(model, o).unwrap_or([0.0; 2]),
                point(model, *p).ok_or(PlanError::Gone(words::POINT.text()))?,
            );
            if g::distance(a, b) < 1e-9 {
                return Err(PlanError::OnOrigin);
            }
            match linear_mode(a, b, cursor) {
                Mode::Aligned => spec(ConstraintKind::Distance, vec![o, *p]),
                Mode::Horizontal => spec(
                    ConstraintKind::DistanceX,
                    ordered(model, o, *p, 0)
                        .ok_or(PlanError::Gone(words::POINT.text()))?
                        .to_vec(),
                ),
                Mode::Vertical => spec(
                    ConstraintKind::DistanceY,
                    ordered(model, o, *p, 1)
                        .ok_or(PlanError::Gone(words::POINT.text()))?
                        .to_vec(),
                ),
            }
        }
        _ => Err(PlanError::Unsupported),
    }
}

/// Whether `cursor` is past the centreline `l` from `p` (on the other side
/// of it, `p` off it): a dimension from the centreline is then the whole
/// width about it, twice `p`'s distance (a diameter dimension to a
/// centreline, for a half drawn of something mirrored or revolved). `l` a
/// construction line, a centreline.
fn across_centreline(model: &SketchModel, l: GeoId, p: Point2, cursor: Point2) -> bool {
    if !centreline(model, l) {
        return false;
    }
    let Some(item) = model.geometry(l) else {
        return false;
    };
    let Geometry::Line { start, end } = item.geometry else {
        return false;
    };
    let d = g::sub(end, start);
    let side = |q: Point2| g::cross(d, g::sub(q, start));
    let (sp, sc) = (side(p), side(cursor));
    let eps = 1e-9 * g::length(d).max(1.0);
    sp.abs() > eps && sc.abs() > eps && sp.signum() != sc.signum()
}

/// Whether `l` is a centreline: a construction line of the sketch's own (an
/// id from 0 up). A model edge or another sketch's curve, under the sketch or
/// taken in as an external (a negative id, pending or kept), is held as
/// construction too, and a dimension to one is a distance, never a width
/// about it.
fn centreline(model: &SketchModel, l: GeoId) -> bool {
    l.0 >= 0
        && model
            .geometry(l)
            .is_some_and(|g| g.construction && matches!(g.geometry, Geometry::Line { .. }))
}

/// A dimension across a centreline (`Diameter` of a point, or a line by
/// its start, and the centreline): the point and its mirror image across
/// the centreline.
fn across_ends(model: &SketchModel, refs: &[GeoRef]) -> Option<(Point2, Point2)> {
    let [p, c] = refs else {
        return None;
    };
    let (la, lb) = line(model, c.geo)?;
    let pp = point(model, *p)?;
    let foot = g::project_on_line(pp, la, lb);
    Some((g::sub(g::scale(foot, 2.0), pp), pp))
}

/// Whether more picks could still make a dimension of `items`.
pub fn wants_more(model: &SketchModel, items: &[SketchItem]) -> bool {
    let lines = items
        .iter()
        .filter(|i| {
            matches!(i, SketchItem::Edge { geo }
                if line(model, *geo).is_some() || round(model, *geo).is_some())
        })
        .count();
    let points = items
        .iter()
        .filter(|i| matches!(i, SketchItem::Point { .. }))
        .count();
    lines + points < 2 && lines + points == items.len()
}

enum Mode {
    Aligned,
    Horizontal,
    Vertical,
}

/// The rule for a linear dimension between `a` and `b`: with the
/// cursor above or below the pair (within their x span, outside their y
/// span) it is horizontal, left or right of them vertical, otherwise
/// aligned.
fn linear_mode(a: Point2, b: Point2, cursor: Point2) -> Mode {
    let eps = 1e-9 * (1.0 + g::distance(a, b));
    if (a[0] - b[0]).abs() < eps {
        return Mode::Vertical;
    }
    if (a[1] - b[1]).abs() < eps {
        return Mode::Horizontal;
    }
    let within = |v: f64, p: f64, q: f64| v >= p.min(q) && v <= p.max(q);
    let in_x = within(cursor[0], a[0], b[0]);
    let in_y = within(cursor[1], a[1], b[1]);
    match (in_x, in_y) {
        (true, false) => Mode::Horizontal,
        (false, true) => Mode::Vertical,
        _ => Mode::Aligned,
    }
}

/// The value a dimension measures in the current geometry (positive mm,
/// degrees in `0..360`).
pub fn measure(model: &SketchModel, s: &DimSpec) -> Option<f64> {
    let r = &s.refs;
    match s.kind {
        ConstraintKind::Distance => match r.as_slice() {
            [e] => {
                let (a, b) = line(model, e.geo)?;
                Some(g::distance(a, b))
            }
            [a, b] if is_rim(model, *a) || is_rim(model, *b) => Some(rim_ends(model, r)?.2.abs()),
            [p, e] if e.pos == PointPos::None && line(model, e.geo).is_some() => {
                let (a, b) = line(model, e.geo)?;
                Some(g::distance_to_line(point(model, *p)?, a, b))
            }
            [p, q, ..] => Some(g::distance(point(model, *p)?, point(model, *q)?)),
            _ => None,
        },
        ConstraintKind::DistanceX | ConstraintKind::DistanceY => {
            let axis = usize::from(s.kind == ConstraintKind::DistanceY);
            let (a, b) = match r.as_slice() {
                [e] if e.pos == PointPos::None => line(model, e.geo)?,
                [p] => ([0.0, 0.0], point(model, *p)?),
                [p, q, ..] => (point(model, *p)?, point(model, *q)?),
                _ => return None,
            };
            Some((b[axis] - a[axis]).abs())
        }
        ConstraintKind::Angle => match r.as_slice() {
            [e] => {
                if let Some((_, _, d1, d2)) = swept(model, s) {
                    return Some(g::signed_angle(d1, d2).to_degrees().rem_euclid(360.0));
                }
                let (a, b) = line(model, e.geo)?;
                Some(g::angle(a, b).to_degrees().rem_euclid(360.0))
            }
            [e1, e2, ..] => {
                let (a1, b1) = directed(model, *e1)?;
                let (a2, b2) = directed(model, *e2)?;
                Some(
                    g::signed_angle(g::sub(b1, a1), g::sub(b2, a2))
                        .to_degrees()
                        .rem_euclid(360.0),
                )
            }
            _ => None,
        },
        // the whole width about a centreline
        ConstraintKind::Diameter if r.len() == 2 => {
            let (a, b) = across_ends(model, r)?;
            Some(g::distance(a, b))
        }
        ConstraintKind::Radius | ConstraintKind::Diameter => {
            let k = if s.kind == ConstraintKind::Diameter {
                2.0
            } else {
                1.0
            };
            match model.geometry(r.first()?.geo)?.geometry {
                Geometry::Circle { radius, .. } | Geometry::Arc { radius, .. } => Some(radius * k),
                _ => None,
            }
        }
        ConstraintKind::Offset => {
            let (a, b) = offset_ends(model, r)?;
            Some(g::distance(a, b))
        }
        _ => None,
    }
}

/// Where an offset's dimension measures: from the curve
/// offset, at the point of it nearest the middle of its offset, to that
/// middle (a line's, an arc's, a spline's at the middle of its parameter;
/// a circle's up and right).
fn offset_ends(model: &SketchModel, refs: &[GeoRef]) -> Option<(Point2, Point2)> {
    let [from, to, ..] = refs else {
        return None;
    };
    let off = &model.geometry(to.geo)?.geometry;
    // its first curve a round absorbed into a corner: shown
    // on another of its curves
    if off.is_dot() {
        let other = model.state.constraints.iter().find(|c| {
            c.kind == ConstraintKind::Offset
                && c.first.pos == PointPos::None
                && c.third.is_some_and(|t| t.geo == to.geo)
                && c.second
                    .and_then(|s| model.geometry(s.geo))
                    .is_some_and(|g| !g.geometry.is_dot())
        })?;
        return offset_ends(model, &[other.first, other.second?]);
    }
    let mid = match off {
        Geometry::Line { start, end } => g::midpoint(*start, *end),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let t = (start_angle + end_angle) / 2.0;
            g::add(*center, [radius * t.cos(), radius * t.sin()])
        }
        Geometry::Circle { center, radius } => {
            let t = std::f64::consts::FRAC_PI_4;
            g::add(*center, [radius * t.cos(), radius * t.sin()])
        }
        Geometry::BSpline { .. } => {
            let n = crate::spline::Nurbs::of(off)?;
            let (a, b) = n.domain();
            n.point((a + b) / 2.0)
        }
        _ => return None,
    };
    if from.pos != PointPos::None {
        return Some((point(model, *from)?, mid));
    }
    let src = &model.geometry(from.geo)?.geometry;
    let foot = match src {
        Geometry::Line { start, end } => g::project_on_line(mid, *start, *end),
        Geometry::Arc { center, radius, .. } | Geometry::Circle { center, radius } => {
            g::closest_on_circle(mid, *center, *radius)
        }
        Geometry::BSpline { .. } => {
            let n = crate::spline::Nurbs::of(src)?;
            n.point(n.closest(mid).0)
        }
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            let (f, _, _) = crate::ellipse::Frame::of(src)?;
            f.point(f.closest(mid))
        }
        Geometry::Point { at } => *at,
    };
    Some((foot, mid))
}

/// The datum to send when the user sets a dimension to `value`: signed
/// distances keep their sign.
pub fn datum_for(c: &Constraint, value: f64) -> f64 {
    match c.kind {
        ConstraintKind::DistanceX | ConstraintKind::DistanceY if c.value.unwrap_or(0.0) < 0.0 => {
            -value
        }
        // an angle held negative is shown from the other line
        // (`DimSpec::from_constraint`): the value typed for that sector
        // keeps the engine's sign, else the line turns over
        ConstraintKind::Angle if c.value.unwrap_or(0.0) < 0.0 => -value,
        // an offset's sign is its side
        ConstraintKind::Offset if c.value.unwrap_or(0.0) < 0.0 => -value.abs(),
        ConstraintKind::Offset => value.abs(),
        _ => value,
    }
}

/// Where a distance to an arc or circle measures from: `None` for one
/// that measures no arc's or circle's centre or rim.
pub fn arc_condition(model: &SketchModel, c: &Constraint) -> Option<ArcCondition> {
    use ConstraintKind as K;
    if !matches!(c.kind, K::Distance | K::DistanceX | K::DistanceY) {
        return None;
    }
    let refs = [c.first, c.second?];
    if refs.iter().any(|r| is_rim(model, *r)) {
        Some(ArcCondition::Min)
    } else if refs.iter().any(|r| is_centre(model, *r)) {
        Some(ArcCondition::Centre)
    } else {
        None
    }
}

/// The dimension `c` measuring to `to` instead (the arc
/// condition), in its place: what it measures from each arc or circle
/// changed, its value what that measures now so nothing moves; a
/// horizontal or vertical distance to a rim is an aligned one (the engine
/// has no other). Name, label, driving and a bound expression are kept.
pub fn with_arc_condition(
    model: &SketchModel,
    c: &Constraint,
    to: ArcCondition,
) -> Result<Constraint, PlanError> {
    let mut refs = [c.first, c.second.ok_or(PlanError::Unmeasurable)?];
    for r in &mut refs {
        *r = match to {
            ArcCondition::Centre if is_rim(model, *r) => at(r.geo, PointPos::Mid),
            ArcCondition::Min if is_centre(model, *r) => edge(r.geo),
            _ => *r,
        };
    }
    // the engine's order: a point before a rim or a line, a rim before a
    // line
    let [a, b] = refs;
    let swap = match (is_rim(model, a), is_rim(model, b)) {
        (true, false) => b.pos != PointPos::None,
        (false, true) => a.pos == PointPos::None,
        _ => a.pos == PointPos::None && b.pos != PointPos::None,
    };
    if swap {
        refs = [b, a];
    }
    let kind = match to {
        ArcCondition::Min => ConstraintKind::Distance,
        ArcCondition::Centre => c.kind,
    };
    if to == ArcCondition::Min {
        let (_, _, d) = rim_ends(model, &refs).ok_or(PlanError::Unmeasurable)?;
        let eps = 1e-9 * (1.0 + d.abs());
        if d < -eps {
            return Err(PlanError::Overlap);
        }
        if d <= eps {
            return Err(if refs[0].pos == PointPos::None {
                PlanError::Touches
            } else {
                PlanError::OnRim
            });
        }
    } else if refs[0] == refs[1] {
        return Err(PlanError::SamePoint);
    }
    let spec = DimSpec {
        kind,
        refs: refs.to_vec(),
        value: 0.0,
        driving: c.driving,
    };
    let v = measure(model, &spec).ok_or(PlanError::Unmeasurable)?;
    if v < 1e-9 {
        return Err(PlanError::Coincident);
    }
    let value = match kind {
        // a horizontal or vertical distance is signed, first to second
        ConstraintKind::DistanceX | ConstraintKind::DistanceY => {
            let axis = usize::from(kind == ConstraintKind::DistanceY);
            let (a, b) = (
                point(model, refs[0]).ok_or(PlanError::Gone(words::POINT.text()))?,
                point(model, refs[1]).ok_or(PlanError::Gone(words::POINT.text()))?,
            );
            if b[axis] < a[axis] { -v } else { v }
        }
        _ => v,
    };
    Ok(Constraint {
        kind,
        first: refs[0],
        second: Some(refs[1]),
        value: Some(value),
        ..c.clone()
    })
}

/// A radius dimension as a diameter or back (Display as
/// Diameter / Radius): the same curve held the same, its value doubled or
/// halved, a bound expression with it. `None` where `c` is neither or is
/// already `kind`.
pub fn as_round(c: &Constraint, kind: ConstraintKind) -> Option<Constraint> {
    use ConstraintKind as K;
    if !matches!(c.kind, K::Radius | K::Diameter)
        || !matches!(kind, K::Radius | K::Diameter)
        || c.kind == kind
        || c.second.is_some()
    {
        return None;
    }
    let to_diameter = kind == K::Diameter;
    let k = if to_diameter { 2.0 } else { 0.5 };
    Some(Constraint {
        kind,
        value: c.value.map(|v| v * k),
        expression: c
            .expression
            .as_deref()
            .map(|e| doubled_or_halved(e, to_diameter)),
        ..c.clone()
    })
}

/// An expression times two or over two, undoing the other where it is
/// one: `=r` and `=2*(r)` back and forth, never `=(2*(r))/2`.
fn doubled_or_halved(text: &str, double: bool) -> String {
    let body = text.trim().trim_start_matches('=').trim();
    // `inner` alone in its parentheses: they close at its end only
    let whole = |inner: &str| {
        let mut depth = 0i32;
        for ch in inner.chars() {
            depth += match ch {
                '(' => 1,
                ')' => -1,
                _ => 0,
            };
            if depth < 0 {
                return false;
            }
        }
        depth == 0
    };
    let undone = if double {
        body.strip_prefix('(').and_then(|b| b.strip_suffix(")/2"))
    } else {
        body.strip_prefix("2*(").and_then(|b| b.strip_suffix(')'))
    };
    match undone {
        Some(inner) if whole(inner) => format!("={inner}"),
        _ if double => format!("=2*({body})"),
        _ => format!("=({body})/2"),
    }
}

/// Scale Sketch on First Dimension: the sketch
/// once its first dimension, `id`, is set to `value`, all of it scaled
/// about the origin to that rather than what the dimension measures moved
/// alone, so a shape drawn roughly to proportion comes out at its size;
/// with the scale, for the view to follow. Every curve scales but a
/// control point's circle, which only moves (its radius is the point's
/// weight); each label keeps its place beside what it measures; `id` reads
/// `value`. Every relation holds as it did, to the origin and the axes
/// too. `None` where a scaling changes nothing or would break something:
/// the dimension must be a driving length, distance, radius or diameter
/// of the sketch's own curves and the sketch's only dimension, with
/// nothing fixed and nothing held to the model.
pub fn scaled_to_first(
    model: &SketchModel,
    id: ConstraintId,
    value: f64,
) -> Option<(SketchState, f64)> {
    use ConstraintKind as K;
    let refs = |c: &Constraint| {
        [Some(c.first), c.second, c.third]
            .into_iter()
            .flatten()
            .all(|r| !r.geo.is_external())
    };
    let c = model.state.constraints.iter().find(|c| c.id == id)?;
    let sizes = matches!(
        c.kind,
        K::Distance | K::DistanceX | K::DistanceY | K::Radius | K::Diameter
    ) && c.driving
        && refs(c);
    let alone = model.state.constraints.iter().all(|o| {
        o.id == id
            || model.is_internal_constraint(o)
            || (!o.kind.is_dimensional() && !matches!(o.kind, K::Fix | K::Other) && refs(o))
    });
    let factor = value / c.value?.abs();
    if !sizes || !alone || !factor.is_finite() || factor <= 0.0 || (factor - 1.0).abs() < 1e-9 {
        return None;
    }
    let t = Transform::Scale {
        about: [0.0, 0.0],
        factor,
    };
    let mut state = model.state.clone();
    for item in &mut state.geometry {
        item.geometry = match item.geometry {
            Geometry::Circle { center, radius } if model.is_control_point(item.id) => {
                Geometry::Circle {
                    center: t.point(center),
                    radius,
                }
            }
            ref geometry => t.apply(geometry),
        };
    }
    for k in &mut state.constraints {
        if let Some(label) = &mut k.label {
            label.distance *= factor;
            // a round or angle dimension's is an angle round its centre
            if !matches!(k.kind, K::Radius | K::Diameter | K::Angle) {
                label.position *= factor;
            }
        }
        if k.id == id {
            k.value = Some(datum_for(c, value));
        }
    }
    Some((state, factor))
}

/// Text of a dimension: `40`, `12.5`, `30°`, `R14`, `(25)` for a
/// reference; its number in the document's units, unwritten.
pub fn label(s: &DimSpec, units: Units) -> cad_words::Shown {
    let q = if s.is_angle() {
        Quantity::Angle
    } else {
        Quantity::Length
    };
    let number = units.number(s.value, q);
    let v = number.kept();
    let text = match s.kind {
        ConstraintKind::Angle => format!("{v}°"),
        ConstraintKind::Radius => format!("R{v}"),
        // a width across a centreline is a length
        ConstraintKind::Diameter if s.refs.len() == 1 => format!("⌀{v}"),
        _ => v.to_owned(),
    };
    cad_words::Shown::new(if s.driving { text } else { format!("({text})") })
}

/// How a dimension is drawn, sketch coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DimLayout {
    pub lines: Vec<[Point2; 2]>,
    /// Arrow tips and the direction each points (towards its tip).
    pub arrows: Vec<(Point2, Point2)>,
    /// Arcs: an angle dimension's, and the extensions out to a value
    /// placed past an angle's or an arc's ends. Centre, radius, start
    /// angle, sweep (rad, positive).
    pub arcs: Vec<(Point2, f64, f64, f64)>,
    pub text_at: Point2,
}

/// Where a dimension sits if the user has not placed it: outside the
/// sketch's bounds, `px` sketch units per pixel.
pub fn default_placement(model: &SketchModel, s: &DimSpec, px: f64) -> Option<Point2> {
    if let Some((c, r, dir)) = round_dimension(model, s, None) {
        // Out from the middle of an arc; up and right from a circle.
        return Some(g::add(c, g::scale(dir, r + 40.0 * px)));
    }
    if s.is_angle() {
        let v = angle_vertex(model, s)?;
        let (d1, d2) = angle_dirs(model, s)?;
        let bis = g::normalize(g::add(d1, d2)).unwrap_or(g::perp(d1));
        // an arc's sweep outside it, clear of a pattern's glyph on it
        let reach = swept(model, s).map_or(48.0 * px, |(_, r, ..)| r + 48.0 * px);
        return Some(g::add(v, g::scale(bis, reach)));
    }
    let centre = model
        .bounds()
        .map(|[a, b]| g::midpoint(a, b))
        .unwrap_or([0.0, 0.0]);
    let (a, b, u) = linear_ends(model, s)?;
    let n = g::perp(u);
    let mid = g::midpoint(a, b);
    let side = if g::dot(g::sub(mid, centre), n) < 0.0 {
        -1.0
    } else {
        1.0
    };
    // Clear of the geometry by 40 px on the outer side (relation badges
    // sit at 15 px, between the entity and its dimension).
    let far = match s.kind {
        ConstraintKind::DistanceX => {
            if side > 0.0 {
                a[1].max(b[1])
            } else {
                a[1].min(b[1])
            }
        }
        ConstraintKind::DistanceY => {
            if side > 0.0 {
                a[0].max(b[0])
            } else {
                a[0].min(b[0])
            }
        }
        _ => 0.0,
    };
    Some(match s.kind {
        ConstraintKind::DistanceX => [mid[0], far + side * 40.0 * px],
        ConstraintKind::DistanceY => [far + side * 40.0 * px, mid[1]],
        _ => g::add(mid, g::scale(n, side * 40.0 * px)),
    })
}

/// The two measured points and the measuring direction of a linear
/// dimension (for an angle, the first line).
pub fn linear_ends(model: &SketchModel, s: &DimSpec) -> Option<(Point2, Point2, Point2)> {
    let r = &s.refs;
    let (a, b) = match (s.kind, r.as_slice()) {
        (ConstraintKind::Angle, [e, ..]) => line(model, e.geo)?,
        (_, [e]) if e.pos == PointPos::None => line(model, e.geo)?,
        (_, [p]) => ([0.0, 0.0], point(model, *p)?),
        (ConstraintKind::Distance, [a, b]) if is_rim(model, *a) || is_rim(model, *b) => {
            let (p, q, _) = rim_ends(model, r)?;
            (p, q)
        }
        (ConstraintKind::Distance, [p, e]) if e.pos == PointPos::None => {
            let (la, lb) = line(model, e.geo)?;
            let pp = point(model, *p)?;
            (g::project_on_line(pp, la, lb), pp)
        }
        (ConstraintKind::Offset, _) => offset_ends(model, r)?,
        (ConstraintKind::Diameter, [_, _]) => across_ends(model, r)?,
        (_, [p, q, ..]) => (point(model, *p)?, point(model, *q)?),
        _ => return None,
    };
    let u = match s.kind {
        ConstraintKind::DistanceX => [1.0, 0.0],
        ConstraintKind::DistanceY => [0.0, 1.0],
        _ => g::normalize(g::sub(b, a)).unwrap_or([1.0, 0.0]),
    };
    Some((a, b, u))
}

/// Where a linear dimension placed at `placement` has its extension lines
/// start, and its measuring direction: its measured points
/// ([`linear_ends`]) moved along the extension lines to where what they
/// measure comes nearest the dimension line, so an extension line reaches
/// only to the outermost extent of what it measures and never runs into it
/// or along a line of the sketch. Each moves
/// along its extension line only, so the dimension line's ends stay where
/// they are. What the sketcher and a drawing draw from.
pub fn extension_ends(
    model: &SketchModel,
    s: &DimSpec,
    placement: Point2,
) -> Option<(Point2, Point2, Point2)> {
    let (a, b, u) = linear_ends(model, s)?;
    let n = g::perp(u);
    let qa = g::add(a, g::scale(n, g::dot(g::sub(placement, a), n)));
    let qb = g::add(b, g::scale(n, g::dot(g::sub(placement, b), n)));
    // A point's distance from a line: the line's end of the dimension runs
    // along the line, so its extension starts where the line itself is
    // nearest, not at the point's foot on the line run on past its end (a
    // line below a rectangle's corner drew its extension up from level
    // with the corner, far above the line, the wrong way); none where the
    // dimension line meets the line.
    let a = match (s.kind, s.refs.as_slice()) {
        (ConstraintKind::Distance, [p, e])
            if e.pos == PointPos::None && p.pos != PointPos::None && !is_rim(model, *p) =>
        {
            match line(model, e.geo) {
                Some((la, lb)) => g::closest_on_segment(qa, la, lb).0,
                None => a,
            }
        }
        _ => a,
    };
    // the whole width about a centreline: from a line, its extension where
    // the line is nearest, its mirror's where that is mirrored
    let (a, b) = match (s.kind, s.refs.as_slice()) {
        (ConstraintKind::Diameter, [p, c]) => match (line(model, p.geo), line(model, c.geo)) {
            (Some((la, lb)), Some((ca, cb))) => {
                let near = g::closest_on_segment(qb, la, lb).0;
                let foot = g::project_on_line(near, ca, cb);
                (g::sub(g::scale(foot, 2.0), near), near)
            }
            _ => (a, b),
        },
        _ => (a, b),
    };
    // A point on a line that runs the way of its extension line (two
    // parallel lines' distance, kept from one line's start; a rectangle's
    // width by its far corners): the extension starts at that line's end
    // nearest the dimension line, never drawn over the line.
    Some((
        slide_along_lines(model, a, qa),
        slide_along_lines(model, b, qb),
        u,
    ))
}

/// `p` carried toward `q` along each line of the sketch through it that
/// runs the way from `p` to `q`, to that line's point nearest `q`, never
/// past it: where an extension line from `p` to `q` stops lying on the
/// sketch's lines. Lines end to end are followed on.
fn slide_along_lines(model: &SketchModel, mut p: Point2, q: Point2) -> Point2 {
    let Some(dir) = g::normalize(g::sub(q, p)) else {
        return p;
    };
    let all = model.state.lines();
    let lines = all.along(p, dir);
    let size = all.size.max(g::length(p)).max(g::length(q));
    let eps = 1e-9 * (1.0 + size);
    // each step moves `p` on to a line's end, so a chain of n lines takes n
    for _ in 0..all.count.min(32) {
        let mut moved = false;
        for &(a, b) in &lines {
            let Some(along) = g::normalize(g::sub(b, a)) else {
                continue;
            };
            // the way the extension line runs, and through `p`
            if g::cross(along, dir).abs() > 1e-9 {
                continue;
            }
            if g::distance(g::closest_on_segment(p, a, b).0, p) > eps {
                continue;
            }
            let (to, _) = g::closest_on_segment(q, a, b);
            if g::dot(g::sub(to, p), dir) > eps {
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

/// An angle dimension's two directions (one line: from the horizontal).
pub fn angle_dirs(model: &SketchModel, s: &DimSpec) -> Option<(Point2, Point2)> {
    if let Some((_, _, d1, d2)) = swept(model, s) {
        return Some((d1, d2));
    }
    match s.refs.as_slice() {
        [e] => {
            let (a, b) = line(model, e.geo)?;
            Some(([1.0, 0.0], g::normalize(g::sub(b, a))?))
        }
        [e1, e2, ..] => {
            let (a1, b1) = directed(model, *e1)?;
            let (a2, b2) = directed(model, *e2)?;
            Some((g::normalize(g::sub(b1, a1))?, g::normalize(g::sub(b2, a2))?))
        }
        _ => None,
    }
}

/// Where an angle dimension's lines meet (one line: its start).
pub fn angle_vertex(model: &SketchModel, s: &DimSpec) -> Option<Point2> {
    if let Some((c, ..)) = swept(model, s) {
        return Some(c);
    }
    match s.refs.as_slice() {
        [e] => Some(line(model, e.geo)?.0),
        [e1, e2, ..] => {
            let (a1, b1) = line(model, e1.geo)?;
            let (a2, b2) = line(model, e2.geo)?;
            g::intersect_lines(a1, b1, a2, b2).or(Some(a1))
        }
        _ => None,
    }
}

/// A radius or diameter dimension's centre, radius and the direction from
/// the centre to where it reads (towards `placement`, or by default the
/// arc's middle, a circle's [`corner`]).
pub fn round_dimension(
    model: &SketchModel,
    s: &DimSpec,
    placement: Option<Point2>,
) -> Option<(Point2, f64, Point2)> {
    // a diameter across a centreline is a width
    if !matches!(s.kind, ConstraintKind::Radius | ConstraintKind::Diameter) || s.refs.len() != 1 {
        return None;
    }
    let geo = s.refs.first()?.geo;
    let (c, r, mid) = round(model, geo)?;
    let dir = placement
        .and_then(|p| g::normalize(g::sub(p, c)))
        .unwrap_or_else(|| {
            let a = mid.unwrap_or_else(|| corner(model, geo, c));
            [a.cos(), a.sin()]
        });
    Some((c, r, dir))
}

/// The way out of circle `geo`, centred on `c`, its dimension reads until it
/// is placed (rad): up and right, and the next circle about the same centre
/// at the next corner round, or the two read one over the other (a post and
/// its hole); past the fourth, between the corners.
fn corner(model: &SketchModel, geo: GeoId, c: Point2) -> f64 {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_8};
    let before = model
        .state
        .geometry
        .iter()
        .take_while(|i| i.id != geo)
        .filter(|i| matches!(i.geometry, Geometry::Circle { center, .. } if g::distance(center, c) < 1e-6))
        .count();
    FRAC_PI_4 + FRAC_PI_2 * (before % 4) as f64 + FRAC_PI_8 * ((before / 4) % 4) as f64
}

/// The direction an angle dimension's arc is centred on, as an angle.
fn bisector(d1: Point2, d2: Point2) -> f64 {
    let mut sweep = g::signed_angle(d1, d2);
    if sweep < 0.0 {
        sweep += std::f64::consts::TAU;
    }
    d1[1].atan2(d1[0]) + sweep / 2.0
}

/// Where a dimension placed at `placement` keeps its label, relative to
/// what it measures ([`DimLabel`]), so it moves with the geometry.
pub fn label_at(model: &SketchModel, s: &DimSpec, placement: Point2) -> Option<DimLabel> {
    if let Some((c, _, _)) = round_dimension(model, s, None) {
        let d = g::sub(placement, c);
        return Some(DimLabel {
            distance: g::length(d),
            position: d[1].atan2(d[0]),
        });
    }
    if s.is_angle() {
        let v = angle_vertex(model, s)?;
        let (d1, d2) = angle_dirs(model, s)?;
        let d = g::sub(placement, v);
        return Some(DimLabel {
            distance: g::length(d),
            position: d[1].atan2(d[0]) - bisector(d1, d2),
        });
    }
    let (a, b, u) = linear_ends(model, s)?;
    let d = g::sub(placement, g::midpoint(a, b));
    Some(DimLabel {
        distance: g::dot(d, g::perp(u)),
        position: g::dot(d, u),
    })
}

/// The placement a [`DimLabel`] stands for in the current geometry: the
/// inverse of [`label_at`].
pub fn placement_of(model: &SketchModel, s: &DimSpec, label: DimLabel) -> Option<Point2> {
    let polar = |o: Point2, angle: f64| {
        g::add(
            o,
            [label.distance * angle.cos(), label.distance * angle.sin()],
        )
    };
    if let Some((c, _, _)) = round_dimension(model, s, None) {
        return Some(polar(c, label.position));
    }
    if s.is_angle() {
        let v = angle_vertex(model, s)?;
        let (d1, d2) = angle_dirs(model, s)?;
        return Some(polar(v, bisector(d1, d2) + label.position));
    }
    let (a, b, u) = linear_ends(model, s)?;
    let m = g::midpoint(a, b);
    Some(g::add(
        m,
        g::add(
            g::scale(g::perp(u), label.distance),
            g::scale(u, label.position),
        ),
    ))
}

/// Where a dimension goes: where the user left it, else clear of the
/// sketch ([`default_placement`]); `px` sketch units per pixel.
pub fn placed(
    model: &SketchModel,
    s: &DimSpec,
    label: Option<DimLabel>,
    px: f64,
) -> Option<Point2> {
    label
        .and_then(|l| placement_of(model, s, l))
        .or_else(|| default_placement(model, s, px))
}

/// Where each of the sketch's dimensions reads, its value's middle, as
/// the editor draws them (where left, else clear of the sketch; locks
/// are no dimensions); `px` sketch units per pixel. Framing the whole
/// sketch takes these in beside its curves.
pub fn values_at(model: &SketchModel, px: f64) -> Vec<Point2> {
    model
        .state
        .constraints
        .iter()
        .filter(|c| !model.is_lock(c))
        .filter_map(|c| {
            let s = DimSpec::from_constraint(c)?;
            let at = placed(model, &s, c.label, px)?;
            Some(layout(model, &s, at, px).map_or(at, |l| l.text_at))
        })
        .collect()
}

/// Lays out a dimension placed at `placement`; `px` is sketch units per
/// pixel (gaps and overshoots are in pixels).
pub fn layout(model: &SketchModel, s: &DimSpec, placement: Point2, px: f64) -> Option<DimLayout> {
    use std::f64::consts::TAU;
    if let Some((c, r, dir)) = round_dimension(model, s, Some(placement)) {
        // A leader from the centre (a diameter: across) through the curve
        // to the value, wherever it was put: outside, inside, or past an
        // arc's ends, where the arc runs on to meet it.
        let near = g::add(c, g::scale(dir, r));
        let dist = g::distance(placement, c);
        let text = if dist < 1e-9 { near } else { placement };
        let end = if dist > r { text } else { near };
        let (from, arrows) = if s.kind == ConstraintKind::Diameter {
            let far = g::sub(c, g::scale(dir, r));
            (far, vec![(near, dir), (far, g::scale(dir, -1.0))])
        } else if dist > r {
            // Read outside: the arrow comes in from the value, on the
            // background rather than over the face it measures.
            (c, vec![(near, g::scale(dir, -1.0))])
        } else {
            (c, vec![(near, dir)])
        };
        let mut arcs = vec![];
        if let Some(Geometry::Arc {
            start_angle,
            end_angle,
            ..
        }) = model
            .geometry(s.refs.first()?.geo)
            .map(|g| g.geometry.clone())
        {
            let sweep = (end_angle - start_angle).rem_euclid(TAU);
            arcs.extend(arc_out_to(c, r, start_angle, sweep, dir[1].atan2(dir[0])));
        }
        return Some(DimLayout {
            lines: vec![[from, end]],
            arrows,
            arcs,
            text_at: text,
        });
    }
    if s.is_angle() {
        let v = angle_vertex(model, s)?;
        let (d1, d2) = angle_dirs(model, s)?;
        let r = g::distance(placement, v).max(16.0 * px);
        let a0 = d1[1].atan2(d1[0]);
        let mut sweep = g::signed_angle(d1, d2);
        if sweep < 0.0 {
            sweep += TAU;
        }
        // The value at the placement's angle, the arc run on to it.
        let at = if g::distance(placement, v) < 1e-9 {
            a0 + sweep / 2.0
        } else {
            (placement[1] - v[1]).atan2(placement[0] - v[0])
        };
        let p0 = g::add(v, g::scale(d1, r));
        let p1 = g::add(v, g::scale(d2, r));
        let mut lines = vec![];
        if s.refs.len() == 1 {
            // the horizontal the angle is measured from
            lines.push([v, g::add(v, [r + 8.0 * px, 0.0])]);
        }
        let mut arcs = vec![(v, r, a0, sweep)];
        arcs.extend(arc_out_to(v, r, a0, sweep, at));
        return Some(DimLayout {
            lines,
            arrows: vec![
                (p0, [a0.sin(), -a0.cos()]),
                (p1, [-(a0 + sweep).sin(), (a0 + sweep).cos()]),
            ],
            arcs,
            text_at: g::add(v, [r * at.cos(), r * at.sin()]),
        });
    }
    let (a, b, u) = linear_ends(model, s)?;
    let n = g::perp(u);
    // Dimension line through the placement, along `u`.
    let qa = g::add(a, g::scale(n, g::dot(g::sub(placement, a), n)));
    let qb = g::add(b, g::scale(n, g::dot(g::sub(placement, b), n)));
    let mut lines = vec![[qa, qb]];
    let (a, b, _) = extension_ends(model, s, placement)?;
    for (p, q) in [(a, qa), (b, qb)] {
        let d = g::sub(q, p);
        let len = g::length(d);
        if len > 3.0 * px {
            let dir = g::scale(d, 1.0 / len);
            lines.push([
                g::add(p, g::scale(dir, 3.0 * px)),
                g::add(q, g::scale(dir, 6.0 * px)),
            ]);
        }
    }
    let span = g::sub(qb, qa);
    let dir = g::normalize(span).unwrap_or(u);
    // The value where it was put along the line; past an arrow the line
    // runs on to it.
    let along = g::dot(g::sub(placement, qa), dir);
    let text = g::add(qa, g::scale(dir, along));
    if along < 0.0 {
        lines.push([text, qa]);
    } else if along > g::length(span) {
        lines.push([qb, text]);
    }
    Some(DimLayout {
        lines,
        arrows: vec![(qa, g::scale(dir, -1.0)), (qb, dir)],
        arcs: vec![],
        text_at: text,
    })
}

/// The arc from the nearer end of the span `start..start + sweep` round to
/// the angle `at`, if `at` is outside the span: where a value placed past
/// an arc's or an angle's end is reached.
fn arc_out_to(
    c: Point2,
    r: f64,
    start: f64,
    sweep: f64,
    at: f64,
) -> Option<(Point2, f64, f64, f64)> {
    use std::f64::consts::TAU;
    let t = (at - start).rem_euclid(TAU);
    if t <= sweep + 1e-9 {
        return None;
    }
    let past_end = t - sweep;
    let before_start = TAU - t;
    Some(if past_end <= before_start {
        (c, r, start + sweep, past_end)
    } else {
        (c, r, start - before_start, before_start)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dimension of the model alone (or the origin)
    /// drives nothing of the sketch's: planned as a reference.
    #[test]
    fn a_dimension_of_the_model_alone_is_planned_as_a_reference() {
        use crate::model::underlay_id;
        use cad_core::ids::{ElementKind, ElementName};
        use cad_protocol::methods::feature::ElementRef;
        use cad_protocol::sketch::{GeometryItem, SketchState, UnderlayItem};
        let mut m = SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [10.0, 0.0],
                },
                construction: false,
            }],
            ..Default::default()
        });
        m.set_underlay(vec![UnderlayItem {
            source: ElementRef {
                object: "Pad".into(),
                element: ElementName::new(ElementKind::Edge, 1),
            },
            geometry: Geometry::Line {
                start: [0.0, 5.0],
                end: [30.0, 5.0],
            },
            in_plane: true,
            crosses: false,
            space: None,
        }]);
        let model = SketchItem::Edge {
            geo: underlay_id(0),
        };
        let own = SketchItem::Edge { geo: GeoId(0) };
        let alone = plan(&m, &[model], [15.0, 9.0]).unwrap();
        assert!(!alone.driving);
        assert!((alone.value - 30.0).abs() < 1e-9);
        let to_it = plan(&m, &[model, own], [5.0, 9.0]).unwrap();
        assert!(to_it.driving);
        assert!((to_it.value - 5.0).abs() < 1e-9);
        let corner = SketchItem::Point {
            geo: underlay_id(0),
            pos: PointPos::Start,
        };
        assert!(
            !plan(&m, &[corner], [3.0, 3.0]).unwrap().driving,
            "from the origin"
        );
    }

    use cad_protocol::sketch::{GeometryItem, SketchState};

    fn model() -> SketchModel {
        let line = |id, start, end| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [40.0, 0.0]),
                line(1, [40.0, 0.0], [40.0, 25.0]),
                line(2, [0.0, 10.0], [30.0, 40.0]),
                line(3, [0.0, 30.0], [40.0, 30.0]),
            ],
            ..Default::default()
        })
    }

    fn e(i: i32) -> SketchItem {
        SketchItem::Edge { geo: GeoId(i) }
    }

    #[test]
    fn a_line_measures_its_length_or_a_projection() {
        let m = model();
        let s = plan(&m, &[e(0)], [20.0, -8.0]).unwrap();
        assert_eq!((s.kind, s.value), (ConstraintKind::Distance, 40.0));
        assert_eq!(s.describe(&m), "Length");
        // slanted line: beside it aligned, above it horizontal, right of it vertical
        let s = plan(&m, &[e(2)], [10.0, 30.0]).unwrap();
        assert_eq!(s.kind, ConstraintKind::Distance);
        assert!((s.value - 42.426).abs() < 1e-3);
        let s = plan(&m, &[e(2)], [15.0, 60.0]).unwrap();
        assert_eq!((s.kind, s.value), (ConstraintKind::DistanceX, 30.0));
        let s = plan(&m, &[e(2)], [60.0, 30.0]).unwrap();
        assert_eq!((s.kind, s.value), (ConstraintKind::DistanceY, 30.0));
        assert_eq!(label(&s, Units::MM), "30");
    }

    /// An extension line never lies along a line of the
    /// sketch. The distance between a rectangle's sides, placed below it,
    /// starts its extension lines at the bottom corners (the left side in
    /// two, followed on), and placed above it at the top ones.
    #[test]
    fn extension_lines_start_off_the_lines_they_would_lie_on() {
        let line = |id, start, end| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [40.0, 0.0]),
                line(1, [40.0, 0.0], [40.0, 20.0]),
                line(2, [40.0, 20.0], [0.0, 20.0]),
                line(3, [0.0, 20.0], [0.0, 8.0]),
                line(4, [0.0, 8.0], [0.0, 0.0]),
            ],
            ..Default::default()
        });
        let s = plan(&m, &[e(3), e(1)], [20.0, -10.0]).unwrap();
        assert_eq!((s.kind, s.value), (ConstraintKind::Distance, 40.0));
        let ends = |at: Point2| {
            let (a, b, _) = extension_ends(&m, &s, at).unwrap();
            if a[0] < b[0] { (a, b) } else { (b, a) }
        };
        let (a, b) = ends([20.0, -10.0]);
        assert!(
            g::distance(a, [0.0, 0.0]) < 1e-9 && g::distance(b, [40.0, 0.0]) < 1e-9,
            "below: {a:?} {b:?}"
        );
        let (a, b) = ends([20.0, 30.0]);
        assert!(
            g::distance(a, [0.0, 20.0]) < 1e-9 && g::distance(b, [40.0, 20.0]) < 1e-9,
            "above: {a:?} {b:?}"
        );
    }

    #[test]
    fn pairs_make_distances_and_angles() {
        let m = model();
        let p = SketchItem::Point {
            geo: GeoId(1),
            pos: PointPos::End,
        };
        let s = plan(&m, &[p, e(0)], [50.0, 10.0]).unwrap();
        assert_eq!((s.kind, s.value), (ConstraintKind::Distance, 25.0));
        assert_eq!(s.describe(&m), "Distance to line");
        let s = plan(&m, &[e(0), e(3)], [0.0, 0.0]).unwrap();
        assert_eq!(
            (s.kind, s.value),
            (ConstraintKind::Distance, 30.0),
            "parallel"
        );
        let s = plan(&m, &[e(1), e(0)], [30.0, 10.0]).unwrap();
        assert_eq!(s.kind, ConstraintKind::Angle);
        assert!(
            (s.value - 90.0).abs() < 1e-9,
            "ordered so the angle is positive"
        );
        assert_eq!(label(&s, Units::MM), "90°");
        // a point alone measures from the origin; horizontally from below
        let s = plan(&m, &[p], [20.0, -10.0]).unwrap();
        assert_eq!((s.kind, s.value), (ConstraintKind::DistanceX, 40.0));
        assert!(plan(&m, &[SketchItem::origin()], [1.0, 1.0]).is_err());
    }

    #[test]
    fn two_lines_measure_the_angle_the_cursor_is_in() {
        // a triangle: the corner at R between the base (drawn L to R) and the right
        // side (drawn T to R) is 60.1° inside.
        let line = |id, start, end| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 2.0]),
                line(1, [3.0, 10.0], [10.0, 2.0]),
            ],
            ..Default::default()
        });
        let inside = 180.0 - (8.0f64.atan2(-7.0) - 2.0f64.atan2(10.0)).to_degrees();
        let r = [10.0, 2.0];
        for (cursor, want) in [
            ([8.0, 3.0], inside),
            ([12.0, 1.0], inside),
            ([12.0, 4.0], 180.0 - inside),
            ([8.0, 0.5], 180.0 - inside),
        ] {
            let s = plan(&m, &[e(0), e(1)], cursor).unwrap();
            assert!(
                (s.value - want).abs() < 1e-9,
                "{cursor:?}: {} not {want}",
                s.value
            );
            assert!((measure(&m, &s).unwrap() - want).abs() < 1e-9);
            // the arc is drawn round the cursor's side of the corner
            let (d1, d2) = angle_dirs(&m, &s).unwrap();
            let mid = bisector(d1, d2);
            assert!(
                g::dot([mid.cos(), mid.sin()], g::sub(cursor, r)) > 0.0,
                "{cursor:?}"
            );
        }
    }

    /// An angle the engine holds negative is the same
    /// sector taken from the other line: shown so, its arc, label and
    /// measure agree with what the engine solves, and a value typed for
    /// it keeps the engine's sign instead of turning the line over.
    #[test]
    fn a_negative_angle_reads_from_the_other_line_and_keeps_its_sign() {
        let line = |id, start, end| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        // the base runs right, the side up at 60°: 60 anticlockwise from
        // the base, which is -60 from the side
        let m = SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [0.0, 0.0], [5.0, 8.660_254_037_844_386]),
            ],
            ..Default::default()
        });
        let r = |geo| GeoRef {
            geo: GeoId(geo),
            pos: PointPos::None,
        };
        let held = Constraint {
            id: cad_protocol::sketch::ConstraintId(0),
            kind: ConstraintKind::Angle,
            first: r(1),
            second: Some(r(0)),
            third: None,
            value: Some(-60.0),
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        let s = DimSpec::from_constraint(&held).unwrap();
        assert_eq!(s.refs, vec![r(0), r(1)]);
        assert!((s.value - 60.0).abs() < 1e-9);
        assert!((measure(&m, &s).unwrap() - 60.0).abs() < 1e-9);
        assert_eq!(datum_for(&held, 50.0), -50.0);
        // one held positive is as it is
        let plain = Constraint {
            first: r(0),
            second: Some(r(1)),
            value: Some(60.0),
            ..held.clone()
        };
        let s = DimSpec::from_constraint(&plain).unwrap();
        assert_eq!(s.refs, vec![r(0), r(1)]);
        assert!((measure(&m, &s).unwrap() - 60.0).abs() < 1e-9);
        assert_eq!(datum_for(&plain, 50.0), 50.0);
    }

    /// Where each dimension reads: one placed where the
    /// user left it, one clear of the sketch.
    #[test]
    fn each_dimension_reads_where_it_is_drawn() {
        let mut m = model();
        let length = plan(&m, &[e(0)], [20.0, -8.0]).unwrap();
        let far = label_at(&m, &length, [20.0, -60.0]).unwrap();
        let mut state = m.state.clone();
        for (id, label) in [(0, Some(far)), (1, None)] {
            state.constraints.push(Constraint {
                id: cad_protocol::sketch::ConstraintId(id),
                kind: length.kind,
                first: length.refs[0],
                second: None,
                third: None,
                value: Some(40.0),
                name: None,
                driving: true,
                active: true,
                label,
                expression: None,
            });
        }
        m.set_state(state);
        let at = values_at(&m, 0.1);
        assert_eq!(at.len(), 2);
        assert!(g::distance(at[0], [20.0, -60.0]) < 1e-9, "{:?}", at[0]);
        assert_eq!(at[1], default_placement(&m, &length, 0.1).unwrap());
    }

    #[test]
    fn labels_round_trip_and_follow_the_geometry() {
        let mut m = model();
        let mut state = m.state.clone();
        state.geometry.push(GeometryItem {
            id: GeoId(9),
            geometry: Geometry::Arc {
                center: [0.0, 0.0],
                radius: 5.0,
                start_angle: 0.0,
                end_angle: std::f64::consts::FRAC_PI_2,
            },
            construction: false,
        });
        m.set_state(state);
        let near = |a: Point2, b: Point2| g::distance(a, b) < 1e-9;
        let specs = [
            plan(&m, &[e(0)], [20.0, -8.0]).unwrap(),
            plan(&m, &[e(0), e(2)], [5.0, 5.0]).unwrap(),
            plan(&m, &[e(9)], [8.0, 8.0]).unwrap(),
        ];
        for s in &specs {
            for p in [[20.0, -8.0], [-3.0, 12.5], [7.0, 7.0]] {
                let l = label_at(&m, s, p).unwrap();
                assert!(
                    near(placement_of(&m, s, l).unwrap(), p),
                    "{:?} {p:?}",
                    s.kind
                );
            }
        }
        // The bottom edge's length, 8 below it: still 8 below once the
        // edge moves up by 10.
        let l = label_at(&m, &specs[0], [20.0, -8.0]).unwrap();
        let mut moved = m.state.clone();
        moved.geometry[0].geometry = Geometry::Line {
            start: [0.0, 10.0],
            end: [40.0, 10.0],
        };
        m.set_state(moved);
        assert!(near(placement_of(&m, &specs[0], l).unwrap(), [20.0, 2.0]));
        assert!(near(
            placed(&m, &specs[0], None, 0.1).unwrap(),
            default_placement(&m, &specs[0], 0.1).unwrap()
        ));
    }

    #[test]
    fn arcs_take_a_radius_and_circles_a_diameter() {
        let mut m = model();
        let mut state = m.state.clone();
        state.geometry.push(GeometryItem {
            id: GeoId(9),
            geometry: Geometry::Arc {
                center: [0.0, 0.0],
                radius: 5.0,
                start_angle: 0.0,
                end_angle: std::f64::consts::FRAC_PI_2,
            },
            construction: true,
        });
        state.geometry.push(GeometryItem {
            id: GeoId(10),
            geometry: Geometry::Circle {
                center: [20.0, 0.0],
                radius: 3.0,
            },
            construction: false,
        });
        m.set_state(state);
        // by their centres as by themselves
        let centre = |i| SketchItem::Point {
            geo: GeoId(i),
            pos: PointPos::Mid,
        };
        for i in [9, 10] {
            let whole = plan(&m, &[e(i)], [10.0, 10.0]).unwrap();
            assert_eq!(plan(&m, &[centre(i)], [10.0, 10.0]).unwrap(), whole);
        }
        let arc = plan(&m, &[e(9)], [10.0, 10.0]).unwrap();
        assert_eq!((arc.kind, arc.value), (ConstraintKind::Radius, 5.0));
        assert_eq!(label(&arc, Units::MM), "R5");
        let l = layout(&m, &arc, [10.0, 0.0], 0.1).unwrap();
        assert_eq!(
            l.lines,
            vec![[[0.0, 0.0], [10.0, 0.0]]],
            "centre to the value"
        );
        assert_eq!(l.arrows, vec![([5.0, 0.0], [-1.0, 0.0])], "in from outside");
        let inside = layout(&m, &arc, [2.0, 0.0], 0.1).unwrap();
        assert_eq!(
            inside.arrows,
            vec![([5.0, 0.0], [1.0, 0.0])],
            "out from inside"
        );
        assert_eq!(inside.text_at, [2.0, 0.0], "the value inside the arc");
        assert!(inside.arcs.is_empty());
        // Across the centre from the arc (it spans 0..90°): the arc runs
        // on from its nearer end to meet the leader.
        let across = layout(&m, &arc, [-10.0, 0.0], 0.1).unwrap();
        assert_eq!(across.text_at, [-10.0, 0.0]);
        assert_eq!(across.arcs.len(), 1);
        let (_, r, a0, sweep) = across.arcs[0];
        assert_eq!(r, 5.0);
        assert!((a0 - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        assert!((sweep - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        let p = default_placement(&m, &arc, 0.1).unwrap();
        assert!(
            p[0] > 0.0 && (p[0] - p[1]).abs() < 1e-9,
            "off the arc's middle: {p:?}"
        );
        let circle = plan(&m, &[e(10)], [0.0, 0.0]).unwrap();
        assert_eq!((circle.kind, circle.value), (ConstraintKind::Diameter, 6.0));
        let l = layout(&m, &circle, [30.0, 0.0], 0.1).unwrap();
        assert_eq!(
            l.lines,
            vec![[[17.0, 0.0], [30.0, 0.0]]],
            "across, out to the value"
        );
        assert_eq!(l.arrows.len(), 2);
        // with something else, from the centre
        let s = plan(&m, &[e(9), e(3)], [0.0, 15.0]).unwrap();
        assert_eq!(s.refs, vec![at(GeoId(9), PointPos::Mid), edge(GeoId(3))]);
        assert_eq!(s.value, 30.0);
    }

    /// Circles about one centre read each at a corner of its own until
    /// placed, a circle alone up and right as ever.
    #[test]
    fn circles_about_one_centre_read_apart() {
        let item = |id, center, radius| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Circle { center, radius },
            construction: false,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                item(0, [5.0, 5.0], 3.5),
                item(1, [5.0, 5.0], 1.4),
                item(2, [40.0, 5.0], 2.0),
            ],
            ..Default::default()
        });
        let way = |geo| {
            let s = plan(&m, &[SketchItem::Edge { geo: GeoId(geo) }], [0.0, 0.0]).unwrap();
            let (c, _, _) = round_dimension(&m, &s, None).unwrap();
            let p = default_placement(&m, &s, 0.1).unwrap();
            [p[0] > c[0], p[1] > c[1]]
        };
        assert_eq!(
            [way(0), way(1), way(2)],
            [[true, true], [false, true], [true, true]]
        );
    }

    /// An arc or circle with a line, a point or another
    /// measures from its centre, or (Shift as it is picked) from its rim
    /// where it comes nearest, in the engine's order of refs.
    #[test]
    fn round_curves_measure_from_their_centres_or_their_rims() {
        let item = |id, geometry| GeometryItem {
            id: GeoId(id),
            geometry,
            construction: false,
        };
        let circle = |id, center, radius| item(id, Geometry::Circle { center, radius });
        let m = SketchModel::new(SketchState {
            geometry: vec![
                item(
                    0,
                    Geometry::Line {
                        start: [0.0, 0.0],
                        end: [40.0, 0.0],
                    },
                ),
                circle(1, [20.0, 15.0], 5.0),
                circle(2, [50.0, 15.0], 3.0),
                // tangent to the line
                circle(3, [-10.0, 4.0], 4.0),
                // across the first circle's rim
                circle(4, [24.0, 15.0], 3.0),
                item(5, Geometry::Point { at: [20.0, 10.0] }),
            ],
            ..Default::default()
        });
        let end = SketchItem::Point {
            geo: GeoId(0),
            pos: PointPos::End,
        };
        // a circle and a line: the centre's distance, either order
        for picks in [[e(1), e(0)], [e(0), e(1)]] {
            let s = plan(&m, &picks, [30.0, 8.0]).unwrap();
            assert_eq!(s.kind, ConstraintKind::Distance);
            assert_eq!(s.refs, vec![at(GeoId(1), PointPos::Mid), edge(GeoId(0))]);
            assert_eq!(s.value, 15.0);
            assert_eq!(s.describe(&m), "Centre to line");
        }
        // ... or the rim's: the circle first, as the engine takes them
        let s = plan_to(&m, &[e(0), e(1)], [30.0, 8.0], &[GeoId(1)]).unwrap();
        assert_eq!(s.refs, vec![edge(GeoId(1)), edge(GeoId(0))]);
        assert_eq!(s.value, 10.0);
        assert_eq!(s.describe(&m), "Rim to line");
        assert_eq!(measure(&m, &s), Some(10.0));
        let (a, b, _) = linear_ends(&m, &s).unwrap();
        assert_eq!((a, b), ([20.0, 0.0], [20.0, 10.0]), "foot to the rim");
        assert!(layout(&m, &s, [30.0, 5.0], 0.1).is_some());
        // two circles: their centres, horizontal as two points level
        let s = plan(&m, &[e(1), e(2)], [35.0, 30.0]).unwrap();
        assert_eq!((s.kind, s.value), (ConstraintKind::DistanceX, 30.0));
        assert_eq!(s.describe(&m), "Horizontal distance");
        let s = plan_to(&m, &[e(1), e(2)], [35.0, 30.0], &[GeoId(1), GeoId(2)]).unwrap();
        assert_eq!((s.kind, s.value), (ConstraintKind::Distance, 22.0));
        assert_eq!(s.describe(&m), "Rim to rim");
        // one to the centre, the other's rim: a point to a rim
        let s = plan_to(&m, &[e(1), e(2)], [35.0, 30.0], &[GeoId(2)]).unwrap();
        assert_eq!(s.refs, vec![at(GeoId(1), PointPos::Mid), edge(GeoId(2))]);
        assert_eq!(s.value, 27.0);
        // a point and a circle: 3-4-5 to the centre, less the radius to
        // the rim
        let s = plan(&m, &[end, e(1)], [45.0, 20.0]).unwrap();
        assert_eq!((s.kind, s.value), (ConstraintKind::Distance, 25.0));
        assert_eq!(s.describe(&m), "Centre distance");
        let s = plan_to(&m, &[e(1), end], [45.0, 20.0], &[GeoId(1)]).unwrap();
        assert_eq!(s.refs, vec![at(GeoId(0), PointPos::End), edge(GeoId(1))]);
        assert_eq!(s.value, 20.0);
        assert_eq!(s.describe(&m), "Distance to rim");
        // nothing between them at the rim
        assert_eq!(
            plan_to(&m, &[e(3), e(0)], [0.0, 0.0], &[GeoId(3)]),
            Err(PlanError::Touches)
        );
        let on = SketchItem::Point {
            geo: GeoId(5),
            pos: PointPos::Start,
        };
        assert_eq!(
            plan_to(&m, &[on, e(1)], [0.0, 0.0], &[GeoId(1)]),
            Err(PlanError::OnRim)
        );
        assert_eq!(
            plan_to(&m, &[e(1), e(4)], [0.0, 0.0], &[GeoId(1), GeoId(4)]),
            Err(PlanError::Overlap)
        );
        // the centres of those still measure
        assert!(plan(&m, &[e(1), e(4)], [22.0, 30.0]).is_ok());
        assert!(wants_more(&m, &[e(1)]));
    }

    fn as_constraint(s: &DimSpec) -> Constraint {
        Constraint {
            id: ConstraintId(0),
            kind: s.kind,
            first: s.refs[0],
            second: s.refs.get(1).copied(),
            third: None,
            value: Some(s.value),
            name: Some("D1".into()),
            driving: s.driving,
            active: true,
            label: Some(DimLabel {
                distance: 6.0,
                position: 2.0,
            }),
            expression: None,
        }
    }

    /// A dimension to an arc or circle switches between
    /// its centre and its rim in place, nothing moved: it reads what it
    /// measures now, its name and label kept.
    #[test]
    fn a_dimension_switches_between_centre_and_rim() {
        let item = |id, geometry| GeometryItem {
            id: GeoId(id),
            geometry,
            construction: false,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                item(
                    0,
                    Geometry::Line {
                        start: [0.0, 0.0],
                        end: [40.0, 0.0],
                    },
                ),
                item(
                    1,
                    Geometry::Circle {
                        center: [20.0, 15.0],
                        radius: 5.0,
                    },
                ),
                item(
                    2,
                    Geometry::Arc {
                        center: [50.0, 15.0],
                        radius: 3.0,
                        start_angle: 0.0,
                        end_angle: 3.0,
                    },
                ),
            ],
            ..Default::default()
        });
        let to_line = as_constraint(&plan(&m, &[e(1), e(0)], [30.0, 8.0]).unwrap());
        assert_eq!(arc_condition(&m, &to_line), Some(ArcCondition::Centre));
        let rim = with_arc_condition(&m, &to_line, ArcCondition::Min).unwrap();
        assert_eq!(
            (rim.first, rim.second),
            (edge(GeoId(1)), Some(edge(GeoId(0))))
        );
        assert_eq!(rim.value, Some(10.0));
        assert_eq!(
            (rim.name.as_deref(), rim.label),
            (Some("D1"), to_line.label)
        );
        assert_eq!(arc_condition(&m, &rim), Some(ArcCondition::Min));
        let back = with_arc_condition(&m, &rim, ArcCondition::Centre).unwrap();
        assert_eq!(back, to_line);
        // two centres level, horizontally: to the rims it is aligned
        let across = as_constraint(&plan(&m, &[e(1), e(2)], [35.0, 30.0]).unwrap());
        assert_eq!(across.kind, ConstraintKind::DistanceX);
        let rims = with_arc_condition(&m, &across, ArcCondition::Min).unwrap();
        assert_eq!(
            (rims.kind, rims.value),
            (ConstraintKind::Distance, Some(22.0))
        );
        let centres = with_arc_condition(&m, &rims, ArcCondition::Centre).unwrap();
        assert_eq!(
            (centres.kind, centres.value),
            (ConstraintKind::Distance, Some(30.0))
        );
        // a line's length has no arc condition
        let length = as_constraint(&plan(&m, &[e(0)], [20.0, -8.0]).unwrap());
        assert_eq!(arc_condition(&m, &length), None);
    }

    /// A radius shows as a diameter and back (Display as
    /// Diameter), its value and a bound expression with it.
    #[test]
    fn a_radius_shows_as_a_diameter_and_back() {
        let mut m = model();
        m.state.geometry.push(GeometryItem {
            id: GeoId(9),
            geometry: Geometry::Arc {
                center: [0.0, 0.0],
                radius: 5.0,
                start_angle: 0.0,
                end_angle: std::f64::consts::FRAC_PI_2,
            },
            construction: false,
        });
        let mut radius = as_constraint(&plan(&m, &[e(9)], [8.0, 8.0]).unwrap());
        assert_eq!(radius.kind, ConstraintKind::Radius);
        radius.expression = Some("=a+b".into());
        let diameter = as_round(&radius, ConstraintKind::Diameter).unwrap();
        assert_eq!(diameter.value, Some(10.0));
        assert_eq!(diameter.expression.as_deref(), Some("=2*(a+b)"));
        assert_eq!(diameter.label, radius.label);
        assert_eq!(
            as_round(&diameter, ConstraintKind::Radius),
            Some(radius.clone())
        );
        assert_eq!(as_round(&radius, ConstraintKind::Radius), None);
        let half = |e: &str| doubled_or_halved(e, false);
        let twice = |e: &str| doubled_or_halved(e, true);
        assert_eq!(half("=d"), "=(d)/2");
        assert_eq!(twice("=(d)/2"), "=d");
        assert_eq!(twice("=(a)+(b)/2"), "=2*((a)+(b)/2)");
        assert_eq!(half("=2*(a)+(b)"), "=(2*(a)+(b))/2");
    }

    #[test]
    fn layout_puts_the_dimension_line_through_the_placement() {
        let m = model();
        let s = plan(&m, &[e(0)], [20.0, -8.0]).unwrap();
        let l = layout(&m, &s, [20.0, -8.0], 0.1).unwrap();
        assert_eq!(l.lines[0], [[0.0, -8.0], [40.0, -8.0]]);
        assert_eq!(l.text_at, [20.0, -8.0]);
        assert_eq!(l.arrows.len(), 2);
        // The value goes where it is put along the line; past an arrow
        // the line runs on to it.
        let off = layout(&m, &s, [55.0, -8.0], 0.1).unwrap();
        assert_eq!(off.text_at, [55.0, -8.0]);
        assert!(off.lines.contains(&[[40.0, -8.0], [55.0, -8.0]]));
        let p = default_placement(&m, &s, 0.1).unwrap();
        assert!(p[1] < 0.0, "bottom edge dimensions below the sketch: {p:?}");
        assert_eq!(Units::MM.number(12.5, Quantity::Length), "12.5");
        assert_eq!(Units::MM.number(40.0, Quantity::Length), "40");
        assert_eq!(
            label(
                &DimSpec {
                    driving: false,
                    ..s
                },
                Units::MM
            ),
            "(40)"
        );
    }

    /// The first dimension of a sketch scales all of it
    /// about the origin, relations and labels kept; a second dimension, a
    /// fixed curve or a link to the model leaves it to move what it
    /// measures alone.
    #[test]
    fn the_first_dimension_scales_the_sketch_about_the_origin() {
        let constraint = |id, kind, first, second, value| Constraint {
            id: ConstraintId(id),
            kind,
            first,
            second,
            third: None,
            value,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        let whole = |geo| GeoRef {
            geo: GeoId(geo),
            pos: PointPos::None,
        };
        let mut m = model();
        m.state.geometry.push(GeometryItem {
            id: GeoId(4),
            geometry: Geometry::Circle {
                center: [20.0, 10.0],
                radius: 5.0,
            },
            construction: false,
        });
        let mut length = constraint(1, ConstraintKind::Distance, whole(0), None, Some(40.0));
        length.label = Some(DimLabel {
            distance: -8.0,
            position: 2.0,
        });
        m.state.constraints = vec![
            constraint(
                0,
                ConstraintKind::Coincident,
                at(GeoId(0), PointPos::Start),
                Some(origin()),
                None,
            ),
            length,
        ];
        let (s, factor) = scaled_to_first(&m, ConstraintId(1), 100.0).unwrap();
        assert_eq!(factor, 2.5);
        assert_eq!(
            s.geometry[0].geometry,
            Geometry::Line {
                start: [0.0, 0.0],
                end: [100.0, 0.0],
            },
            "held to the origin, still there"
        );
        assert_eq!(
            s.geometry[2].geometry,
            Geometry::Line {
                start: [0.0, 25.0],
                end: [75.0, 100.0],
            }
        );
        assert_eq!(
            s.geometry[4].geometry,
            Geometry::Circle {
                center: [50.0, 25.0],
                radius: 12.5,
            }
        );
        assert_eq!(s.constraints[0], m.state.constraints[0]);
        assert_eq!(s.constraints[1].value, Some(100.0));
        assert_eq!(
            s.constraints[1].label,
            Some(DimLabel {
                distance: -20.0,
                position: 5.0,
            })
        );
        assert!(
            scaled_to_first(&m, ConstraintId(1), 40.0).is_none(),
            "nothing to scale"
        );
        let with = |c: Constraint| {
            let mut m = m.clone();
            m.state.constraints.push(c);
            m
        };
        let second = with(constraint(
            2,
            ConstraintKind::Radius,
            whole(4),
            None,
            Some(5.0),
        ));
        assert!(scaled_to_first(&second, ConstraintId(1), 100.0).is_none());
        let fixed = with(constraint(2, ConstraintKind::Fix, whole(4), None, None));
        assert!(scaled_to_first(&fixed, ConstraintId(1), 100.0).is_none());
        let held = with(constraint(
            2,
            ConstraintKind::Coincident,
            at(GeoId(1), PointPos::End),
            Some(at(GeoId(-3), PointPos::Start)),
            None,
        ));
        assert!(
            scaled_to_first(&held, ConstraintId(1), 100.0).is_none(),
            "held to the model"
        );
        let mut reference = m.clone();
        reference.state.constraints[1].driving = false;
        assert!(scaled_to_first(&reference, ConstraintId(1), 100.0).is_none());
    }
}
