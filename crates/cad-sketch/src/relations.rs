//! Adding relations (geometric constraints) to what is selected. Works in
//! both orders: select then pick the relation ([`ops`] on the selection),
//! or pick the relation then the entities ([`accepts`] while picking,
//! [`ops`] once [`complete`]).

use crate::autoconstrain::{at, constraint, edge};
use crate::items::SketchItem;
use crate::model::{SketchModel, underlay_index};
use crate::space::Adds;
use cad_protocol::sketch::{
    ConstraintKind, GeoId, GeoRef, Geometry, Point2, PointPos, RefSlot, SketchOp,
};
use cad_words::sketch::relations as words;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Relation {
    Coincident,
    Horizontal,
    Vertical,
    Parallel,
    Perpendicular,
    /// Any two curves touching smoothly, but two lines (Collinear): two that
    /// share an end are made tangent there, end to end; one whose end lies
    /// on the other, or is picked, tangent there, the model's and other
    /// sketches' curves too; else wherever they come to touch.
    Tangent,
    Equal,
    Collinear,
    /// Two arcs or circles about one centre, or a point at one's centre.
    Concentric,
    Midpoint,
    Symmetric,
    Fix,
    /// A point where a curve of another sketch (or the model) crosses the
    /// sketch plane (Pierce).
    Pierce,
    /// Equal Curvature (G2): two curves that
    /// meet end to end, or one whose end lies on the other or goes there,
    /// tangent there and as curved. A line has no curvature, so it takes a
    /// spline, which can come to none.
    Curvature,
    /// Flow (G3): as Equal Curvature, and the bend changing alike along the
    /// two, so a highlight runs across without a kink. A curve's end with
    /// another's end or curve, on a plane or in a 3D sketch, never a face.
    Flow,
}

impl Relation {
    /// Picked after the tool starts, what it keeps after each time it
    /// applies, so it goes on as it would on everything selected first
    /// (the tool first): `Some(true)` keeps the first pick (Parallel,
    /// Equal, Collinear: each next line to the first), `Some(false)`
    /// nothing (Horizontal, Vertical, Fix: each pick on its own); `None`,
    /// it is done (a relation between set items).
    pub fn repeats(self) -> Option<bool> {
        match self {
            Relation::Parallel | Relation::Equal | Relation::Collinear => Some(true),
            Relation::Horizontal | Relation::Vertical | Relation::Fix => Some(false),
            _ => None,
        }
    }

    pub const ALL: [Relation; 15] = [
        Relation::Coincident,
        Relation::Horizontal,
        Relation::Vertical,
        Relation::Parallel,
        Relation::Perpendicular,
        Relation::Tangent,
        Relation::Equal,
        Relation::Collinear,
        Relation::Concentric,
        Relation::Midpoint,
        Relation::Symmetric,
        Relation::Fix,
        Relation::Pierce,
        Relation::Curvature,
        Relation::Flow,
    ];

    pub fn command(self) -> &'static str {
        match self {
            Relation::Coincident => "constraint.coincident",
            Relation::Horizontal => "constraint.horizontal",
            Relation::Vertical => "constraint.vertical",
            Relation::Parallel => "constraint.parallel",
            Relation::Perpendicular => "constraint.perpendicular",
            Relation::Tangent => "constraint.tangent",
            Relation::Equal => "constraint.equal",
            Relation::Collinear => "constraint.collinear",
            Relation::Concentric => "constraint.concentric",
            Relation::Midpoint => "constraint.midpoint",
            Relation::Symmetric => "constraint.symmetric",
            Relation::Fix => "constraint.fix",
            Relation::Pierce => "constraint.pierce",
            Relation::Curvature => "constraint.curvature",
            Relation::Flow => "constraint.flow",
        }
    }

    pub fn from_command(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.command() == id)
    }

    /// Its name, in the language showing.
    pub fn title(self) -> &'static str {
        self.title_msg().text()
    }

    /// Its name, as a message: what a sentence about it is given.
    pub fn title_msg(self) -> cad_words::Msg {
        match self {
            Relation::Coincident => words::COINCIDENT,
            Relation::Horizontal => words::HORIZONTAL,
            Relation::Vertical => words::VERTICAL,
            Relation::Parallel => words::PARALLEL,
            Relation::Perpendicular => words::PERPENDICULAR,
            Relation::Tangent => words::TANGENT,
            Relation::Equal => words::EQUAL,
            Relation::Collinear => words::COLLINEAR,
            Relation::Concentric => words::CONCENTRIC,
            Relation::Midpoint => words::MIDPOINT,
            Relation::Symmetric => words::SYMMETRIC,
            Relation::Fix => words::FIX,
            Relation::Pierce => words::PIERCE,
            Relation::Curvature => words::EQUAL_CURVATURE,
            Relation::Flow => words::FLOW,
        }
    }

    /// What to pick, in the language showing.
    pub fn wants(self) -> &'static str {
        self.wants_msg().text()
    }

    /// What to pick, for the prompt while picking.
    pub fn wants_msg(self) -> cad_words::Msg {
        match self {
            Relation::Coincident => words::TWO_POINTS_OR_A_POINT_AND,
            Relation::Horizontal | Relation::Vertical => words::A_LINE_OR_TWO_POINTS,
            Relation::Parallel | Relation::Collinear => words::TWO_LINES,
            Relation::Equal => words::TWO_LINES_TWO_ARCS_OR_CIRCLES,
            Relation::Tangent => words::TWO_CURVES_NOT_TWO_LINES_OR,
            Relation::Concentric => words::TWO_ARCS_CIRCLES_OR_ELLIPSES_OR,
            Relation::Perpendicular => words::TWO_LINES_OR_A_CURVES_END,
            Relation::Midpoint => words::A_POINT_AND_A_LINE,
            Relation::Symmetric => words::TWO_POINTS_OR_TWO_CURVES_OF,
            Relation::Fix => words::THE_GEOMETRY_TO_FIX,
            Relation::Pierce => words::A_POINT_AND_A_CURVE_OF,
            Relation::Curvature => words::TWO_CURVES_A_LINE_ONLY_WITH,
            Relation::Flow => words::A_CURVES_END_AND_ANOTHERS_END,
        }
    }
}

impl Relation {
    /// Tangent, Equal Curvature or Flow: how smoothly two curves meet.
    fn smooth(self) -> bool {
        matches!(
            self,
            Relation::Tangent | Relation::Curvature | Relation::Flow
        )
    }

    /// Equal Curvature or Flow: the bend matched too.
    fn bends(self) -> bool {
        matches!(self, Relation::Curvature | Relation::Flow)
    }

    /// The relation kind a smooth meeting adds.
    fn smooth_kind(self) -> ConstraintKind {
        match self {
            Relation::Curvature => ConstraintKind::Curvature,
            Relation::Flow => ConstraintKind::Flow,
            _ => ConstraintKind::Tangent,
        }
    }
}

/// Selection split into points, lines, round curves (arcs, circles) and
/// splines (B-splines); `other` counts anything else (relations, curves no
/// relation here handles but Fix).
struct Parts {
    points: Vec<GeoRef>,
    lines: Vec<GeoId>,
    curves: Vec<GeoId>,
    splines: Vec<GeoId>,
    edges: Vec<GeoId>,
    other: usize,
}

fn parts(model: &SketchModel, items: &[SketchItem]) -> Parts {
    let mut p = Parts {
        points: vec![],
        lines: vec![],
        curves: vec![],
        splines: vec![],
        edges: vec![],
        other: 0,
    };
    for item in items {
        match *item {
            SketchItem::Point { geo, pos } => p.points.push(at(geo, pos)),
            SketchItem::Edge { geo } => {
                p.edges.push(geo);
                match shape(model, geo) {
                    Some(Geometry::Line { .. }) => p.lines.push(geo),
                    Some(Geometry::Arc { .. } | Geometry::Circle { .. }) => p.curves.push(geo),
                    Some(Geometry::BSpline { .. }) => p.splines.push(geo),
                    _ => p.other += 1,
                }
            }
            SketchItem::Constraint { .. } => p.other += 1,
        }
    }
    p
}

/// A place two curves meet end to end: the ends, and the coincident
/// relation that joins them there (an end-to-end tangent joins them
/// itself, so it takes that relation's place).
type Joint = (GeoRef, GeoRef, Option<cad_protocol::sketch::ConstraintId>);

/// Every place two curves meet end to end, those a coincident relation
/// joins first: two, when they close a loop.
fn joints(model: &SketchModel, a: GeoId, b: GeoId) -> Vec<Joint> {
    use cad_protocol::sketch::PointPos as P;
    // an axis has no ends: a curve's end at the origin is on it, not joined
    if a.is_axis() || b.is_axis() {
        return vec![];
    }
    let ends = [P::Start, P::End];
    let mut out: Vec<Joint> = vec![];
    for pa in ends {
        for pb in ends {
            let (ra, rb) = (at(a, pa), at(b, pb));
            let joined = model.state.constraints.iter().find(|c| {
                c.kind == ConstraintKind::Coincident
                    && ((c.first == ra && c.second == Some(rb))
                        || (c.first == rb && c.second == Some(ra)))
            });
            if let Some(c) = joined {
                out.push((ra, rb, Some(c.id)));
            }
        }
    }
    // Ends in the same place, of the sketch's own curves or the model's
    // lines: the engine's numbering of a projected arc's ends need not
    // follow its drawing, so a relation by them could
    // name the other end.
    let trusted = |g: GeoId| {
        own(g)
            || matches!(
                model.geometry(g).map(|i| &i.geometry),
                Some(Geometry::Line { .. })
            )
    };
    if !trusted(a) || !trusted(b) {
        return out;
    }
    for pa in ends {
        for pb in ends {
            let (ra, rb) = (at(a, pa), at(b, pb));
            let (Some(p), Some(q)) = (model.point(a, pa), model.point(b, pb)) else {
                continue;
            };
            if crate::geometry::distance(p, q) < 1e-6
                && !out.iter().any(|(x, y, _)| *x == ra && *y == rb)
            {
                out.push((ra, rb, None));
            }
        }
    }
    out
}

/// Whether `items` is a complete selection for `relation`.
pub fn complete(model: &SketchModel, relation: Relation, items: &[SketchItem]) -> bool {
    ops(model, relation, items).is_ok()
}

/// More than two picked at once for a relation that pairs them (Equal,
/// Parallel, Collinear, Concentric, Coincident): the first and the rest,
/// each related to the first, as picks after the tool are (three lines
/// selected and Equal did nothing). Not with the model's curves not yet
/// linked, each pair of which would link its own.
fn several<'a>(
    _model: &SketchModel,
    relation: Relation,
    items: &'a [SketchItem],
) -> Option<(SketchItem, &'a [SketchItem])> {
    let pairs = matches!(
        relation,
        Relation::Equal
            | Relation::Parallel
            | Relation::Collinear
            | Relation::Concentric
            | Relation::Coincident
    );
    let unlinked = |i: &SketchItem| {
        i.geo()
            .is_some_and(|g| crate::model::underlay_index(g).is_some())
    };
    let (first, rest) = items.split_first()?;
    (pairs && items.len() > 2 && !items.iter().any(unlinked)).then_some((*first, rest))
}

/// Whether `items` could still become a valid selection for `relation`
/// with more picks.
pub fn accepts(model: &SketchModel, relation: Relation, items: &[SketchItem]) -> bool {
    if let Some((first, rest)) = several(model, relation, items) {
        return rest
            .iter()
            .all(|item| accepts(model, relation, &[first, *item]));
    }
    if relation != Relation::Pierce && !could_hold_own(relation, items) {
        return false;
    }
    // as many as it relates, or more: it fits only where it makes the relation,
    // since no further pick can make it then
    let complete = match relation {
        Relation::Pierce => usize::MAX,
        Relation::Fix => 1,
        Relation::Symmetric => 3,
        _ => 2,
    };
    if items.len() >= complete {
        return ops(model, relation, items).is_ok();
    }
    if relation == Relation::Fix {
        return true;
    }
    if relation == Relation::Pierce {
        let (points, curves) = pierce_parts(model, items);
        return points.len() <= 1
            && curves.len() <= 1
            && points.len() + curves.len() == items.len();
    }
    // what takes any curve: one picked waits for the other
    if (relation.smooth() || relation == Relation::Perpendicular)
        && let [one] = items
    {
        return pick(model, one).is_some()
            || matches!(one, SketchItem::Edge { geo } if model.control_legs().contains_key(geo));
    }
    if relation.smooth() {
        return items.is_empty()
            || leg_ops(model, relation, items).is_some()
            || smooth_ops(model, relation, items).is_some();
    }
    if relation == Relation::Perpendicular && normal_ops(model, items).is_some() {
        return true;
    }
    // point and curve, of any curve
    if relation == Relation::Coincident {
        return match items {
            [] => true,
            [one] => point_ref(one).is_some() || edge_of(model, one).is_some(),
            _ => any_ops(model, relation, items).is_ok(),
        };
    }
    if relation == Relation::Concentric {
        return match items {
            [] => true,
            [one] => point_ref(one).is_some() || centred(model, one).is_some(),
            _ => any_ops(model, relation, items).is_ok(),
        };
    }
    if relation == Relation::Equal {
        return match items {
            [] => true,
            [one] => edge_of(model, one).is_some_and(|g| equal_family(model, g).is_some()),
            _ => any_ops(model, relation, items).is_ok(),
        };
    }
    if relation == Relation::Symmetric
        && items.iter().all(|i| matches!(i, SketchItem::Edge { .. }))
        && let [_, _, _] = items
    {
        return symmetric_curves(model, items).is_some();
    }
    let p = parts(model, items);
    if p.other > 0 {
        return relation == Relation::Symmetric && p.points.is_empty() && items.len() < 3;
    }
    let (np, nl, nc) = (p.points.len(), p.lines.len(), p.curves.len());
    if !p.splines.is_empty() {
        // two curves of a kind about a line: one picked, the rest to come
        return relation == Relation::Symmetric && np == 0 && items.len() < 3;
    }
    let lines_only = nc == 0;
    match relation {
        Relation::Horizontal | Relation::Vertical => {
            lines_only && ((nl == 0 && np <= 2) || (np == 0 && nl >= 1))
        }
        Relation::Parallel | Relation::Collinear | Relation::Perpendicular => {
            lines_only && np == 0 && nl <= 2
        }
        Relation::Midpoint => lines_only && np <= 1 && nl <= 1,
        Relation::Symmetric => {
            (lines_only && np <= 2 && nl <= 1) || (np == 0 && nl + nc + p.other < 3)
        }
        _ => false,
    }
}

/// Whether picks so far could still give a relation that holds some of
/// the sketch's own geometry: the model's, another sketch's and the
/// origin stay where they are (a relation of theirs alone is no relation
/// of this sketch's). Fix and a line made horizontal or vertical take
/// only its own; any other, at most all but one of the most it takes.
fn could_hold_own(relation: Relation, items: &[SketchItem]) -> bool {
    let theirs = |i: &SketchItem| i.geo().is_some_and(|g| !own(g));
    match relation {
        Relation::Fix => !items.iter().any(theirs),
        Relation::Horizontal | Relation::Vertical
            if items
                .iter()
                .any(|i| matches!(i, SketchItem::Edge { .. }) && theirs(i)) =>
        {
            false
        }
        _ => {
            let most = if relation == Relation::Symmetric {
                3
            } else {
                2
            };
            items.len() < most || !items.iter().all(theirs)
        }
    }
}

/// This sketch's own geometry (not the model's, another sketch's, an
/// external or the axes).
fn own(geo: GeoId) -> bool {
    geo.0 >= 0
}

/// How far the axes run each way as a relation reads them: past anything
/// drawn. The solver has them without end (`cad_gcs`'s `Target::Axis`).
const AXIS_REACH: f64 = 1e7;
static H_AXIS_LINE: Geometry = Geometry::Line {
    start: [-AXIS_REACH, 0.0],
    end: [AXIS_REACH, 0.0],
};
static V_AXIS_LINE: Geometry = Geometry::Line {
    start: [0.0, -AXIS_REACH],
    end: [0.0, AXIS_REACH],
};

/// The curve `geo` is, the axes as the lines they are (the
/// model has no geometry for them, so a point on an axis, a line parallel or
/// collinear to one, a circle tangent to one and anything symmetric about one
/// were refused). They have no ends: [`own_ends`] and [`joints`] pass them by,
/// and the origin is a point, never an axis's end ([`pick`]).
pub(crate) fn shape(model: &SketchModel, geo: GeoId) -> Option<&Geometry> {
    match geo {
        GeoId::H_AXIS => Some(&H_AXIS_LINE),
        GeoId::V_AXIS => Some(&V_AXIS_LINE),
        _ => model.geometry(geo).map(|g| &g.geometry),
    }
}

/// A reference line: a construction line or an axis.
fn construction(model: &SketchModel, geo: GeoId) -> bool {
    geo.is_axis() || model.geometry(geo).is_some_and(|g| g.construction)
}

/// Where a point stands among a curve's control points, when it is one, or a
/// curve's end that a control point is on (a curve with its control points
/// shown starts on its first and ends on its last): the curve, its place, how
/// many it has. A relation of two of them next to each other, or of two in one
/// place, would shrink a leg of the control polygon to nothing.
fn pole_index(model: &SketchModel, r: GeoRef) -> Option<(GeoId, usize, usize)> {
    let shown = model.control_points();
    match r.pos {
        PointPos::Mid => shown.iter().find_map(|(curve, poles)| {
            let k = poles.iter().position(|p| *p == r.geo)?;
            Some((*curve, k, poles.len()))
        }),
        PointPos::Start | PointPos::End => {
            let (_, poles) = shown.iter().find(|(curve, _)| *curve == r.geo)?;
            let k = if r.pos == PointPos::Start {
                0
            } else {
                poles.len().checked_sub(1)?
            };
            Some((r.geo, k, poles.len()))
        }
        PointPos::None => None,
    }
}

/// The curve whose control polygon `geo` is a leg or a control point of, else
/// `geo`: a curve is not related to its own control polygon as to another
/// curve (square to its own leg, tangent to it).
fn family(model: &SketchModel, geo: GeoId) -> GeoId {
    if let Some((curve, _)) = model.control_legs().get(&geo) {
        return *curve;
    }
    model
        .control_points()
        .into_iter()
        .find_map(|(curve, poles)| poles.contains(&geo).then_some(curve))
        .unwrap_or(geo)
}

/// Whether points `a` and `b` are held in one place: the same point, joined
/// end to end by a relation, or a control point and the curve's end on it. Two
/// such are level, plumb and symmetric already, so those would repeat what
/// holds (and the solver says so).
fn held_together(model: &SketchModel, a: GeoRef, b: GeoRef) -> bool {
    if a == b {
        return true;
    }
    let joining = |k: ConstraintKind| {
        matches!(
            k,
            ConstraintKind::Coincident
                | ConstraintKind::Tangent
                | ConstraintKind::Curvature
                | ConstraintKind::Flow
                | ConstraintKind::Perpendicular
        )
    };
    let joined = model.state.constraints.iter().any(|c| {
        joining(c.kind)
            && c.third.is_none()
            && ((c.first == a && c.second == Some(b)) || (c.first == b && c.second == Some(a)))
    });
    joined
        || matches!(
            (pole_index(model, a), pole_index(model, b)),
            (Some((ca, ka, _)), Some((cb, kb, _))) if ca == cb && ka == kb
        )
}

/// For each of `points`, the index of the first of them held in the same
/// place ([`held_together`], through any number of joins): one pass over the
/// relations and the control points, so a selection of many points costs as
/// the sketch does, not as its pairs do.
fn places(model: &SketchModel, points: &[GeoRef]) -> Vec<usize> {
    let mut index: HashMap<GeoRef, usize> = HashMap::new();
    let mut parent: Vec<usize> = vec![];
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut node = |r: GeoRef, parent: &mut Vec<usize>| -> usize {
        *index.entry(r).or_insert_with(|| {
            parent.push(parent.len());
            parent.len() - 1
        })
    };
    let picked: Vec<usize> = points.iter().map(|r| node(*r, &mut parent)).collect();
    let mut join = |a: GeoRef, b: GeoRef, parent: &mut Vec<usize>| {
        let (a, b) = (node(a, parent), node(b, parent));
        let (ra, rb) = (root(parent, a), root(parent, b));
        if ra != rb {
            parent[rb] = ra;
        }
    };
    for c in &model.state.constraints {
        let joining = matches!(
            c.kind,
            ConstraintKind::Coincident
                | ConstraintKind::Tangent
                | ConstraintKind::Curvature
                | ConstraintKind::Flow
                | ConstraintKind::Perpendicular
        );
        if let Some(second) = c.second.filter(|s| {
            joining && c.third.is_none() && c.first.pos != PointPos::None && s.pos != PointPos::None
        }) {
            join(c.first, second, &mut parent);
        }
    }
    // a curve with its control points shown starts on its first and ends on
    // its last
    for (curve, poles) in model.control_points() {
        let at = |pos| GeoRef { geo: curve, pos };
        let pole = |g: GeoId| GeoRef {
            geo: g,
            pos: PointPos::Mid,
        };
        if let (Some(first), Some(last)) = (poles.first(), poles.last()) {
            join(at(PointPos::Start), pole(*first), &mut parent);
            join(at(PointPos::End), pole(*last), &mut parent);
        }
    }
    let roots: Vec<usize> = picked.iter().map(|i| root(&mut parent, *i)).collect();
    roots
        .iter()
        .map(|r| roots.iter().position(|x| x == r).unwrap_or(0))
        .collect()
}

/// Whether points `a` and `b` are control points of one curve next to each
/// other (an end counted as the control point on it): made one, they leave a
/// leg of nothing, which the solver cannot hold.
fn next_to(model: &SketchModel, a: GeoRef, b: GeoRef) -> bool {
    matches!(
        (pole_index(model, a), pole_index(model, b)),
        (Some((ca, ka, _)), Some((cb, kb, _))) if ca == cb && ka.abs_diff(kb) <= 1
    )
}

/// Whether point `p` is an end of line `line`: its own, or, of a leg of a
/// control polygon, a control point it runs between.
fn end_of_line(model: &SketchModel, p: GeoRef, line: GeoId) -> bool {
    if p.geo == line {
        return true;
    }
    let Some((curve, k)) = model.control_legs().get(&line).copied() else {
        return false;
    };
    matches!(pole_index(model, p), Some((c, j, _)) if c == curve && (j == k || j == k + 1))
}

/// Whether point `p` is at an end of line `line`, as [`end_of_line`] or held
/// there by a relation (another curve's end joined to it): its distance from
/// the line is nothing, whatever moves.
pub(crate) fn at_end_of_line(model: &SketchModel, p: GeoRef, line: GeoId) -> bool {
    end_of_line(model, p, line)
        || [PointPos::Start, PointPos::End]
            .into_iter()
            .any(|pos| held_together(model, p, GeoRef { geo: line, pos }))
}

/// Whether an end of line `a` and an end of line `b` are each held by a
/// coincident relation to one point (a control polygon's two legs either side
/// of a control point).
fn meet_through_a_point(model: &SketchModel, a: GeoId, b: GeoId) -> bool {
    let partners = |line: GeoId| -> Vec<GeoRef> {
        model
            .state
            .constraints
            .iter()
            .filter(|c| c.kind == ConstraintKind::Coincident)
            .filter_map(|c| {
                let second = c.second?;
                if c.first.geo == line && second.geo != line {
                    Some(second)
                } else if second.geo == line && c.first.geo != line {
                    Some(c.first)
                } else {
                    None
                }
            })
            .collect()
    };
    let of_b = partners(b);
    partners(a).iter().any(|q| of_b.contains(q))
}

/// Each relation among `ops` holds some of the sketch's own geometry.
fn each_holds_own(ops: &[SketchOp]) -> bool {
    ops.iter().all(|op| match op {
        SketchOp::AddConstraint {
            first,
            second,
            third,
            ..
        } => [Some(*first), *second, *third]
            .into_iter()
            .flatten()
            .any(|r| own(r.geo)),
        _ => true,
    })
}

/// For Pierce: the sketch's own points, and curves under it (of another
/// sketch or the model) that are not in its plane, so may cross it. A
/// curve the sketch has projected already is picked as its projection
/// (its external, `items::as_linked`): that stands for the curve it
/// projects (a curve of another sketch, projected to hold
/// a point on, then picked to pierce, was refused).
fn pierce_parts(model: &SketchModel, items: &[SketchItem]) -> (Vec<GeoRef>, Vec<usize>) {
    let mut points = vec![];
    let mut curves = vec![];
    // a curve that crosses the plane, as the engine says: Pierce is offered
    // only where it can hold the point
    let off_plane = |k: usize| {
        model
            .underlay()
            .get(k)
            .is_some_and(|u| !u.in_plane && u.crosses)
    };
    let crossing = |geo: GeoId| underlay_index(geo).filter(|k| off_plane(*k));
    let projecting = |geo: GeoId| {
        let link = model.link_of(geo).filter(|_| geo.is_external())?;
        (0..model.underlay().len())
            .find(|k| link.projects(&model.underlay()[*k].source) && off_plane(*k))
    };
    for item in items {
        match *item {
            SketchItem::Point { geo, pos }
                if underlay_index(geo).is_none() && !geo.is_axis() && !geo.is_external() =>
            {
                points.push(at(geo, pos))
            }
            // An end or the middle of such a curve, picked: the curve.
            SketchItem::Point { geo, .. }
                if crossing(geo).or_else(|| projecting(geo)).is_some() =>
            {
                curves.extend(crossing(geo).or_else(|| projecting(geo)));
            }
            SketchItem::Edge { geo } => {
                if let Some(k) = underlay_index(geo).filter(|k| off_plane(*k)) {
                    curves.push(k);
                } else if let Some(k) = projecting(geo) {
                    curves.push(k);
                }
            }
            _ => {}
        }
    }
    (points, curves)
}

/// The ops that add `relation` to `items`, or why it does not apply.
pub fn ops(
    model: &SketchModel,
    relation: Relation,
    items: &[SketchItem],
) -> Result<Vec<SketchOp>, cad_words::Text> {
    let ops = any_ops(model, relation, items)?;
    if !each_holds_own(&ops) {
        return Err(words::title_needs_some_of_this_sketchs(
            relation.title_msg(),
        ));
    }
    Ok(ops)
}

/// [`ops`], held geometry or not, each relation saying which of its
/// references was picked first (`picked_first`): the engine keeps that
/// one put and turns or slides the rest to meet it. A relation's references go
/// in its kind's order (a point before the curve it is on), which is not
/// always the order picked.
fn any_ops(
    model: &SketchModel,
    relation: Relation,
    items: &[SketchItem],
) -> Result<Vec<SketchOp>, cad_words::Text> {
    // more than two of a kind: each with the first, the dock and the bar
    // asking as Apply does (three circles selected lit Equal,
    // which then did nothing)
    if let Some((first, rest)) = several(model, relation, items) {
        let mut all = vec![];
        for item in rest {
            all.extend(any_ops(model, relation, &[first, *item])?);
        }
        return Ok(all);
    }
    let mut ops = kind_ops(model, relation, items)?;
    // a construction line picked may be a leg (worked out only then: the
    // dock asks this of every relation as the selection changes)
    let construction = |i: &SketchItem| match *i {
        SketchItem::Edge { geo } => model.geometry(geo).is_some_and(|g| g.construction),
        _ => false,
    };
    let legs = items.iter().any(construction).then(|| model.control_legs());
    let picked: Vec<(GeoRef, GeoId)> = items
        .iter()
        .filter_map(|item| match *item {
            SketchItem::Point { geo, pos } => Some((at(geo, pos), geo)),
            SketchItem::Edge { geo } => Some((edge(geo), geo)),
            SketchItem::Constraint { .. } => None,
        })
        // a control polygon's leg stands for its curve's end
        .map(|(r, g)| {
            (
                r,
                legs.and_then(|l| l.get(&g)).map_or(g, |(curve, _)| *curve),
            )
        })
        .collect();
    for op in &mut ops {
        if let SketchOp::AddConstraint {
            first,
            second,
            third,
            picked_first,
            ..
        } = op
        {
            let refs = [Some(*first), *second, *third];
            // the earliest pick the relation refers to: itself, else a
            // point or the edge of the curve picked
            let slot = picked.iter().find_map(|(r, g)| {
                refs.iter()
                    .position(|x| *x == Some(*r))
                    .or_else(|| refs.iter().position(|x| x.is_some_and(|x| x.geo == *g)))
            });
            *picked_first = Some(slot.and_then(RefSlot::at).unwrap_or_default());
        }
    }
    Ok(ops)
}

/// The ops of `relation` on `items`, its references in its kind's order.
fn kind_ops(
    model: &SketchModel,
    relation: Relation,
    items: &[SketchItem],
) -> Result<Vec<SketchOp>, cad_words::Text> {
    let wrong = || {
        Err(words::title_needs_wants(
            relation.title_msg(),
            relation.wants_msg(),
        ))
    };
    if relation == Relation::Pierce {
        let (points, curves) = pierce_parts(model, items);
        return match (points.as_slice(), curves.as_slice()) {
            ([point], [k]) if items.len() == 2 => {
                let source = &model.underlay()[*k].source;
                Ok(vec![SketchOp::Pierce {
                    point: *point,
                    object: source.object.clone(),
                    element: source.element.clone(),
                }])
            }
            _ => wrong(),
        };
    }
    if relation == Relation::Perpendicular
        && let Some(ops) = normal_ops(model, items)
    {
        return Ok(ops);
    }
    // an end leg of a control polygon with another curve: the curve's
    // end meets it
    if relation.smooth() {
        return leg_ops(model, relation, items)
            .or_else(|| smooth_ops(model, relation, items))
            .map_or_else(wrong, Ok);
    }
    let c = |kind, refs: &[GeoRef]| constraint(kind, refs, None);
    // a point and any curve, two points
    if relation == Relation::Coincident {
        return match items {
            [x, y] => match (
                point_ref(x),
                point_ref(y),
                edge_of(model, x),
                edge_of(model, y),
            ) {
                (Some(a), Some(b), ..)
                    if (a.geo != b.geo || a.geo.is_axis()) && !next_to(model, a, b) =>
                {
                    Ok(vec![c(ConstraintKind::Coincident, &[a, b])])
                }
                // not a point on its own curve, nor the control point the
                // curve ends on (on it already)
                (Some(a), None, _, Some(b)) | (None, Some(a), Some(b), _)
                    if a.geo != b
                        && !matches!(pole_index(model, a), Some((curve, k, n))
                            if curve == b && (k == 0 || k + 1 == n)) =>
                {
                    Ok(vec![c(ConstraintKind::PointOnCurve, &[a, edge(b)])])
                }
                _ => wrong(),
            },
            _ => wrong(),
        };
    }
    // two with a centre, by their edges or their centres, or a point at
    // one's centre
    if relation == Relation::Concentric {
        let [x, y] = items else {
            return wrong();
        };
        return match (centred(model, x), centred(model, y)) {
            (Some(a), Some(b))
                if a != b && !next_to(model, at(a, PointPos::Mid), at(b, PointPos::Mid)) =>
            {
                let by_edges =
                    matches!(x, SketchItem::Edge { .. }) && matches!(y, SketchItem::Edge { .. });
                Ok(vec![if by_edges {
                    c(ConstraintKind::Concentric, &[edge(a), edge(b)])
                } else {
                    c(
                        ConstraintKind::Coincident,
                        &[at(a, PointPos::Mid), at(b, PointPos::Mid)],
                    )
                }])
            }
            (Some(a), None) => match point_ref(y) {
                Some(p) if p.geo != a && !next_to(model, p, at(a, PointPos::Mid)) => Ok(vec![c(
                    ConstraintKind::Coincident,
                    &[p, at(a, PointPos::Mid)],
                )]),
                _ => wrong(),
            },
            (None, Some(b)) => match point_ref(x) {
                Some(p) if p.geo != b && !next_to(model, p, at(b, PointPos::Mid)) => Ok(vec![c(
                    ConstraintKind::Coincident,
                    &[p, at(b, PointPos::Mid)],
                )]),
                _ => wrong(),
            },
            _ => wrong(),
        };
    }
    // lines, round curves, ellipses: each with its own kind
    if relation == Relation::Equal
        && let Some(geos) = items
            .iter()
            .map(|i| edge_of(model, i))
            .collect::<Option<Vec<_>>>()
        && geos.len() == 2
        && geos[0] != geos[1]
        && equal_family(model, geos[0]).is_some()
        && equal_family(model, geos[0]) == equal_family(model, geos[1])
    {
        return Ok(vec![c(
            ConstraintKind::Equal,
            &[edge(geos[0]), edge(geos[1])],
        )]);
    }
    // two curves about a line
    if relation == Relation::Symmetric
        && let Some(ops) = symmetric_curves(model, items)
    {
        return Ok(ops);
    }
    let p = parts(model, items);
    if p.other > 0 && relation != Relation::Fix {
        return wrong();
    }
    if !p.splines.is_empty() && relation != Relation::Fix {
        return wrong();
    }
    let (np, nl, nc) = (p.points.len(), p.lines.len(), p.curves.len());
    if nc > 0 && relation != Relation::Fix {
        return wrong();
    }
    match relation {
        Relation::Horizontal | Relation::Vertical => {
            let kind = if relation == Relation::Horizontal {
                ConstraintKind::Horizontal
            } else {
                ConstraintKind::Vertical
            };
            match (np, nl) {
                (0, n) if n >= 1 => Ok(p.lines.iter().map(|l| c(kind, &[edge(*l)])).collect()),
                // two or more points, each level (or plumb) with the first,
                // two of one curve among them (an arc's two
                // ends, which a line had to be drawn between first)
                (n, 0) if n >= 2 => {
                    // one point of each place: points held in one place are
                    // level already, and a relation between them would say
                    // so again (the solver: redundant)
                    let place = places(model, &p.points);
                    let kept: Vec<GeoRef> = p
                        .points
                        .iter()
                        .zip(&place)
                        .enumerate()
                        .filter(|(i, (_, first_here))| *i == **first_here)
                        .map(|(_, (q, _))| *q)
                        .collect();
                    let [first, rest @ ..] = kept.as_slice() else {
                        return wrong();
                    };
                    if rest.is_empty() {
                        return wrong();
                    }
                    let first = *first;
                    let line = |g: GeoId| matches!(shape(model, g), Some(Geometry::Line { .. }));
                    let mut out = Vec::with_capacity(rest.len());
                    for q in rest {
                        let ends = matches!(
                            (first.pos, q.pos),
                            (PointPos::Start, PointPos::End) | (PointPos::End, PointPos::Start)
                        );
                        // a line's two ends: the line made so, one relation
                        // the line's glyph shows and Vertical sees
                        out.push(if first.geo == q.geo && own(q.geo) && line(q.geo) && ends {
                            c(kind, &[edge(q.geo)])
                        } else {
                            c(kind, &[first, *q])
                        });
                    }
                    Ok(out)
                }
                _ => wrong(),
            }
        }
        // two joined end to end: one relation holds them joined and in line
        // (as Split leaves a line), where a second hold of the joint would
        // repeat itself
        Relation::Collinear
            if np == 0
                && nl == 2
                && joints(model, p.lines[0], p.lines[1])
                    .first()
                    .is_some_and(|j| j.2.is_some()) =>
        {
            let (ea, eb, joined) = joints(model, p.lines[0], p.lines[1]).remove(0);
            Ok(joined
                .map(|constraint| SketchOp::DeleteConstraint { constraint })
                .into_iter()
                .chain([c(ConstraintKind::Tangent, &[ea, eb])])
                .collect())
        }
        // two lines held end to end through a point (a control polygon's
        // legs, each held to the control point between them): parallel, they
        // are in line, where Collinear would hold that point on the line twice
        Relation::Collinear
            if np == 0 && nl == 2 && meet_through_a_point(model, p.lines[0], p.lines[1]) =>
        {
            Ok(vec![c(
                ConstraintKind::Parallel,
                &[edge(p.lines[0]), edge(p.lines[1])],
            )])
        }
        // an axis has no length to be equal to
        Relation::Equal if p.lines.iter().any(|l| l.is_axis()) => wrong(),
        Relation::Parallel | Relation::Equal | Relation::Collinear if np == 0 && nl >= 2 => {
            let kind = match relation {
                Relation::Parallel => ConstraintKind::Parallel,
                Relation::Equal => ConstraintKind::Equal,
                _ => ConstraintKind::Collinear,
            };
            Ok(p.lines[1..]
                .iter()
                .map(|l| c(kind, &[edge(p.lines[0]), edge(*l)]))
                .collect())
        }
        Relation::Perpendicular if np == 0 && nl == 2 => Ok(vec![c(
            ConstraintKind::Perpendicular,
            &[edge(p.lines[0]), edge(p.lines[1])],
        )]),
        Relation::Midpoint
            if np == 1
                && nl == 1
                && !end_of_line(model, p.points[0], p.lines[0])
                && !p.lines[0].is_axis() =>
        {
            Ok(vec![c(
                ConstraintKind::Midpoint,
                &[p.points[0], edge(p.lines[0])],
            )])
        }
        // two points about a line or an axis: of two curves, or of one (an
        // arc's ends about its centreline), but not a point on that line
        // already (its own end, the origin on an axis), nor two held in one
        // place
        Relation::Symmetric
            if np == 2
                && nl == 1
                && !p.points.iter().any(|q| {
                    end_of_line(model, *q, p.lines[0]) || (q.geo.is_axis() && p.lines[0].is_axis())
                })
                && !held_together(model, p.points[0], p.points[1]) =>
        {
            Ok(vec![c(
                ConstraintKind::Symmetric,
                &[p.points[0], p.points[1], edge(p.lines[0])],
            )])
        }
        Relation::Fix => {
            // Fix works on whole geometry: a selected point fixes its entity.
            // The origin or an axis among them is not the sketch's to fix, as
            // the model's is not: [`fresh_ops`] says so ([`WhyNot::Theirs`]).
            let mut geos: Vec<GeoId> = p
                .edges
                .iter()
                .copied()
                .chain(p.points.iter().map(|r| r.geo))
                .collect();
            geos.sort();
            geos.dedup();
            if geos.is_empty() {
                return wrong();
            }
            Ok(geos
                .into_iter()
                .map(|g| c(ConstraintKind::Fix, &[edge(g)]))
                .collect())
        }
        _ => wrong(),
    }
}

/// Tangent or Equal Curvature between two curves' ends `ea` and `eb`, a
/// spline's among them: the relation between those ends, which joins
/// them, in place of `joined`, the coincident there (and for Equal
/// Curvature a tangent between them); the spline first.
fn end_ops(
    model: &SketchModel,
    relation: Relation,
    ea: GeoRef,
    eb: GeoRef,
    joined: Option<cad_protocol::sketch::ConstraintId>,
) -> Vec<SketchOp> {
    let spline = |g: GeoId| {
        matches!(
            model.geometry(g).map(|i| &i.geometry),
            Some(Geometry::BSpline { .. })
        )
    };
    // the spline first; of two others, as they came
    let (first, second) = if spline(eb.geo) && !spline(ea.geo) {
        (eb, ea)
    } else {
        (ea, eb)
    };
    let between = |c: &cad_protocol::sketch::Constraint| {
        (c.first == ea && c.second == Some(eb)) || (c.first == eb && c.second == Some(ea))
    };
    let mut gone: Vec<cad_protocol::sketch::ConstraintId> = joined.into_iter().collect();
    if relation.bends() {
        // a flow says all an equal curvature does
        let under = |k: ConstraintKind| {
            k == ConstraintKind::Tangent
                || (relation == Relation::Flow && k == ConstraintKind::Curvature)
        };
        gone.extend(
            model
                .state
                .constraints
                .iter()
                .filter(|c| under(c.kind) && between(c))
                .map(|c| c.id),
        );
    }
    // one that holds already is left to `fresh_ops`, which says so
    let kind = relation.smooth_kind();
    gone.sort_by(|x, y| y.cmp(x));
    gone.dedup();
    let mut ops: Vec<SketchOp> = gone
        .into_iter()
        .map(|constraint| SketchOp::DeleteConstraint { constraint })
        .collect();
    if relation.bends() {
        ops.extend(shown_for_curvature(model, &[first.geo, second.geo]));
    }
    ops.push(constraint(kind, &[first, second], None));
    ops
}

/// Tangent or Equal Curvature from an end leg of a curve's control
/// polygon: the leg picked with another
/// curve is the curve's end there, which meets the other's end, tangent
/// (the leg's line then runs along the other curve) or of equal
/// curvature, as a control polygon makes it. Where the ends
/// are joined, there; a spline not joined, at its end nearest (FreeCAD
/// holds a spline tangent at its ends only: a curve's end on a spline's
/// middle, tangent, solves without holding, 26.3). `None` when the
/// selection is not an end leg and a curve, or a line or arc not joined
/// to it, which takes the leg as the line it is.
fn leg_ops(model: &SketchModel, relation: Relation, items: &[SketchItem]) -> Option<Vec<SketchOp>> {
    use cad_protocol::sketch::PointPos;
    let [x, y] = items else {
        return None;
    };
    let legs = model.control_legs();
    let (leg, other) = [(x, y), (y, x)]
        .into_iter()
        .find_map(|(l, o)| match (l, o) {
            (SketchItem::Edge { geo }, SketchItem::Edge { geo: b }) if legs.contains_key(geo) => {
                Some((*geo, *b))
            }
            _ => None,
        })?;
    let (curve, k) = legs[&leg];
    if other == curve || legs.contains_key(&other) || !own(other) {
        return None;
    }
    let kind_of = |g: GeoId| model.geometry(g).map(|i| &i.geometry);
    if !matches!(
        kind_of(other),
        Some(Geometry::BSpline { .. } | Geometry::Arc { .. } | Geometry::Line { .. })
    ) {
        return None;
    }
    let poles = model
        .control_points()
        .into_iter()
        .find(|(c, _)| *c == curve)?
        .1
        .len();
    let last = poles.checked_sub(2)?;
    let ends: Vec<PointPos> = match (k == 0, k == last) {
        (true, true) => vec![PointPos::Start, PointPos::End],
        (true, false) => vec![PointPos::Start],
        (false, true) => vec![PointPos::End],
        _ => return None,
    };
    let joint = joints(model, curve, other)
        .into_iter()
        .find(|(ea, _, _)| ends.contains(&ea.pos));
    let (ea, eb, joined) = match joint {
        Some(j) => j,
        None if matches!(kind_of(other), Some(Geometry::BSpline { .. })) => {
            let mut best: Option<(f64, GeoRef, GeoRef)> = None;
            for pa in &ends {
                for pb in [PointPos::Start, PointPos::End] {
                    let (Some(p), Some(q)) = (model.point(curve, *pa), model.point(other, pb))
                    else {
                        continue;
                    };
                    let d = crate::geometry::distance(p, q);
                    if best.as_ref().is_none_or(|b| d < b.0) {
                        best = Some((d, at(curve, *pa), at(other, pb)));
                    }
                }
            }
            let (_, ea, eb) = best?;
            (ea, eb, None)
        }
        None => return None,
    };
    Some(end_ops(model, relation, ea, eb, joined))
}

/// A point picked, as the reference it is.
fn point_ref(item: &SketchItem) -> Option<GeoRef> {
    match *item {
        SketchItem::Point { geo, pos } => Some(at(geo, pos)),
        _ => None,
    }
}

/// A curve picked by its edge (not a sketch point).
fn edge_of(model: &SketchModel, item: &SketchItem) -> Option<GeoId> {
    match *item {
        SketchItem::Edge { geo } => shape(model, geo)
            .filter(|g| !matches!(g, Geometry::Point { .. }))
            .map(|_| geo),
        _ => None,
    }
}

/// A curve with a centre picked, by its edge or its centre.
fn centred(model: &SketchModel, item: &SketchItem) -> Option<GeoId> {
    let (geo, by_centre) = match *item {
        SketchItem::Edge { geo } => (geo, false),
        SketchItem::Point {
            geo,
            pos: PointPos::Mid,
        } => (geo, true),
        _ => return None,
    };
    let _ = by_centre;
    matches!(
        model.geometry(geo).map(|g| &g.geometry),
        Some(
            Geometry::Arc { .. }
                | Geometry::Circle { .. }
                | Geometry::Ellipse { .. }
                | Geometry::EllipticalArc { .. }
        )
    )
    .then_some(geo)
}

/// What Equal holds a curve equal to: 0 a line, 1 a round curve, 2 an
/// ellipse or a piece of one.
fn equal_family(model: &SketchModel, geo: GeoId) -> Option<u8> {
    match model.geometry(geo).map(|g| &g.geometry) {
        Some(Geometry::Line { .. }) => Some(0),
        Some(Geometry::Arc { .. } | Geometry::Circle { .. }) => Some(1),
        Some(Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. }) => Some(2),
        _ => None,
    }
}

/// An ellipse's axes as the engine holds them (the major first), where it
/// has them.
fn ellipse_axes(model: &SketchModel, geo: GeoId) -> Option<(GeoId, GeoId)> {
    let lines: Vec<GeoId> = model
        .state
        .constraints
        .iter()
        .filter(|c| {
            c.kind == ConstraintKind::InternalAlignment
                && c.first.pos == PointPos::None
                && c.second.map(|s| s.geo) == Some(geo)
        })
        .map(|c| c.first.geo)
        .collect();
    match lines.as_slice() {
        [major, minor, ..] => Some((*major, *minor)),
        _ => None,
    }
}

/// Symmetric of two curves of a kind about a line (lines,
/// arcs and ellipses): the third, or whichever of the three is a construction
/// line, is the line. Held as Mirror holds its copies ([`mirror_relations`]).
fn symmetric_curves(model: &SketchModel, items: &[SketchItem]) -> Option<Vec<SketchOp>> {
    let geos = items
        .iter()
        .map(|i| edge_of(model, i))
        .collect::<Option<Vec<_>>>()?;
    let [_, _, _] = geos.as_slice() else {
        return None;
    };
    let line = |g: GeoId| matches!(shape(model, g), Some(Geometry::Line { .. }));
    // the construction line (or an axis) among them if one, else the last line
    let axis = geos
        .iter()
        .copied()
        .rfind(|g| line(*g) && construction(model, *g))
        .or_else(|| geos.iter().copied().rfind(|g| line(*g)))?;
    let pair: Vec<GeoId> = geos.iter().copied().filter(|g| *g != axis).collect();
    let [a, b] = pair.as_slice() else {
        return None;
    };
    mirror_relations(model, *a, *b, axis)
}

/// The relations that hold curve `b` the mirror image of `a` about the line
/// `axis`: a line by its ends, the nearer way round; an arc by its ends,
/// which a mirror swaps, and its radius; a circle by its centre and radius;
/// an ellipse by its centre, its major axis's end and its minor radius; a
/// piece of one by its centre and its ends.
pub fn mirror_relations(
    model: &SketchModel,
    a: GeoId,
    b: GeoId,
    axis: GeoId,
) -> Option<Vec<SketchOp>> {
    // an axis is the line mirrored about, never a curve mirrored
    if a.is_axis() || b.is_axis() || a == axis || b == axis {
        return None;
    }
    let (ga, gb) = (&model.geometry(a)?.geometry, &model.geometry(b)?.geometry);
    let sym = |p, q| constraint(ConstraintKind::Symmetric, &[p, q, edge(axis)], None);
    let Some(&Geometry::Line { start, end }) = shape(model, axis) else {
        return None;
    };
    let image = |p: Point2| crate::edit::mirror_point(p, start, end);
    match (ga, gb) {
        (Geometry::Line { .. }, Geometry::Line { .. }) => {
            let near = |x: PointPos, y: PointPos| -> Option<f64> {
                Some(crate::geometry::distance(
                    image(model.point(a, x)?),
                    model.point(b, y)?,
                ))
            };
            let straight = near(PointPos::Start, PointPos::Start)?;
            let crossed = near(PointPos::Start, PointPos::End)?;
            let (s, e) = if straight <= crossed {
                (PointPos::Start, PointPos::End)
            } else {
                (PointPos::End, PointPos::Start)
            };
            Some(vec![
                sym(at(a, PointPos::Start), at(b, s)),
                sym(at(a, PointPos::End), at(b, e)),
            ])
        }
        (Geometry::Arc { .. }, Geometry::Arc { .. }) => Some(vec![
            sym(at(a, PointPos::Start), at(b, PointPos::End)),
            sym(at(a, PointPos::End), at(b, PointPos::Start)),
            constraint(ConstraintKind::Equal, &[edge(a), edge(b)], None),
        ]),
        (Geometry::Circle { .. }, Geometry::Circle { .. }) => Some(vec![
            sym(at(a, PointPos::Mid), at(b, PointPos::Mid)),
            constraint(ConstraintKind::Equal, &[edge(a), edge(b)], None),
        ]),
        (Geometry::Ellipse { .. }, Geometry::Ellipse { .. }) => {
            let (major_a, minor_a) = ellipse_axes(model, a)?;
            let (major_b, minor_b) = ellipse_axes(model, b)?;
            let near = |x: PointPos, y: PointPos| -> Option<f64> {
                Some(crate::geometry::distance(
                    image(model.point(major_a, x)?),
                    model.point(major_b, y)?,
                ))
            };
            let far =
                if near(PointPos::End, PointPos::End)? <= near(PointPos::End, PointPos::Start)? {
                    PointPos::End
                } else {
                    PointPos::Start
                };
            Some(vec![
                sym(at(a, PointPos::Mid), at(b, PointPos::Mid)),
                sym(at(major_a, PointPos::End), at(major_b, far)),
                constraint(ConstraintKind::Equal, &[edge(minor_a), edge(minor_b)], None),
            ])
        }
        // by its centre and its ends, which a mirror swaps: a further hold of
        // its size repeats those where an end is at an axis's end
        (Geometry::EllipticalArc { .. }, Geometry::EllipticalArc { .. }) => Some(vec![
            sym(at(a, PointPos::Mid), at(b, PointPos::Mid)),
            sym(at(a, PointPos::Start), at(b, PointPos::End)),
            sym(at(a, PointPos::End), at(b, PointPos::Start)),
        ]),
        (Geometry::Point { .. }, Geometry::Point { .. }) => {
            Some(vec![sym(at(a, PointPos::Start), at(b, PointPos::Start))])
        }
        _ => None,
    }
}

/// What a pick of a curve is: the curve, and its end if an end was picked.
/// A sketch point is none, and neither is what a curve keeps for itself (a
/// control point's circle). The end of the model's arc or spline is its edge:
/// the engine's numbering of its ends need not follow its drawing,
/// so a relation by them could name the other end.
fn pick(model: &SketchModel, item: &SketchItem) -> Option<(GeoId, Option<PointPos>)> {
    let geometry = |geo: GeoId| shape(model, geo);
    let (geo, end) = match *item {
        SketchItem::Edge { geo } => (geo, None),
        // the origin is a point, not an axis's end
        SketchItem::Point { geo, .. } if geo.is_axis() => return None,
        SketchItem::Point {
            geo,
            pos: pos @ (PointPos::Start | PointPos::End),
        } => {
            let trusted = own(geo) || matches!(geometry(geo), Some(Geometry::Line { .. }));
            (geo, trusted.then_some(pos))
        }
        _ => return None,
    };
    if model.is_internal(geo) {
        return None;
    }
    match (geometry(geo)?, end) {
        (Geometry::Point { .. }, _) => None,
        (Geometry::Circle { .. } | Geometry::Ellipse { .. }, Some(_)) => None,
        (Geometry::BSpline { periodic: true, .. }, Some(_)) => None,
        _ => Some((geo, end)),
    }
}

/// Whether two curves can be of equal curvature anywhere. A line has none but
/// where a spline's comes to none.
fn can_bend_alike(model: &SketchModel, a: GeoId, b: GeoId) -> bool {
    let kind = |g: GeoId| shape(model, g);
    let line = |g: GeoId| matches!(kind(g), Some(Geometry::Line { .. }));
    // the sketch's own: the model's stays as bent as it is
    let spline = |g: GeoId| own(g) && matches!(kind(g), Some(Geometry::BSpline { .. }));
    (!line(a) || spline(b)) && (!line(b) || spline(a))
}

/// Whether ends `ea` and `eb` can meet in equal curvature: two curves that
/// always bend the way they run (an arc, an ellipse) meeting start to start
/// or end to end run opposite ways there, an S, which no curvature makes one.
fn can_meet_alike(model: &SketchModel, ea: GeoRef, eb: GeoRef) -> bool {
    let fixed = |g: GeoId| {
        matches!(
            model.geometry(g).map(|i| &i.geometry),
            Some(Geometry::Arc { .. } | Geometry::EllipticalArc { .. })
        )
    };
    !(fixed(ea.geo) && fixed(eb.geo) && ea.pos == eb.pos)
}

/// Whether the two ends' relation can be: for Equal Curvature, as above; a
/// flow from the end of a spline of the sketch's own ([`flows_from`]).
fn ends_fit(model: &SketchModel, relation: Relation, ea: GeoRef, eb: GeoRef) -> bool {
    if relation == Relation::Flow && !flows_from(model, ea.geo) && !flows_from(model, eb.geo) {
        return false;
    }
    !relation.bends() || can_meet_alike(model, ea, eb)
}

/// Whether a flow can leave from curve `geo`'s end: a
/// spline of the sketch's own, the one curve that can shape how fast it bends
/// there (a bridge is one). An arc or a line cannot, and leaves the other to
/// find, mid-curve, a place as straight and as still as itself.
fn flows_from(model: &SketchModel, geo: GeoId) -> bool {
    own(geo)
        && matches!(
            model.geometry(geo).map(|i| &i.geometry),
            Some(Geometry::BSpline { .. })
        )
}

/// How near a point lies to a curve to be on it, for a curve's end on a
/// curve ([`end_on_ops`]), in millimetres: a model's vertex and its edges
/// agree to far less, and a hair beside a curve is not on it.
const ON: f64 = 1e-4;

/// How far `p` is from curve `g`, within its extent (a line's segment,
/// an arc's sweep, a B-spline between its ends).
fn off_curve(p: cad_protocol::sketch::Point2, g: &Geometry) -> f64 {
    match crate::spline::Nurbs::of(g) {
        Some(n) => n.closest(p).1,
        None => crate::geometry::distance_to_curve(p, g),
    }
}

/// The ends of `a` that are its own to name, where they lie now.
fn own_ends(model: &SketchModel, a: GeoId) -> Vec<(PointPos, Point2)> {
    if a.is_axis() {
        return vec![];
    }
    let geometry = match model.geometry(a) {
        Some(i) => &i.geometry,
        None => return vec![],
    };
    if matches!(
        geometry,
        Geometry::Circle { .. }
            | Geometry::Ellipse { .. }
            | Geometry::Point { .. }
            | Geometry::BSpline { periodic: true, .. }
    ) {
        return vec![];
    }
    if !own(a) && !matches!(geometry, Geometry::Line { .. }) {
        return vec![];
    }
    [PointPos::Start, PointPos::End]
        .into_iter()
        .filter_map(|pos| Some((pos, model.point(a, pos)?)))
        .collect()
}

/// Tangent or Equal Curvature between any two curves, as picked:
///
/// - **two ends**: those ends, end to end, which joins them;
/// - **an end and a curve**: the end on the curve and tangent there, end to
///   end where it is joined to one of the curve's ends;
/// - **two curves**: where they meet end to end; else where the end of one
///   lies on the other; else wherever they come to touch, for Tangent, by
///   their edges; and for Equal Curvature, which is a matter of ends, by
///   their nearest ends.
fn smooth_ops(
    model: &SketchModel,
    relation: Relation,
    items: &[SketchItem],
) -> Option<Vec<SketchOp>> {
    let [x, y] = items else {
        return None;
    };
    let ((a, ea), (b, eb)) = (pick(model, x)?, pick(model, y)?);
    // nor a curve with itself or its own control polygon
    if a == b || family(model, a) == family(model, b) {
        return None;
    }
    // an axis is no curve's end to bend alike with: the solver reads a
    // curvature on curves alone
    if relation == Relation::Curvature && (a.is_axis() || b.is_axis()) {
        return None;
    }
    let kind = |g: GeoId| shape(model, g);
    let line = |g: GeoId| matches!(kind(g), Some(Geometry::Line { .. }));
    // a control polygon's leg that is no end leg ([`leg_ops`]) is a line, to
    // what a line of the sketch is tangent to by its edge: not to a spline
    // (worked out only for a construction line: the dock asks this of every
    // relation as the selection changes)
    let round = |g: GeoId| {
        matches!(
            kind(g),
            Some(Geometry::Arc { .. } | Geometry::Circle { .. })
        )
    };
    let construction = |g: GeoId| model.geometry(g).is_some_and(|i| i.construction);
    if construction(a) || construction(b) {
        let legs = model.control_legs();
        if (legs.contains_key(&a) && !round(b)) || (legs.contains_key(&b) && !round(a)) {
            return None;
        }
    }
    if line(a) && line(b) {
        return None;
    }
    if relation.bends() && !can_bend_alike(model, a, b) {
        return None;
    }
    let by_ends = |ra: GeoRef, rb: GeoRef, joined| {
        ends_fit(model, relation, ra, rb).then(|| end_ops(model, relation, ra, rb, joined))
    };
    let joined_at = |ra: GeoRef, rb: GeoRef| {
        joints(model, ra.geo, rb.geo)
            .into_iter()
            .find(|(p, q, _)| *p == ra && *q == rb)
            .and_then(|(_, _, c)| c)
    };
    match (ea, eb) {
        (Some(pa), Some(pb)) => {
            let (ra, rb) = (at(a, pa), at(b, pb));
            by_ends(ra, rb, joined_at(ra, rb))
        }
        (Some(pa), None) => end_and_curve(model, relation, a, pa, b),
        (None, Some(pb)) => end_and_curve(model, relation, b, pb, a),
        (None, None) => {
            // where they meet end to end, the first of them that can
            for (ra, rb, joined) in joints(model, a, b) {
                if ends_fit(model, relation, ra, rb) {
                    return Some(end_ops(model, relation, ra, rb, joined));
                }
            }
            // where the end of one lies along the other
            for (s, c) in [(a, b), (b, a)] {
                let Some(g) = kind(c) else {
                    continue;
                };
                if let Some((pos, _)) = own_ends(model, s)
                    .into_iter()
                    .find(|(_, q)| off_curve(*q, g) <= ON)
                {
                    return end_and_curve(model, relation, s, pos, c);
                }
            }
            if relation == Relation::Tangent {
                // a 3D sketch relates a curve by its ends and points alone
                return model.state.space.is_none().then(|| {
                    vec![constraint(
                        ConstraintKind::Tangent,
                        &[edge(a), edge(b)],
                        None,
                    )]
                });
            }
            nearest_ends_ops(model, relation, a, b)
        }
    }
}

/// `s`'s end `pos` and curve `c`: end to end where it is joined to one of
/// `c`'s ends, else the end on the curve.
fn end_and_curve(
    model: &SketchModel,
    relation: Relation,
    s: GeoId,
    pos: PointPos,
    c: GeoId,
) -> Option<Vec<SketchOp>> {
    let end = at(s, pos);
    // a flow leaves from a spline's end (`flows_from`)
    if relation == Relation::Flow && !flows_from(model, s) {
        return None;
    }
    if let Some((ra, rb, joined)) = joints(model, s, c)
        .into_iter()
        .find(|(ra, _, _)| *ra == end)
    {
        return ends_fit(model, relation, ra, rb).then(|| end_ops(model, relation, ra, rb, joined));
    }
    // nearest a spline at its own end: to that end, which is where it would
    // slide to and stop, a spline having no way on (a line's and an arc's go on)
    if let (Some(q), Some(g @ Geometry::BSpline { .. })) =
        (model.point(s, pos), model.geometry(c).map(|i| &i.geometry))
    {
        let d = off_curve(q, g);
        for (other, e) in own_ends(model, c) {
            let re = at(c, other);
            if (crate::geometry::distance(q, e) - d).abs() < 1e-9
                && d > ON
                && ends_fit(model, relation, end, re)
            {
                return Some(end_ops(model, relation, end, re, None));
            }
        }
    }
    Some(end_on_ops(model, relation, s, pos, c))
}

/// Equal Curvature of two curves apart: by the ends of them nearest each
/// other, else, one with none (a circle, an ellipse), the other's nearest
/// end on it. The ends that cannot meet alike ([`can_meet_alike`]) are passed
/// over.
fn nearest_ends_ops(
    model: &SketchModel,
    relation: Relation,
    a: GeoId,
    b: GeoId,
) -> Option<Vec<SketchOp>> {
    let (ends_a, ends_b) = (own_ends(model, a), own_ends(model, b));
    let mut best: Option<(f64, GeoRef, GeoRef)> = None;
    for (pa, p) in &ends_a {
        for (pb, q) in &ends_b {
            let (ra, rb) = (at(a, *pa), at(b, *pb));
            let d = crate::geometry::distance(*p, *q);
            if ends_fit(model, relation, ra, rb) && best.as_ref().is_none_or(|x| d < x.0) {
                best = Some((d, ra, rb));
            }
        }
    }
    if let Some((_, ra, rb)) = best {
        return Some(end_ops(model, relation, ra, rb, None));
    }
    if !ends_a.is_empty() && !ends_b.is_empty() {
        return None;
    }
    for (s, c, ends) in [(a, b, &ends_a), (b, a, &ends_b)] {
        if relation == Relation::Flow && !flows_from(model, s) {
            continue;
        }
        let Some(g) = shape(model, c) else {
            continue;
        };
        if let Some((pos, _)) = ends
            .iter()
            .min_by(|x, y| off_curve(x.1, g).total_cmp(&off_curve(y.1, g)))
        {
            return Some(end_on_ops(model, relation, s, *pos, c));
        }
    }
    None
}

/// Perpendicular between a line and a curve, or any two curves:
/// an end picked, or lying on the other curve, held there and square to it,
/// whatever the curve; two ends, or two that meet end to end, there; else, of
/// a line and a circle or an arc, the line through its centre, square to it
/// where they cross (the engine's two forms); else the end of one nearest the
/// other, goes on it. Two lines are the plain relation of two lines.
fn normal_ops(model: &SketchModel, items: &[SketchItem]) -> Option<Vec<SketchOp>> {
    let [x, y] = items else {
        return None;
    };
    let ((a, ea), (b, eb)) = (pick(model, x)?, pick(model, y)?);
    if a == b || family(model, a) == family(model, b) {
        return None;
    }
    let kind = |g: GeoId| shape(model, g);
    let line = |g: GeoId| matches!(kind(g), Some(Geometry::Line { .. }));
    if line(a) && line(b) {
        return None;
    }
    let square = |refs: &[GeoRef]| constraint(ConstraintKind::Perpendicular, refs, None);
    let on_it = |s: GeoId, pos: PointPos, c: GeoId| -> Vec<SketchOp> {
        let end = at(s, pos);
        // joined to one of its ends: end to end, in the coincident's place
        if let Some((ra, rb, joined)) = joints(model, s, c)
            .into_iter()
            .find(|(ra, _, _)| *ra == end)
        {
            return joined
                .map(|constraint| SketchOp::DeleteConstraint { constraint })
                .into_iter()
                .chain([square(&[ra, rb])])
                .collect();
        }
        let gone = model.state.constraints.iter().filter(|k| {
            k.kind == ConstraintKind::PointOnCurve && k.first == end && k.second == Some(edge(c))
        });
        let mut gone: Vec<_> = gone.map(|k| k.id).collect();
        gone.sort_by(|p, q| q.cmp(p));
        gone.into_iter()
            .map(|constraint| SketchOp::DeleteConstraint { constraint })
            .chain([square(&[end, edge(c)])])
            .collect()
    };
    match (ea, eb) {
        (Some(pa), Some(pb)) => {
            let (ra, rb) = (at(a, pa), at(b, pb));
            let joined = joints(model, a, b)
                .into_iter()
                .find(|(p, q, _)| *p == ra && *q == rb)
                .and_then(|(_, _, c)| c);
            Some(
                joined
                    .map(|constraint| SketchOp::DeleteConstraint { constraint })
                    .into_iter()
                    .chain([square(&[ra, rb])])
                    .collect(),
            )
        }
        (Some(pa), None) => Some(on_it(a, pa, b)),
        (None, Some(pb)) => Some(on_it(b, pb, a)),
        (None, None) => {
            if let Some((ra, rb, joined)) = joints(model, a, b).into_iter().next() {
                return Some(
                    joined
                        .map(|constraint| SketchOp::DeleteConstraint { constraint })
                        .into_iter()
                        .chain([square(&[ra, rb])])
                        .collect(),
                );
            }
            // the line's end lying on it first, as it has been; then either's
            let order = if line(b) {
                [(b, a), (a, b)]
            } else {
                [(a, b), (b, a)]
            };
            for (s, c) in order {
                let Some(g) = kind(c) else {
                    continue;
                };
                if let Some((pos, _)) = own_ends(model, s)
                    .into_iter()
                    .find(|(_, q)| off_curve(*q, g) <= ON)
                {
                    return Some(on_it(s, pos, c));
                }
            }
            let round = |g: GeoId| {
                matches!(
                    kind(g),
                    Some(Geometry::Circle { .. } | Geometry::Arc { .. })
                )
            };
            // (no plane in a 3D sketch for that to hold on: by an end, below)
            if ((line(a) && round(b)) || (line(b) && round(a))) && model.state.space.is_none() {
                return Some(vec![square(&[edge(a), edge(b)])]);
            }
            // a 3D sketch or not, an end goes on the other
            let mut best: Option<(f64, GeoId, PointPos, GeoId)> = None;
            for (s, c) in order {
                let Some(g) = kind(c) else {
                    continue;
                };
                for (pos, q) in own_ends(model, s) {
                    let d = off_curve(q, g);
                    if best.as_ref().is_none_or(|x| d < x.0) {
                        best = Some((d, s, pos, c));
                    }
                }
            }
            best.map(|(_, s, pos, c)| on_it(s, pos, c))
        }
    }
}

/// Tangent or Equal Curvature of curve `s`'s end `end` and curve `c`: the
/// end held on the curve and tangent there, by one relation of its end and
/// the curve (a point-on relation holding it there gives way to it). Never
/// by the other curve's ends: the engine's numbering of a projected arc's or
/// spline's ends need not follow their drawing.
///
/// Held already to a point that stays where it is, on a curve that does (a
/// vertex of the model at the curve's end or along it), the
/// end stays there: the tangent is via the curve's own end, holding its
/// direction alone, as a second hold on the curve would be redundant and
/// refused (the engine's `angle_at_point`). An end picked that a vertex holds
/// a hair off the curve (a sliver of the model between two of its vertices)
/// is tangent to the curve where it passes nearest, held where it is.
fn end_on_ops(
    model: &SketchModel,
    relation: Relation,
    s: GeoId,
    end: PointPos,
    c: GeoId,
) -> Vec<SketchOp> {
    let pe = at(s, end);
    let constraints = &model.state.constraints;
    let kind = relation.smooth_kind();
    let mut made: Vec<SketchOp> = vec![];
    if relation.bends() {
        made.extend(shown_for_curvature(model, &[s, c]));
    }
    // held to a point that stays where it is, by a curve that stays too
    let pinned = relation == Relation::Tangent
        && !own(c)
        && constraints.iter().any(|k| {
            let other = if k.first == pe {
                k.second
            } else if k.second == Some(pe) {
                Some(k.first)
            } else {
                None
            };
            k.kind == ConstraintKind::Coincident && other.is_some_and(|o| !own(o.geo))
        });
    if pinned {
        return vec![constraint(
            ConstraintKind::Tangent,
            &[edge(s), edge(c), pe],
            None,
        )];
    }
    let mut gone: Vec<cad_protocol::sketch::ConstraintId> = constraints
        .iter()
        .filter(|k| {
            k.kind == ConstraintKind::PointOnCurve && k.first == pe && k.second == Some(edge(c))
        })
        .map(|k| k.id)
        .collect();
    // highest first: deleting renumbers what comes after
    gone.sort_by(|x, y| y.cmp(x));
    gone.into_iter()
        .map(|constraint| SketchOp::DeleteConstraint { constraint })
        .chain(made)
        .chain([constraint(kind, &[pe, edge(c)], None)])
        .collect()
}

/// Showing the control points of the sketch's own splines among `geos` that
/// do not show them yet, which hold their weights, for Equal Curvature.
/// Never another's: what the model or another sketch has
/// is not this sketch's to show.
fn shown_for_curvature(model: &SketchModel, geos: &[GeoId]) -> Vec<SketchOp> {
    let shown: Vec<GeoId> = model.control_points().into_iter().map(|(g, _)| g).collect();
    geos.iter()
        .filter(|g| {
            own(**g)
                && matches!(
                    model.geometry(**g).map(|i| &i.geometry),
                    Some(Geometry::BSpline { .. })
                )
                && !shown.contains(g)
        })
        .map(|g| SketchOp::ShowControlPoints { geo: *g })
        .collect()
}

/// Relations that apply to the selection as it is, in toolbar order:
/// those that would add something ([`fresh_ops`]).
pub fn applicable(model: &SketchModel, items: &[SketchItem]) -> Vec<Relation> {
    if items.is_empty() {
        return vec![];
    }
    Relation::ALL
        .into_iter()
        .filter(|r| fresh_ops(model, *r, items).is_ok())
        .collect()
}

/// Why a relation does not fit what is selected (the
/// dock dims it, saying why, and refuses it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhyNot {
    /// It holds already: nothing to add.
    Already,
    /// A relation that holds says otherwise (Vertical on a line held
    /// Horizontal): the solver could only shrink the geometry to a point
    /// or fail.
    Contradicts(ConstraintKind),
    /// In a 3D sketch, with those on other planes it would leave the two
    /// points, or a line's ends, nowhere to be but in one place.
    OnePoint,
    /// It does not take what is selected, nor anything more picked.
    Needs,
    /// What is picked is all the model's, another sketch's or the
    /// origin, which stay where they are: a relation needs some of the
    /// sketch's own.
    Theirs,
}

/// A relation's references in order, the absent ones last: what
/// [`Held`] keys them by.
type Refs = [Option<GeoRef>; 3];

fn refs(first: GeoRef, second: Option<GeoRef>, third: Option<GeoRef>) -> Refs {
    match (second, third) {
        (None, Some(t)) => [Some(first), Some(t), None],
        _ => [Some(first), second, third],
    }
}

/// Whether a relation of `kind` holds whichever way round its two
/// references go.
fn unordered(kind: ConstraintKind) -> bool {
    !matches!(
        kind,
        ConstraintKind::Midpoint | ConstraintKind::Symmetric | ConstraintKind::PointOnCurve
    )
}

/// The relations that hold, of the kinds asked, keyed by kind and
/// references (either way round for those that have no order): taken in
/// one pass, so a check of a selection of every line grows with the
/// sketch, not its square (the dock and the context toolbar check every
/// relation on each pointer move).
struct Held(std::collections::HashSet<(ConstraintKind, Refs)>);

impl Held {
    fn of(model: &SketchModel, kinds: &[ConstraintKind]) -> Self {
        let mut set = std::collections::HashSet::new();
        for c in model
            .state
            .constraints
            .iter()
            .filter(|c| kinds.contains(&c.kind))
        {
            let r = refs(c.first, c.second, c.third);
            if let [Some(a), Some(b), None] = r
                && unordered(c.kind)
            {
                set.insert((c.kind, [Some(b), Some(a), None]));
            }
            set.insert((c.kind, r));
        }
        Self(set)
    }

    fn holds(&self, kind: ConstraintKind, refs: &Refs) -> bool {
        self.0.contains(&(kind, *refs))
    }
}

/// Whether `items` are two or more points all held in one place
/// ([`places`]), which Horizontal and Vertical find so already.
fn level_already(model: &SketchModel, relation: Relation, items: &[SketchItem]) -> bool {
    if !matches!(relation, Relation::Horizontal | Relation::Vertical) || items.len() < 2 {
        return false;
    }
    let Some(points) = items.iter().map(point_ref).collect::<Option<Vec<GeoRef>>>() else {
        return false;
    };
    places(model, &points).iter().all(|first| *first == 0)
}

/// What says otherwise than `kind` on the same references.
fn opposite(kind: ConstraintKind) -> Option<ConstraintKind> {
    match kind {
        ConstraintKind::Horizontal => Some(ConstraintKind::Vertical),
        ConstraintKind::Vertical => Some(ConstraintKind::Horizontal),
        ConstraintKind::Parallel | ConstraintKind::Collinear => Some(ConstraintKind::Perpendicular),
        ConstraintKind::Perpendicular => Some(ConstraintKind::Parallel),
        _ => None,
    }
}

/// [`ops`] without the relations that hold already: what `relation` adds
/// to `items`, or why it adds nothing.
pub fn fresh_ops(
    model: &SketchModel,
    relation: Relation,
    items: &[SketchItem],
) -> Result<Vec<SketchOp>, WhyNot> {
    let all = match any_ops(model, relation, items) {
        Ok(all) => all,
        // points held in one place are level and plumb already: said so,
        // not that the relation needs something else picked
        Err(_) if level_already(model, relation, items) => return Err(WhyNot::Already),
        Err(_) => return Err(WhyNot::Needs),
    };
    if !each_holds_own(&all) {
        return Err(WhyNot::Theirs);
    }
    let mut kinds = vec![];
    for op in &all {
        if let SketchOp::AddConstraint { kind, .. } = op {
            for k in [Some(*kind), opposite(*kind)].into_iter().flatten() {
                if !kinds.contains(&k) {
                    kinds.push(k);
                }
            }
        }
    }
    let held = Held::of(model, &kinds);
    let mut out = Vec::with_capacity(all.len());
    let mut added = false;
    for op in all {
        if let SketchOp::AddConstraint {
            kind,
            first,
            second,
            third,
            ..
        } = &op
        {
            // a point joined to one of a curve's ends is on it already
            if *kind == ConstraintKind::PointOnCurve
                && let Some(c) = second
                && joined_to_end(model, *first, c.geo)
            {
                continue;
            }
            // in a 3D sketch each plane's Horizontal and Vertical is its own:
            // held on the Top Plane, two points take the Front's too
            if let Some(plane) = model.reads_on()
                && matches!(kind, ConstraintKind::Horizontal | ConstraintKind::Vertical)
            {
                match crate::space::adds(&model.state, plane, *kind, *first, *second) {
                    Adds::Something => {
                        added = true;
                        out.push(op);
                    }
                    Adds::Nothing => {}
                    Adds::OnePoint => return Err(WhyNot::OnePoint),
                }
                continue;
            }
            let r = refs(*first, *second, *third);
            if let Some(other) = opposite(*kind)
                && held.holds(other, &r)
            {
                return Err(WhyNot::Contradicts(other));
            }
            if held.holds(*kind, &r) {
                continue;
            }
            added = true;
        } else if !matches!(op, SketchOp::DeleteConstraint { .. }) {
            // a Pierce, a spline's control points shown: something new
            added = true;
        }
        out.push(op);
    }
    if !added {
        return Err(WhyNot::Already);
    }
    let gone = superseded(model, &out);
    if gone.is_empty() {
        return Ok(out);
    }
    // highest first: deleting renumbers what comes after
    let mut deletes: Vec<_> = out
        .iter()
        .filter_map(|op| match op {
            SketchOp::DeleteConstraint { constraint } => Some(*constraint),
            _ => None,
        })
        .chain(gone)
        .collect();
    deletes.sort_by(|a, b| b.cmp(a));
    deletes.dedup();
    Ok(deletes
        .into_iter()
        .map(|constraint| SketchOp::DeleteConstraint { constraint })
        .chain(
            out.into_iter()
                .filter(|op| !matches!(op, SketchOp::DeleteConstraint { .. })),
        )
        .collect())
}

/// Whether a coincident relation joins point `p` to an end of curve `c`.
fn joined_to_end(model: &SketchModel, p: GeoRef, c: GeoId) -> bool {
    model.state.constraints.iter().any(|k| {
        let other = if k.first == p {
            k.second
        } else if k.second == Some(p) {
            Some(k.first)
        } else {
            None
        };
        k.kind == ConstraintKind::Coincident
            && other.is_some_and(|o| o.geo == c && matches!(o.pos, PointPos::Start | PointPos::End))
    })
}

/// The horizontal and vertical relations `ops` take the place of: a line
/// of the sketch's own made parallel, collinear or perpendicular to the
/// model's line (or another sketch's) has its direction from that line
/// now. Kept, it would be redundant, and the engine solves nothing with a
/// redundant relation: the line would stay where it was, short of the
/// model's. What else a relation makes redundant gives way
/// once the engine names it (the editor's `give_way`); not these: of two
/// redundant relations of one equation each, the engine names the newer,
/// which would refuse the relation asked for.
fn superseded(model: &SketchModel, ops: &[SketchOp]) -> Vec<cad_protocol::sketch::ConstraintId> {
    let mut out = vec![];
    for op in ops {
        let SketchOp::AddConstraint {
            kind:
                ConstraintKind::Parallel | ConstraintKind::Collinear | ConstraintKind::Perpendicular,
            first,
            second: Some(second),
            ..
        } = op
        else {
            continue;
        };
        for (line, by) in [(first.geo, second.geo), (second.geo, first.geo)] {
            if !own(line) || own(by) {
                continue;
            }
            out.extend(
                model
                    .state
                    .constraints
                    .iter()
                    .filter(|c| {
                        matches!(
                            c.kind,
                            ConstraintKind::Horizontal | ConstraintKind::Vertical
                        ) && c.first.geo == line
                            && c.second.is_none_or(|r| r.geo == line)
                    })
                    .map(|c| c.id),
            );
        }
    }
    out
}

/// Why `relation` does not fit `items` now, `None` when it does, now or
/// with more picked (nothing selected: it waits for picks).
pub fn why_not(model: &SketchModel, relation: Relation, items: &[SketchItem]) -> Option<WhyNot> {
    if items.is_empty() {
        return None;
    }
    match fresh_ops(model, relation, items) {
        Ok(_) => None,
        Err(WhyNot::Needs) if accepts(model, relation, items) => None,
        Err(why) => Some(why),
    }
}

/// The op the relation command sends ([`ops`]): [`constraint`]'s, the
/// reference `first` picked first.
#[cfg(test)]
fn picked(kind: ConstraintKind, refs: &[GeoRef], first: RefSlot) -> SketchOp {
    let mut op = constraint(kind, refs, None);
    if let SketchOp::AddConstraint { picked_first, .. } = &mut op {
        *picked_first = Some(first);
    }
    op
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{GeometryItem, PointPos, SketchState};

    fn model() -> SketchModel {
        let line = |id, start, end| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 1.0]),
                line(1, [12.0, 0.0], [13.0, 9.0]),
            ],
            ..Default::default()
        })
    }

    fn e(i: i32) -> SketchItem {
        SketchItem::Edge { geo: GeoId(i) }
    }

    fn pt(i: i32, pos: PointPos) -> SketchItem {
        SketchItem::Point { geo: GeoId(i), pos }
    }

    #[test]
    fn what_applies_to_what() {
        let m = model();
        assert_eq!(
            applicable(&m, &[e(0)]),
            [Relation::Horizontal, Relation::Vertical, Relation::Fix]
        );
        assert_eq!(
            applicable(&m, &[e(0), e(1)]),
            [
                Relation::Horizontal,
                Relation::Vertical,
                Relation::Parallel,
                Relation::Perpendicular,
                Relation::Equal,
                Relation::Collinear,
                Relation::Fix
            ]
        );
        assert_eq!(
            applicable(&m, &[pt(0, PointPos::End), pt(1, PointPos::Start)]),
            [
                Relation::Coincident,
                Relation::Horizontal,
                Relation::Vertical,
                Relation::Fix
            ]
        );
        assert_eq!(
            applicable(&m, &[pt(1, PointPos::Start), e(0)]),
            [Relation::Coincident, Relation::Midpoint, Relation::Fix]
        );
        // two ends of the same line cannot coincide
        assert!(
            ops(
                &m,
                Relation::Coincident,
                &[pt(0, PointPos::Start), pt(0, PointPos::End)]
            )
            .is_err()
        );
        // the origin is a point like any other
        assert!(
            ops(
                &m,
                Relation::Coincident,
                &[pt(1, PointPos::Start), SketchItem::origin()]
            )
            .is_ok()
        );
    }

    #[test]
    fn picking_order_accepts_partial_selections() {
        let m = model();
        assert!(accepts(&m, Relation::Horizontal, &[pt(0, PointPos::End)]));
        assert!(!complete(&m, Relation::Horizontal, &[pt(0, PointPos::End)]));
        assert!(complete(&m, Relation::Horizontal, &[e(1)]));
        assert!(accepts(&m, Relation::Parallel, &[e(0)]));
        assert!(!accepts(&m, Relation::Parallel, &[pt(0, PointPos::End)]));
        let ops = ops(&m, Relation::Midpoint, &[e(0), pt(1, PointPos::Start)]).unwrap();
        assert!(matches!(
            ops[0],
            SketchOp::AddConstraint {
                kind: ConstraintKind::Midpoint,
                first: GeoRef {
                    geo: GeoId(1),
                    pos: PointPos::Start
                },
                second: Some(GeoRef {
                    geo: GeoId(0),
                    pos: PointPos::None
                }),
                ..
            }
        ));
    }
}

#[cfg(test)]
mod round_tests {
    use super::*;
    use cad_protocol::sketch::{Constraint, ConstraintId, GeometryItem, PointPos, SketchState};

    /// A line, an arc joined to its end by a coincident, a circle apart.
    fn model() -> SketchModel {
        let item = |id, geometry| GeometryItem {
            id: GeoId(id),
            geometry,
            construction: false,
        };
        SketchModel::new(SketchState {
            geometry: vec![
                item(
                    0,
                    Geometry::Line {
                        start: [0.0, 0.0],
                        end: [10.0, 0.0],
                    },
                ),
                item(
                    1,
                    Geometry::Arc {
                        center: [10.0, 5.0],
                        radius: 5.0,
                        start_angle: -std::f64::consts::FRAC_PI_2,
                        end_angle: 0.0,
                    },
                ),
                item(
                    2,
                    Geometry::Circle {
                        center: [30.0, 30.0],
                        radius: 4.0,
                    },
                ),
            ],
            constraints: vec![Constraint {
                id: ConstraintId(0),
                kind: ConstraintKind::Coincident,
                first: at(GeoId(0), PointPos::End),
                second: Some(at(GeoId(1), PointPos::Start)),
                third: None,
                value: None,
                name: None,
                driving: true,
                active: true,
                label: None,
                expression: None,
            }],
            ..Default::default()
        })
    }

    fn e(i: i32) -> SketchItem {
        SketchItem::Edge { geo: GeoId(i) }
    }

    #[test]
    fn tangent_end_to_end_takes_the_coincidents_place() {
        let m = model();
        assert_eq!(
            ops(&m, Relation::Tangent, &[e(0), e(1)]).unwrap(),
            vec![
                SketchOp::DeleteConstraint {
                    constraint: ConstraintId(0)
                },
                picked(
                    ConstraintKind::Tangent,
                    &[at(GeoId(0), PointPos::End), at(GeoId(1), PointPos::Start)],
                    RefSlot::First
                ),
            ]
        );
        // apart: tangent along their edges
        assert_eq!(
            ops(&m, Relation::Tangent, &[e(0), e(2)]).unwrap(),
            vec![picked(
                ConstraintKind::Tangent,
                &[edge(GeoId(0)), edge(GeoId(2))],
                RefSlot::First
            )]
        );
        assert!(
            ops(&m, Relation::Tangent, &[e(1), e(2)]).is_ok(),
            "two round ones"
        );
        assert!(accepts(&m, Relation::Tangent, &[e(2)]));
        assert!(!accepts(&m, Relation::Tangent, &[SketchItem::origin()]));
    }

    /// The relation command names the reference picked first
    /// (`picked_first`), whichever order the relation's
    /// kind takes its references in: a line before a curve, a point
    /// before what it is on, a curve's end for the curve picked.
    #[test]
    fn the_first_pick_is_named_whatever_order_its_kind_takes() {
        let m = model();
        let first = |relation, picks: &[SketchItem]| -> Option<RefSlot> {
            match ops(&m, relation, picks).unwrap().last() {
                Some(SketchOp::AddConstraint { picked_first, .. }) => *picked_first,
                other => panic!("{other:?}"),
            }
        };
        // a line and the circle: each first as it is picked
        assert_eq!(
            first(Relation::Tangent, &[e(0), e(2)]),
            Some(RefSlot::First)
        );
        assert_eq!(
            first(Relation::Tangent, &[e(2), e(0)]),
            Some(RefSlot::First)
        );
        // joined end to end: the curve picked is its end there
        assert_eq!(
            first(Relation::Tangent, &[e(1), e(0)]),
            Some(RefSlot::First)
        );
        // a point and what it goes on, or at the middle of
        let end = SketchItem::Point {
            geo: GeoId(1),
            pos: PointPos::End,
        };
        for relation in [Relation::Coincident, Relation::Midpoint] {
            assert_eq!(first(relation, &[end, e(0)]), Some(RefSlot::First));
            assert_eq!(first(relation, &[e(0), end]), Some(RefSlot::Second));
        }
        // a point on a circle's centre: by the circle picked
        assert_eq!(
            first(Relation::Concentric, &[e(2), SketchItem::origin()]),
            Some(RefSlot::Second)
        );
    }

    #[test]
    fn concentric_and_round_curves_elsewhere() {
        let m = model();
        assert_eq!(
            ops(&m, Relation::Concentric, &[e(1), e(2)]).unwrap(),
            vec![picked(
                ConstraintKind::Concentric,
                &[edge(GeoId(1)), edge(GeoId(2))],
                RefSlot::First
            )]
        );
        assert_eq!(
            ops(&m, Relation::Concentric, &[SketchItem::origin(), e(2)]).unwrap(),
            vec![picked(
                ConstraintKind::Coincident,
                &[crate::autoconstrain::origin(), at(GeoId(2), PointPos::Mid)],
                RefSlot::First
            )]
        );
        assert!(
            ops(&m, Relation::Concentric, &[e(0), e(2)]).is_err(),
            "not a line"
        );
        // equal radii; a point on an arc
        assert!(ops(&m, Relation::Equal, &[e(1), e(2)]).is_ok());
        assert!(ops(&m, Relation::Equal, &[e(0), e(2)]).is_err());
        assert!(ops(&m, Relation::Coincident, &[SketchItem::origin(), e(2)]).is_ok());
        assert_eq!(
            applicable(&m, &[e(1), e(2)]),
            [
                Relation::Perpendicular,
                Relation::Tangent,
                Relation::Equal,
                Relation::Concentric,
                Relation::Fix,
                Relation::Curvature
            ]
        );
    }
}

#[cfg(test)]
mod pierce_tests {
    use super::*;
    use crate::model::underlay_id;
    use cad_core::ids::{ElementKind, ElementName};
    use cad_protocol::methods::feature::ElementRef;
    use cad_protocol::sketch::{GeometryItem, PointPos, SketchState, UnderlayItem};

    /// A point of the sketch and a curve of another sketch that crosses its
    /// plane take Pierce, which the engine holds where the curve crosses; a
    /// curve in the plane does not.
    #[test]
    fn a_point_and_a_crossing_curve_take_pierce() {
        let mut m = SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [3.0, 3.0],
                },
                construction: false,
            }],
            ..Default::default()
        });
        let curve = |element: u32, in_plane: bool| UnderlayItem {
            source: ElementRef {
                object: "Guide".into(),
                element: ElementName::new(ElementKind::Edge, element),
            },
            geometry: Geometry::Line {
                start: [2.0, 0.0],
                end: [8.0, 0.0],
            },
            in_plane,
            crosses: !in_plane && element != 3,
            space: None,
        };
        m.set_underlay(vec![curve(1, false), curve(2, true), curve(3, false)]);
        let end = SketchItem::Point {
            geo: GeoId(0),
            pos: PointPos::End,
        };
        let crossing = SketchItem::Edge {
            geo: underlay_id(0),
        };
        let pierce = ops(&m, Relation::Pierce, &[end, crossing]).unwrap();
        assert_eq!(
            pierce,
            vec![SketchOp::Pierce {
                point: at(GeoId(0), PointPos::End),
                object: "Guide".into(),
                element: ElementName::new(ElementKind::Edge, 1),
            }]
        );
        assert!(applicable(&m, &[end, crossing]).contains(&Relation::Pierce));
        assert!(
            accepts(&m, Relation::Pierce, &[end]),
            "picking: the curve next"
        );
        let flat = SketchItem::Edge {
            geo: underlay_id(1),
        };
        assert!(
            ops(&m, Relation::Pierce, &[end, flat]).is_err(),
            "in the plane"
        );
        let short = SketchItem::Edge {
            geo: underlay_id(2),
        };
        assert!(
            ops(&m, Relation::Pierce, &[end, short]).is_err(),
            "off the plane but not crossing it"
        );
        assert!(!applicable(&m, &[end]).contains(&Relation::Pierce));
        let its_end = SketchItem::Point {
            geo: underlay_id(0),
            pos: PointPos::Start,
        };
        assert!(
            ops(&m, Relation::Pierce, &[end, its_end]).is_ok(),
            "the curve's end picked stands for the curve"
        );
    }

    /// A curve the sketch has projected already is picked as its copy,
    /// the external that projects it: that stands for the curve, which
    /// crosses the plane (refused, "needs a curve that
    /// crosses this plane"). Its copy in the plane is never the point,
    /// nor is any external: Pierce moves a point of the sketch's own.
    #[test]
    fn a_projected_curve_picked_takes_pierce() {
        use cad_protocol::sketch::{ExternalLink, ExternalMode};
        let source = ElementRef {
            object: "Guide".into(),
            element: ElementName::new(ElementKind::Edge, 1),
        };
        let line = Geometry::Line {
            start: [2.0, 0.0],
            end: [8.0, 0.0],
        };
        let mut m = SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Circle {
                    center: [0.0, 5.0],
                    radius: 1.0,
                },
                construction: false,
            }],
            external: vec![GeometryItem {
                id: GeoId(-3),
                geometry: line.clone(),
                construction: true,
            }],
            external_links: vec![ExternalLink {
                object: source.object.clone(),
                element: source.element.clone(),
                mode: ExternalMode::Projection,
                missing: false,
            }],
            ..Default::default()
        });
        m.set_underlay(vec![UnderlayItem {
            source: source.clone(),
            geometry: line,
            in_plane: false,
            crosses: true,
            space: None,
        }]);
        let centre = SketchItem::Point {
            geo: GeoId(0),
            pos: PointPos::Mid,
        };
        let copy = SketchItem::Edge { geo: GeoId(-3) };
        assert_eq!(
            ops(&m, Relation::Pierce, &[centre, copy]).unwrap(),
            vec![SketchOp::Pierce {
                point: at(GeoId(0), PointPos::Mid),
                object: source.object.clone(),
                element: source.element.clone(),
            }]
        );
        assert!(applicable(&m, &[centre, copy]).contains(&Relation::Pierce));
        let its_end = SketchItem::Point {
            geo: GeoId(-3),
            pos: PointPos::Start,
        };
        assert!(
            ops(&m, Relation::Pierce, &[its_end, copy]).is_err(),
            "no point of the sketch's own"
        );
    }
}

#[cfg(test)]
mod leg_tests {
    use super::*;
    use cad_protocol::sketch::{Constraint, ConstraintId, GeometryItem, PointPos, SketchState};

    /// Two curves by four control points each, shown with their control
    /// polygons' legs as Show Control Points makes them:
    /// the first from (0, 0) to (15, 0), the second from `start`.
    fn two_curves(start: [f64; 2]) -> (SketchModel, GeoId, GeoId, Vec<GeoId>) {
        let mut s = SketchState::default();
        let add = |s: &mut SketchState, g: Geometry, construction| {
            let id = GeoId(s.geometry.len() as i32);
            s.geometry.push(GeometryItem {
                id,
                geometry: g,
                construction,
            });
            id
        };
        let con = |s: &mut SketchState, kind, first: GeoRef, second: GeoRef| {
            let id = ConstraintId(s.constraints.len() as u32);
            s.constraints.push(Constraint {
                id,
                kind,
                first,
                second: Some(second),
                third: None,
                value: None,
                name: None,
                driving: true,
                active: true,
                label: None,
                expression: None,
            });
        };
        let [x, y] = start;
        let polys = [
            vec![[0.0, 0.0], [5.0, 5.0], [10.0, 5.0], [15.0, 0.0]],
            vec![
                [x, y],
                [x + 5.0, y - 5.0],
                [x + 10.0, y + 5.0],
                [x + 15.0, y],
            ],
        ];
        let mut curves = vec![];
        let mut legs = vec![];
        for poles in polys {
            let curve = add(&mut s, crate::spline::by_poles(&poles).unwrap(), false);
            let circles: Vec<GeoId> = poles
                .iter()
                .map(|p| {
                    let c = add(
                        &mut s,
                        Geometry::Circle {
                            center: *p,
                            radius: 1.0,
                        },
                        true,
                    );
                    con(
                        &mut s,
                        ConstraintKind::InternalAlignment,
                        at(c, PointPos::Mid),
                        edge(curve),
                    );
                    c
                })
                .collect();
            for (k, w) in poles.windows(2).enumerate() {
                let leg = add(
                    &mut s,
                    Geometry::Line {
                        start: w[0],
                        end: w[1],
                    },
                    true,
                );
                con(
                    &mut s,
                    ConstraintKind::Coincident,
                    at(leg, PointPos::Start),
                    at(circles[k], PointPos::Mid),
                );
                con(
                    &mut s,
                    ConstraintKind::Coincident,
                    at(leg, PointPos::End),
                    at(circles[k + 1], PointPos::Mid),
                );
                legs.push(leg);
            }
            curves.push(curve);
        }
        (SketchModel::new(s), curves[0], curves[1], legs)
    }

    /// The first leg of one curve picked with another curve: Tangent and
    /// Equal Curvature are offered and make the curves' ends meet
    /// tangent, in place of the coincident that joined them; not joined,
    /// at the other spline's nearest end. A middle leg is a line only.
    #[test]
    fn an_end_leg_and_a_curve_meet_tangent() {
        let (m, a, b, legs) = two_curves([15.0, 0.0]);
        let first_of_b = SketchItem::Edge { geo: legs[3] };
        let a_curve = SketchItem::Edge { geo: a };
        assert!(applicable(&m, &[first_of_b, a_curve]).contains(&Relation::Tangent));
        assert!(applicable(&m, &[first_of_b, a_curve]).contains(&Relation::Curvature));
        let made = ops(&m, Relation::Tangent, &[first_of_b, a_curve]).unwrap();
        assert_eq!(
            made.last(),
            Some(&picked(
                ConstraintKind::Tangent,
                &[at(b, PointPos::Start), at(a, PointPos::End)],
                RefSlot::First
            )),
            "the second curve's start tangent to the first's end"
        );
        // apart: joined at the nearest end
        let (m, a, b, legs) = two_curves([20.0, 3.0]);
        let made = ops(
            &m,
            Relation::Tangent,
            &[
                SketchItem::Edge { geo: legs[3] },
                SketchItem::Edge { geo: a },
            ],
        )
        .unwrap();
        assert_eq!(
            made,
            vec![picked(
                ConstraintKind::Tangent,
                &[at(b, PointPos::Start), at(a, PointPos::End)],
                RefSlot::First
            )]
        );
        // a middle leg: a line, which a spline is no tangent to
        assert!(
            ops(
                &m,
                Relation::Tangent,
                &[
                    SketchItem::Edge { geo: legs[4] },
                    SketchItem::Edge { geo: a }
                ]
            )
            .is_err()
        );
    }
}

/// Any two curves, whatever they are and wherever they are.
#[cfg(test)]
mod any_curves_tests {
    use super::*;
    use cad_protocol::sketch::{GeometryItem, SketchState};

    fn item(id: i32, geometry: Geometry) -> GeometryItem {
        GeometryItem {
            id: GeoId(id),
            geometry,
            construction: false,
        }
    }

    fn scene() -> SketchModel {
        SketchModel::new(SketchState {
            geometry: vec![
                item(
                    0,
                    Geometry::Arc {
                        center: [0.0, 0.0],
                        radius: 10.0,
                        start_angle: 0.0,
                        end_angle: 2.0,
                    },
                ),
                item(
                    1,
                    crate::spline::by_poles(&[
                        [30.0, 0.0],
                        [40.0, 10.0],
                        [50.0, 0.0],
                        [60.0, 10.0],
                    ])
                    .unwrap(),
                ),
                item(
                    2,
                    Geometry::Ellipse {
                        center: [0.0, 40.0],
                        major_radius: 10.0,
                        minor_radius: 5.0,
                        angle: 0.0,
                    },
                ),
                item(
                    3,
                    Geometry::Line {
                        start: [0.0, -30.0],
                        end: [20.0, -30.0],
                    },
                ),
            ],
            ..Default::default()
        })
    }

    fn e(i: i32) -> SketchItem {
        SketchItem::Edge { geo: GeoId(i) }
    }

    #[test]
    fn an_arc_and_a_curve_apart_go_tangent() {
        let m = scene();
        assert_eq!(
            ops(&m, Relation::Tangent, &[e(0), e(1)]).unwrap(),
            vec![picked(
                ConstraintKind::Tangent,
                &[edge(GeoId(0)), edge(GeoId(1))],
                RefSlot::First
            )]
        );
        assert!(applicable(&m, &[e(0), e(1)]).contains(&Relation::Tangent));
        assert!(accepts(&m, Relation::Tangent, &[e(0)]));
    }

    #[test]
    fn an_ellipse_goes_tangent_with_anything_and_two_lines_do_not() {
        let m = scene();
        for other in [0, 1, 3] {
            assert!(
                ops(&m, Relation::Tangent, &[e(2), e(other)]).is_ok(),
                "{other}"
            );
        }
        assert!(ops(&m, Relation::Equal, &[e(2), e(2)]).is_err());
        let lines = SketchModel::new(SketchState {
            geometry: vec![
                item(
                    0,
                    Geometry::Line {
                        start: [0.0, 0.0],
                        end: [1.0, 0.0],
                    },
                ),
                item(
                    1,
                    Geometry::Line {
                        start: [0.0, 5.0],
                        end: [1.0, 9.0],
                    },
                ),
            ],
            ..Default::default()
        });
        assert!(ops(&lines, Relation::Tangent, &[e(0), e(1)]).is_err());
    }

    #[test]
    fn a_point_goes_on_any_curve_and_any_end_goes_tangent_to_any_curve() {
        let m = scene();
        let end = SketchItem::Point {
            geo: GeoId(0),
            pos: PointPos::End,
        };
        for other in [1, 2, 3] {
            assert_eq!(
                ops(&m, Relation::Coincident, &[end, e(other)]).unwrap(),
                vec![picked(
                    ConstraintKind::PointOnCurve,
                    &[at(GeoId(0), PointPos::End), edge(GeoId(other))],
                    RefSlot::First
                )]
            );
            assert!(
                ops(&m, Relation::Tangent, &[end, e(other)]).is_ok(),
                "{other}"
            );
        }
    }

    #[test]
    fn equal_curvature_takes_what_can_bend_alike_and_not_a_line_with_an_arc() {
        let m = scene();
        assert!(ops(&m, Relation::Curvature, &[e(0), e(1)]).is_ok());
        assert!(ops(&m, Relation::Curvature, &[e(3), e(1)]).is_ok());
        assert!(ops(&m, Relation::Curvature, &[e(3), e(0)]).is_err());
    }
}

#[cfg(test)]
mod curvature_tests {
    use super::*;
    use cad_protocol::sketch::{GeometryItem, PointPos, SketchState};

    fn e(i: i32) -> SketchItem {
        SketchItem::Edge { geo: GeoId(i) }
    }

    fn pt(i: i32, pos: PointPos) -> SketchItem {
        SketchItem::Point { geo: GeoId(i), pos }
    }

    #[test]
    fn equal_curvature_where_a_spline_meets_a_curve_end_to_end() {
        use cad_protocol::sketch::{Constraint, ConstraintId};
        let spline = |id, poles: Vec<[f64; 2]>| GeometryItem {
            id: GeoId(id),
            geometry: crate::spline::by_poles(&poles).unwrap(),
            construction: false,
        };
        let mut state = SketchState {
            geometry: vec![
                spline(0, vec![[0.0, 0.0], [5.0, 5.0], [10.0, 5.0], [15.0, 0.0]]),
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Line {
                        start: [15.0, 0.0],
                        end: [25.0, -10.0],
                    },
                    construction: false,
                },
                GeometryItem {
                    id: GeoId(2),
                    geometry: Geometry::Line {
                        start: [30.0, 0.0],
                        end: [40.0, 0.0],
                    },
                    construction: false,
                },
            ],
            ..Default::default()
        };
        state.constraints.push(Constraint {
            id: ConstraintId(0),
            kind: ConstraintKind::Tangent,
            first: GeoRef {
                geo: GeoId(0),
                pos: PointPos::End,
            },
            second: Some(GeoRef {
                geo: GeoId(1),
                pos: PointPos::Start,
            }),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
        let m = SketchModel::new(state);
        assert!(applicable(&m, &[e(0), e(1)]).contains(&Relation::Curvature));
        assert!(
            !applicable(&m, &[e(0), e(1)]).contains(&Relation::Tangent),
            "already tangent"
        );
        let made = ops(&m, Relation::Curvature, &[e(1), e(0)]).unwrap();
        assert!(
            matches!(made[0], SketchOp::DeleteConstraint { constraint } if constraint == ConstraintId(0)),
            "in the tangent's place: {made:?}"
        );
        assert!(
            matches!(made[1], SketchOp::ShowControlPoints { geo } if geo == GeoId(0)),
            "the spline's weights held"
        );
        assert!(
            matches!(
                &made[2],
                SketchOp::AddConstraint { kind: ConstraintKind::Curvature, first, second, .. }
                    if first.geo == GeoId(0) && first.pos == PointPos::End
                        && second.is_some_and(|s| s.geo == GeoId(1) && s.pos == PointPos::Start)
            ),
            "the spline first: {made:?}"
        );
        // its two ends picked do the same
        assert!(ops_ok(&m, &[pt(0, PointPos::End), pt(1, PointPos::Start)]));
        // apart: by their nearest ends; never two lines
        assert!(ops(&m, Relation::Curvature, &[e(0), e(2)]).is_ok());
        assert!(ops(&m, Relation::Curvature, &[e(1), e(2)]).is_err());
        assert!(applicable(&m, &[e(0), e(2)]).contains(&Relation::Curvature));
    }

    fn ops_ok(m: &SketchModel, items: &[SketchItem]) -> bool {
        ops(m, Relation::Curvature, items).is_ok()
    }

    #[test]
    fn picking_takes_what_equal_curvature_can_apply() {
        // a spline and a line closing a loop (the spline's end at the
        // line's start, its start at the line's end), and an arc on its own
        let state = SketchState {
            geometry: vec![
                GeometryItem {
                    id: GeoId(0),
                    geometry: crate::spline::by_poles(&[
                        [0.0, 0.0],
                        [5.0, 10.0],
                        [15.0, 10.0],
                        [20.0, 0.0],
                    ])
                    .unwrap(),
                    construction: false,
                },
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Line {
                        start: [20.0, 0.0],
                        end: [0.0, 0.0],
                    },
                    construction: false,
                },
                GeometryItem {
                    id: GeoId(2),
                    geometry: Geometry::Arc {
                        center: [50.0, 0.0],
                        radius: 5.0,
                        start_angle: 0.0,
                        end_angle: 1.0,
                    },
                    construction: false,
                },
            ],
            ..Default::default()
        };
        let m = SketchModel::new(state);
        let picks = |items: &[SketchItem]| accepts(&m, Relation::Curvature, items);
        // a spline's end, then the line's end it meets
        assert!(picks(&[pt(0, PointPos::End)]));
        assert!(picks(&[pt(0, PointPos::End), pt(1, PointPos::Start)]));
        // a line and an arc have no spline: refused, not waited on
        assert!(!picks(&[e(1), e(2)]));
        assert!(why_not(&m, Relation::Curvature, &[e(1), e(2)]).is_some());
        // either joint of the loop, as its ends name it
        for (a, b) in [
            (pt(0, PointPos::End), pt(1, PointPos::Start)),
            (pt(0, PointPos::Start), pt(1, PointPos::End)),
        ] {
            let made = ops(&m, Relation::Curvature, &[a, b]).unwrap();
            let Some(SketchOp::AddConstraint { first, second, .. }) = made.last() else {
                panic!("{made:?}")
            };
            let want = |i: &SketchItem| match *i {
                SketchItem::Point { geo, pos } => GeoRef { geo, pos },
                _ => unreachable!(),
            };
            assert_eq!((*first, *second), (want(&a), Some(want(&b))));
        }
    }
}

#[cfg(test)]
mod why_not_tests {
    use super::*;
    use cad_protocol::sketch::{Constraint, ConstraintId, GeometryItem, PointPos, SketchState};

    fn held(kind: ConstraintKind, first: GeoRef, second: Option<GeoRef>, id: u32) -> Constraint {
        Constraint {
            id: ConstraintId(id),
            kind,
            first,
            second,
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        }
    }

    fn edge(i: i32) -> GeoRef {
        GeoRef {
            geo: GeoId(i),
            pos: PointPos::None,
        }
    }

    /// Line0 held horizontal, Line1 and Line2 held parallel, a circle.
    fn model() -> SketchModel {
        let line = |id, start, end| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [0.0, 5.0], [10.0, 8.0]),
                line(2, [0.0, 10.0], [10.0, 13.0]),
                GeometryItem {
                    id: GeoId(3),
                    geometry: Geometry::Circle {
                        center: [30.0, 0.0],
                        radius: 5.0,
                    },
                    construction: false,
                },
            ],
            constraints: vec![
                held(ConstraintKind::Horizontal, edge(0), None, 0),
                held(ConstraintKind::Parallel, edge(2), Some(edge(1)), 1),
            ],
            ..Default::default()
        })
    }

    fn e(i: i32) -> SketchItem {
        SketchItem::Edge { geo: GeoId(i) }
    }

    #[test]
    fn a_relation_that_holds_or_is_contradicted_does_not_fit() {
        let m = model();
        assert_eq!(
            why_not(&m, Relation::Horizontal, &[e(0)]),
            Some(WhyNot::Already)
        );
        assert_eq!(
            why_not(&m, Relation::Vertical, &[e(0)]),
            Some(WhyNot::Contradicts(ConstraintKind::Horizontal))
        );
        assert_eq!(
            why_not(&m, Relation::Parallel, &[e(1), e(2)]),
            Some(WhyNot::Already),
            "either way round"
        );
        assert_eq!(
            why_not(&m, Relation::Perpendicular, &[e(1), e(2)]),
            Some(WhyNot::Contradicts(ConstraintKind::Parallel))
        );
        assert_eq!(
            why_not(&m, Relation::Concentric, &[e(0), e(1)]),
            Some(WhyNot::Needs)
        );
        // fits with more picked, or as it is
        assert_eq!(why_not(&m, Relation::Parallel, &[e(0)]), None);
        assert_eq!(why_not(&m, Relation::Horizontal, &[e(1)]), None);
        assert_eq!(
            why_not(&m, Relation::Vertical, &[]),
            None,
            "nothing selected: it waits"
        );
        // two lines, one held already: only the other gets it
        let made = fresh_ops(&m, Relation::Horizontal, &[e(0), e(1)]).unwrap();
        assert_eq!(made.len(), 1);
        assert!(!applicable(&m, &[e(0)]).contains(&Relation::Horizontal));
    }
}

/// Relations to the model's edges and vertices (picked
/// behind the sketch, or other sketches') hold some of the sketch's own.
#[cfg(test)]
mod model_tests {
    use super::*;
    use crate::model::underlay_id;
    use cad_core::ids::{ElementKind, ElementName};
    use cad_protocol::methods::feature::ElementRef;
    use cad_protocol::sketch::{GeometryItem, PointPos, SketchState, UnderlayItem};

    /// A line of the sketch's own, from (0, 0) to (10, 0); under it a
    /// model line along y = 5, a vertex at (0, 5) and an arc about
    /// (15, 0) whose end is the line's end.
    fn model() -> SketchModel {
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
        let item = |i, geometry| UnderlayItem {
            source: ElementRef {
                object: "Pad".into(),
                element: ElementName::new(ElementKind::Edge, i),
            },
            geometry,
            in_plane: true,
            crosses: false,
            space: None,
        };
        m.set_underlay(vec![
            item(
                1,
                Geometry::Line {
                    start: [0.0, 5.0],
                    end: [30.0, 5.0],
                },
            ),
            item(2, Geometry::Point { at: [0.0, 5.0] }),
            item(
                3,
                Geometry::Arc {
                    center: [15.0, 0.0],
                    radius: 5.0,
                    start_angle: std::f64::consts::PI,
                    end_angle: std::f64::consts::TAU,
                },
            ),
        ]);
        m
    }

    fn own() -> SketchItem {
        SketchItem::Edge { geo: GeoId(0) }
    }

    fn line() -> SketchItem {
        SketchItem::Edge {
            geo: underlay_id(0),
        }
    }

    fn vertex() -> SketchItem {
        SketchItem::Point {
            geo: underlay_id(1),
            pos: PointPos::Start,
        }
    }

    #[test]
    fn a_relation_holds_some_of_the_sketchs_own() {
        let m = model();
        // with the sketch's line
        assert_eq!(
            ops(&m, Relation::Collinear, &[line(), own()]).unwrap(),
            vec![picked(
                ConstraintKind::Collinear,
                &[edge(underlay_id(0)), edge(GeoId(0))],
                RefSlot::First
            )]
        );
        assert!(ops(&m, Relation::Parallel, &[own(), line()]).is_ok());
        let end = SketchItem::Point {
            geo: GeoId(0),
            pos: PointPos::End,
        };
        assert!(ops(&m, Relation::Coincident, &[vertex(), end]).is_ok());
        assert!(ops(&m, Relation::Midpoint, &[end, line()]).is_ok());
        assert!(applicable(&m, &[own(), line()]).contains(&Relation::Collinear));
        // of the model alone: nothing of the sketch's to move
        assert_eq!(
            fresh_ops(&m, Relation::Horizontal, &[line()]),
            Err(WhyNot::Theirs)
        );
        assert_eq!(why_not(&m, Relation::Fix, &[line()]), Some(WhyNot::Theirs));
        let origin = SketchItem::origin();
        assert_eq!(
            why_not(&m, Relation::Coincident, &[vertex(), origin]),
            Some(WhyNot::Theirs)
        );
        assert!(ops(&m, Relation::Coincident, &[vertex(), origin]).is_err());
        // one of the model, waiting for more: taken
        assert_eq!(why_not(&m, Relation::Collinear, &[line()]), None);
        assert!(accepts(&m, Relation::Collinear, &[line()]));
        assert!(accepts(&m, Relation::Symmetric, &[vertex(), vertex()]));
        assert!(!accepts(&m, Relation::Horizontal, &[line()]));
        assert!(!accepts(&m, Relation::Fix, &[vertex()]));
        assert!(applicable(&m, &[line()]).is_empty());
        // a line made horizontal with the model's: refused whole
        assert_eq!(
            fresh_ops(&m, Relation::Horizontal, &[own(), line()]),
            Err(WhyNot::Theirs)
        );
    }

    /// A line held vertical made collinear with the model's vertical
    /// line: its vertical goes, the model's line holds its direction now
    /// (with both, redundant, the engine would move nothing).
    #[test]
    fn a_line_related_to_the_models_by_direction_lets_its_own_go() {
        use cad_protocol::sketch::{Constraint, ConstraintId};
        let mut m = model();
        m.state.constraints.push(Constraint {
            id: ConstraintId(0),
            kind: ConstraintKind::Horizontal,
            first: edge(GeoId(0)),
            second: None,
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
        for r in [
            Relation::Collinear,
            Relation::Parallel,
            Relation::Perpendicular,
        ] {
            let ops = fresh_ops(&m, r, &[line(), own()]).unwrap();
            assert_eq!(
                ops[0],
                SketchOp::DeleteConstraint {
                    constraint: ConstraintId(0)
                },
                "{r:?}"
            );
            assert_eq!(ops.len(), 2);
        }
        // the sketch's own lines keep theirs
        assert!(
            superseded(
                &m,
                &fresh_ops(&m, Relation::Equal, &[line(), own()]).unwrap()
            )
            .is_empty()
        );
    }

    /// The model's arc ends where the sketch's line does: the line's end
    /// tangent to its edge, not by the arc's end, which the engine may number
    /// the other way round on a projected arc.
    #[test]
    fn tangent_to_the_models_arc_goes_by_its_edge() {
        let m = model();
        let arc = SketchItem::Edge {
            geo: underlay_id(2),
        };
        assert_eq!(
            ops(&m, Relation::Tangent, &[own(), arc]).unwrap(),
            vec![picked(
                ConstraintKind::Tangent,
                &[at(GeoId(0), PointPos::End), edge(underlay_id(2))],
                RefSlot::First
            )]
        );
    }
}

/// A spline's end lying on a curve that is not the
/// sketch's own, or along one that is, made tangent to it there.
#[cfg(test)]
mod lying_on_tests {
    use super::*;
    use crate::model::underlay_id;
    use cad_core::ids::{ElementKind, ElementName};
    use cad_protocol::methods::feature::ElementRef;
    use cad_protocol::sketch::{Constraint, ConstraintId, GeometryItem, SketchState, UnderlayItem};

    /// A spline of the sketch's own from (0, 0) to (20, 5), its end held
    /// to the model's vertex there (external -3). Under it the model: a
    /// spline from that vertex on; a line, an arc and an ellipse through
    /// the spline's start, along them; and a line far off.
    fn model() -> SketchModel {
        let held = |kind, first, second, id| Constraint {
            id: ConstraintId(id),
            kind,
            first,
            second: Some(second),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        let mut m = SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: crate::spline::by_poles(&[
                    [0.0, 0.0],
                    [5.0, 8.0],
                    [12.0, 9.0],
                    [20.0, 5.0],
                ])
                .unwrap(),
                construction: false,
            }],
            external: vec![GeometryItem {
                id: GeoId(-3),
                geometry: Geometry::Point { at: [20.0, 5.0] },
                construction: true,
            }],
            constraints: vec![held(
                ConstraintKind::Coincident,
                at(GeoId(0), PointPos::End),
                at(GeoId(-3), PointPos::Start),
                0,
            )],
            ..Default::default()
        });
        let item = |i, geometry| UnderlayItem {
            source: ElementRef {
                object: "Body".into(),
                element: ElementName::new(ElementKind::Edge, i),
            },
            geometry,
            in_plane: true,
            crosses: false,
            space: None,
        };
        m.set_underlay(vec![
            item(
                1,
                crate::spline::by_poles(&[[20.0, 5.0], [28.0, 2.0], [34.0, -6.0], [40.0, -10.0]])
                    .unwrap(),
            ),
            item(
                2,
                Geometry::Line {
                    start: [-10.0, -5.0],
                    end: [10.0, 5.0],
                },
            ),
            item(
                3,
                Geometry::Arc {
                    center: [0.0, -10.0],
                    radius: 10.0,
                    start_angle: 0.5,
                    end_angle: 2.5,
                },
            ),
            item(
                4,
                Geometry::Ellipse {
                    center: [0.0, -5.0],
                    major_radius: 5.0,
                    minor_radius: 3.0,
                    angle: std::f64::consts::FRAC_PI_2,
                },
            ),
            item(
                5,
                Geometry::Line {
                    start: [50.0, 50.0],
                    end: [60.0, 50.0],
                },
            ),
            // from a hair beside the vertex: a sliver of the model between
            item(
                6,
                Geometry::Line {
                    start: [20.08, 5.0],
                    end: [20.08, 30.0],
                },
            ),
        ]);
        m
    }

    fn e(geo: GeoId) -> SketchItem {
        SketchItem::Edge { geo }
    }

    const SPLINE: GeoId = GeoId(0);

    /// The spline's end held to the model's vertex at the end of the
    /// model's spline; picked with that spline (either order, or by its
    /// end), Tangent is offered and holds the direction alone, via the
    /// spline's own end, the vertex keeping the end where it is.
    #[test]
    fn a_spline_held_to_a_vertex_goes_tangent_to_the_models_spline_there() {
        let m = model();
        let theirs = underlay_id(0);
        let via = |first| {
            vec![picked(
                ConstraintKind::Tangent,
                &[edge(SPLINE), edge(theirs), at(SPLINE, PointPos::End)],
                first,
            )]
        };
        assert!(applicable(&m, &[e(theirs), e(SPLINE)]).contains(&Relation::Tangent));
        assert_eq!(
            why_not(&m, Relation::Tangent, &[e(theirs), e(SPLINE)]),
            None
        );
        assert_eq!(
            ops(&m, Relation::Tangent, &[e(theirs), e(SPLINE)]).unwrap(),
            via(RefSlot::Second)
        );
        assert_eq!(
            ops(&m, Relation::Tangent, &[e(SPLINE), e(theirs)]).unwrap(),
            via(RefSlot::First)
        );
        let end = SketchItem::Point {
            geo: SPLINE,
            pos: PointPos::End,
        };
        assert!(
            accepts(&m, Relation::Tangent, &[end]),
            "its end, to pick the curve"
        );
        assert_eq!(
            ops(&m, Relation::Tangent, &[end, e(theirs)]).unwrap(),
            vec![picked(
                ConstraintKind::Tangent,
                &[edge(SPLINE), edge(theirs), at(SPLINE, PointPos::End)],
                RefSlot::Third
            )]
        );
        // linked as the relation goes out: the model's curve projected
        let sent = crate::underlay::resolve(
            &m,
            ops(&m, Relation::Tangent, &[e(theirs), e(SPLINE)]).unwrap(),
        );
        assert!(
            matches!(&sent[0], SketchOp::AddExternal { element, .. } if *element == ElementName::new(ElementKind::Edge, 1))
        );
        assert!(matches!(
            &sent[1],
            SketchOp::AddConstraint { second: Some(r), .. }
                if r.geo == cad_protocol::sketch::pending_external(0)
        ));
    }

    /// The spline's start lies along the model's line, arc and ellipse,
    /// held by nothing: Tangent puts the start on the curve and makes it
    /// tangent there, by the start and the curve's edge.
    #[test]
    fn a_splines_end_along_a_curve_goes_on_it_tangent() {
        let m = model();
        for k in [1, 2, 3] {
            let theirs = underlay_id(k);
            assert_eq!(
                ops(&m, Relation::Tangent, &[e(theirs), e(SPLINE)]).unwrap(),
                vec![picked(
                    ConstraintKind::Tangent,
                    &[at(SPLINE, PointPos::Start), edge(theirs)],
                    RefSlot::Second
                )],
                "underlay {k}"
            );
        }
        // an ellipse alone waits for the spline
        assert!(accepts(&m, Relation::Tangent, &[e(underlay_id(3))]));
        // far from either end: by the edges, wherever they come to touch; by
        // the end picked, which goes onto it
        let far = underlay_id(4);
        assert_eq!(why_not(&m, Relation::Tangent, &[e(far), e(SPLINE)]), None);
        let start = SketchItem::Point {
            geo: SPLINE,
            pos: PointPos::Start,
        };
        assert_eq!(
            ops(&m, Relation::Tangent, &[start, e(far)]).unwrap(),
            vec![picked(
                ConstraintKind::Tangent,
                &[at(SPLINE, PointPos::Start), edge(far)],
                RefSlot::First
            )]
        );
        // of the model alone: nothing
        assert!(ops(&m, Relation::Tangent, &[e(far), e(underlay_id(1))]).is_err());
    }

    /// The vertex holding the spline's end a hair off the curve, as a
    /// sliver of the model leaves it: by the two edges wherever they come to
    /// touch; by the end picked, tangent to it where it passes nearest, the
    /// end held where it is.
    #[test]
    fn an_end_held_a_hair_off_a_curve_picked_by_the_end_goes_tangent() {
        let m = model();
        let beside = underlay_id(5);
        assert_eq!(
            why_not(&m, Relation::Tangent, &[e(beside), e(SPLINE)]),
            None
        );
        let end = SketchItem::Point {
            geo: SPLINE,
            pos: PointPos::End,
        };
        assert_eq!(
            ops(&m, Relation::Tangent, &[e(beside), end]).unwrap(),
            vec![picked(
                ConstraintKind::Tangent,
                &[edge(SPLINE), edge(beside), at(SPLINE, PointPos::End)],
                RefSlot::Second
            )]
        );
    }

    /// Held on a curve of the sketch's own by a point-on relation: the
    /// tangent takes its place (it holds the end on the curve itself).
    #[test]
    fn a_point_on_relation_gives_way_to_the_tangent() {
        let mut m = model();
        m.state.geometry.push(GeometryItem {
            id: GeoId(1),
            geometry: Geometry::Arc {
                center: [0.0, -10.0],
                radius: 10.0,
                start_angle: 0.5,
                end_angle: 2.5,
            },
            construction: false,
        });
        m.state.constraints.push(Constraint {
            id: ConstraintId(1),
            kind: ConstraintKind::PointOnCurve,
            first: at(SPLINE, PointPos::Start),
            second: Some(edge(GeoId(1))),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
        assert_eq!(
            fresh_ops(&m, Relation::Tangent, &[e(SPLINE), e(GeoId(1))]).unwrap(),
            vec![
                SketchOp::DeleteConstraint {
                    constraint: ConstraintId(1)
                },
                picked(
                    ConstraintKind::Tangent,
                    &[at(SPLINE, PointPos::Start), edge(GeoId(1))],
                    RefSlot::First
                )
            ]
        );
    }
}
