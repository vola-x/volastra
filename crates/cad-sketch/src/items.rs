//! What can be picked in a sketch, and picking it: a point (an end, a
//! centre, the origin), an edge, or a relation / dimension (whose glyphs the
//! UI lays out itself and hit-tests as widgets). Points win over edges so a
//! corner is always reachable.

use crate::geometry;
use crate::model::{SketchModel, underlay_index};
use cad_protocol::sketch::{ConstraintId, GeoId, Geometry, Point2, PointPos};
use cad_tools::{EdgeKind, Element, Picks};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SketchItem {
    /// A curve (line, circle, arc).
    Edge { geo: GeoId },
    /// A named point; the origin is `H_AXIS` / `Start`.
    Point { geo: GeoId, pos: PointPos },
    /// A relation or a dimension.
    Constraint { id: ConstraintId },
}

impl SketchItem {
    pub fn origin() -> Self {
        SketchItem::Point {
            geo: GeoId::H_AXIS,
            pos: PointPos::Start,
        }
    }

    pub fn geo(&self) -> Option<GeoId> {
        match self {
            SketchItem::Edge { geo } | SketchItem::Point { geo, .. } => Some(*geo),
            SketchItem::Constraint { .. } => None,
        }
    }
}

/// The points worth picking: ends and centres, not a line's midpoint (that
/// is a snap target, not an entity of its own), plus the origin.
pub fn pickable_points(model: &SketchModel) -> Vec<(GeoId, PointPos, Point2)> {
    let mut out = Vec::new();
    let legs = model.control_legs();
    for item in &model.state.geometry {
        // a curve hidden, and its control points: not there to pick; nor a
        // text's curves (a text is taken whole)
        if model.is_hidden(item.id) || model.is_untaken(item.id) {
            continue;
        }
        // A leg of a control polygon is picked as a line, never by its
        // ends: each end lies on a control point, which is what a click
        // there means. Of two points in one place the first in the sketch
        // is picked, and a leg made before the control point at its end
        // (Insert Control Point adds its points after the legs) took the
        // click, which Delete then refused as no control point.
        if legs.contains_key(&item.id) {
            continue;
        }
        // A curve's control point picks by its centre; a knot point not
        // at all (the curve's end is there).
        if model.is_internal(item.id) {
            if model.is_control_point(item.id)
                && let Some(p) = geometry::point_of(&item.geometry, PointPos::Mid)
            {
                out.push((item.id, PointPos::Mid, p));
            }
            continue;
        }
        let positions: &[PointPos] = match item.geometry {
            Geometry::Line { .. } | Geometry::Arc { .. } | Geometry::BSpline { .. } => {
                &[PointPos::Start, PointPos::End]
            }
            Geometry::Point { .. } => &[PointPos::Start],
            Geometry::Circle { .. } | Geometry::Ellipse { .. } => &[PointPos::Mid],
            Geometry::EllipticalArc { .. } => &[PointPos::Start, PointPos::End, PointPos::Mid],
        };
        for pos in positions {
            if let Some(p) = geometry::point_of(&item.geometry, *pos) {
                out.push((item.id, *pos, p));
            }
        }
        if matches!(item.geometry, Geometry::Arc { .. })
            && let Some(p) = geometry::point_of(&item.geometry, PointPos::Mid)
        {
            out.push((item.id, PointPos::Mid, p));
        }
    }
    // Last, so geometry sitting on the origin is picked rather than it.
    out.push((GeoId::H_AXIS, PointPos::Start, [0.0, 0.0]));
    out
}

/// How near the pointer must be, in sketch units, for a point and for a curve to be picked: a
/// point within its reach is picked over a curve beside it (Settings › Sketch's Point pick
/// distance). One distance is both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub point: f64,
    pub edge: f64,
}

impl From<f64> for Reach {
    fn from(tolerance: f64) -> Self {
        Reach {
            point: tolerance,
            edge: tolerance,
        }
    }
}

/// The item under the cursor within `reach` (sketch units).
pub fn hit(model: &SketchModel, p: Point2, reach: impl Into<Reach>) -> Option<SketchItem> {
    let r = reach.into();
    own_point(model, p, r.point)
        .or_else(|| own_edge(model, p, r.edge))
        .map(|(item, _)| item)
}

/// The item under the cursor within `tolerance`, of the sketch or of what
/// lies under it ([`SketchModel::underlay`]: the model, other sketches),
/// as far as `takes` admits each underlay element (by index): the nearest
/// point, else the nearest curve, the sketch's own where they are as near
/// (one on top of the other). The model's point gives way to the sketch's
/// own curve where that is nearer and the point is more than half the
/// reach away: a line drawn past the model's corner picks where it is
/// clicked, the corner where the pointer is on it. An underlay element the
/// sketch links already is its external
/// ([`SketchModel::linked_external`]), so a relation to it is seen to hold
/// and nothing is linked twice.
pub fn hit_with(
    model: &SketchModel,
    p: Point2,
    reach: impl Into<Reach>,
    takes: impl Fn(usize) -> bool,
) -> Option<SketchItem> {
    let r = reach.into();
    // as near: within a hair, so a curve drawn on the model's is the
    // sketch's, and one beside it the nearer
    let (hair, point_hair) = (r.edge * 1e-3, r.point * 1e-3);
    let nearer =
        |own: Option<(SketchItem, f64)>, other: Option<(SketchItem, f64)>| match (own, other) {
            (Some((a, da)), Some((b, db))) => Some(if db < da - hair { b } else { a }),
            (a, b) => a.or(b).map(|(item, _)| item),
        };
    let own = own_point(model, p, r.point);
    let theirs = underlay_point(model, p, r.point, &takes);
    let edge = || {
        nearer(
            own_edge(model, p, r.edge),
            underlay_edge(model, p, r.edge, &takes),
        )
    };
    match (own, theirs) {
        (Some((a, da)), Some((_, db))) if db >= da - point_hair => Some(a),
        (Some((a, _)), None) => Some(a),
        (_, Some((b, db))) => match own_edge(model, p, r.edge) {
            Some((_, de)) if de < db && db > r.point * 0.5 => edge(),
            _ => Some(b),
        },
        (None, None) => edge(),
    }
}

/// What [`hit_with`] takes of the underlay alone.
pub fn underlay_hit(
    model: &SketchModel,
    p: Point2,
    reach: impl Into<Reach>,
    takes: impl Fn(usize) -> bool,
) -> Option<SketchItem> {
    let r = reach.into();
    underlay_point(model, p, r.point, &takes)
        .or_else(|| underlay_edge(model, p, r.edge, &takes))
        .map(|(item, _)| item)
}

/// The underlay curve nearest within `tolerance` that `takes` admits, as
/// [`hit_with`] names it, its ends and centre no nearer: for a tool that
/// takes curves only (Mirror's line, Offset's edges), which a click by a
/// curve's end still picks.
pub fn underlay_curve(
    model: &SketchModel,
    p: Point2,
    tolerance: f64,
    takes: impl Fn(usize) -> bool,
) -> Option<GeoId> {
    match underlay_edge(model, p, tolerance, &takes)?.0 {
        SketchItem::Edge { geo } => Some(geo),
        _ => None,
    }
}

/// What the host knows of the underlay that a box's picker asks
/// ([`take_with`]): by index, whether an element is under the pointer
/// now (in the plane, or where the view draws it); by id (an underlay
/// element's, or an external's), whether it is another sketch's rather
/// than the model's, and one of its construction curves.
pub struct Underlay<'a> {
    pub reaches: &'a dyn Fn(usize) -> bool,
    pub theirs: &'a dyn Fn(GeoId) -> bool,
    pub construction: &'a dyn Fn(GeoId) -> bool,
}

/// What `item` is, as a set of the tool contracts asks it
/// (`cad_tools::Element`): the sketch's own curve or point; the
/// origin (a point) or an axis; another sketch's curve or point; the
/// model's edge or vertex. The model's and other sketches' are seen
/// projected into the plane, where a circle at an angle is an ellipse: a
/// projection with a centre is round. A relation or dimension is none.
pub fn element_of(model: &SketchModel, item: SketchItem, under: &Underlay<'_>) -> Option<Element> {
    let (geo, edge) = match item {
        SketchItem::Edge { geo } => (geo, true),
        SketchItem::Point { geo, .. } => (geo, false),
        SketchItem::Constraint { .. } => return None,
    };
    if geo.is_axis() {
        return Some(if edge { Element::Axis } else { Element::Point });
    }
    let g = model.geometry(geo)?;
    let point = !edge || matches!(g.geometry, Geometry::Point { .. });
    if geo.0 >= 0 {
        return Some(if point {
            Element::sketch_point(g.construction, true)
        } else {
            Element::sketch_curve(own_shape(&g.geometry), g.construction, true)
        });
    }
    let theirs = (under.theirs)(geo);
    let construction = theirs && (under.construction)(geo);
    Some(match (theirs, point) {
        (true, true) => Element::sketch_point(construction, false),
        (true, false) => Element::sketch_curve(seen_shape(&g.geometry), construction, false),
        (false, true) => Element::Vertex,
        (false, false) => Element::Edge(Some(seen_shape(&g.geometry))),
    })
}

/// The shape of one of the sketch's own curves: a line, a circle or an
/// arc, another.
fn own_shape(g: &Geometry) -> EdgeKind {
    match g {
        Geometry::Line { .. } => EdgeKind::Straight,
        Geometry::Circle { .. } | Geometry::Arc { .. } => EdgeKind::Circular,
        _ => EdgeKind::Other,
    }
}

/// The shape of the model's or another sketch's curve as the sketch sees
/// it, projected: one with a centre is round (a circle at an angle
/// projects to an ellipse).
fn seen_shape(g: &Geometry) -> EdgeKind {
    match g {
        Geometry::Line { .. } => EdgeKind::Straight,
        Geometry::Circle { .. }
        | Geometry::Arc { .. }
        | Geometry::Ellipse { .. }
        | Geometry::EllipticalArc { .. } => EdgeKind::Circular,
        _ => EdgeKind::Other,
    }
}

/// What a click at `p` puts in a tool's box whose set is `picks`: the one
/// picker every box's clicks go through (a box names a set, and every box
/// lights and takes alike). Of the sketch's own points and
/// curves, the origin and the axes, and of the underlay as far as `under`
/// reaches (other sketches' and the model's), those the set takes and
/// `rule` admits (the tool's own rule), as [`hit_with`] chooses among them:
/// the nearest point, else the nearest curve, the sketch's own where as
/// near. An underlay element the sketch links already is its external.
pub fn take_with(
    model: &SketchModel,
    p: Point2,
    reach: impl Into<Reach>,
    picks: Picks,
    under: &Underlay<'_>,
    rule: impl Fn(SketchItem) -> bool,
) -> Option<SketchItem> {
    let r = reach.into();
    let takes = |item: SketchItem| {
        element_of(model, item, under).is_some_and(|e| picks.check(&e).is_ok()) && rule(item)
    };
    let own = pickable_points(model)
        .into_iter()
        .map(|(geo, pos, q)| (SketchItem::Point { geo, pos }, geometry::distance(p, q)))
        .filter(|(item, d)| *d <= r.point && takes(*item))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let own_edge = model
        .state
        .geometry
        .iter()
        .filter(|g| !model.is_internal(g.id) && !matches!(g.geometry, Geometry::Point { .. }))
        .map(|g| (g.id, geometry::distance_to_curve(p, &g.geometry)))
        // the axes run through the origin, as long as the view is wide
        .chain([(GeoId::H_AXIS, p[1].abs()), (GeoId::V_AXIS, p[0].abs())])
        .map(|(geo, d)| (SketchItem::Edge { geo }, d))
        .filter(|(item, d)| *d <= r.edge && takes(*item))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    // an underlay element's kind is the same at each of its points
    let point_of = |k: usize| SketchItem::Point {
        geo: crate::model::underlay_id(k),
        pos: PointPos::Start,
    };
    let edge_of = |k: usize| SketchItem::Edge {
        geo: crate::model::underlay_id(k),
    };
    let theirs = underlay_point(model, p, r.point, &|k| {
        (under.reaches)(k) && takes(point_of(k))
    })
    .filter(|(item, _)| rule(*item));
    let their_edge = || {
        underlay_edge(model, p, r.edge, &|k| {
            (under.reaches)(k) && takes(edge_of(k))
        })
        .filter(|(item, _)| rule(*item))
    };
    let (hair, point_hair) = (r.edge * 1e-3, r.point * 1e-3);
    let edge = || match (own_edge, their_edge()) {
        (Some((a, da)), Some((b, db))) => Some(if db < da - hair { b } else { a }),
        (a, b) => a.or(b).map(|(item, _)| item),
    };
    match (own, theirs) {
        (Some((a, da)), Some((_, db))) if db >= da - point_hair => Some(a),
        (Some((a, _)), None) => Some(a),
        (_, Some((b, db))) => match own_edge {
            Some((_, de)) if de < db && db > r.point * 0.5 => edge(),
            _ => Some(b),
        },
        (None, None) => edge(),
    }
}

fn own_point(model: &SketchModel, p: Point2, tolerance: f64) -> Option<(SketchItem, f64)> {
    pickable_points(model)
        .into_iter()
        .map(|(geo, pos, q)| (geo, pos, geometry::distance(p, q)))
        .filter(|(_, _, d)| *d <= tolerance)
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(geo, pos, d)| (SketchItem::Point { geo, pos }, d))
}

fn own_edge(model: &SketchModel, p: Point2, tolerance: f64) -> Option<(SketchItem, f64)> {
    model
        .state
        .geometry
        .iter()
        .filter(|g| !model.is_internal(g.id) && !model.is_hidden(g.id))
        .map(|g| (g.id, geometry::distance_to_curve(p, &g.geometry)))
        .filter(|(_, d)| *d <= tolerance)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(geo, d)| (SketchItem::Edge { geo }, d))
}

/// The nearest underlay point `takes` admits: a vertex rather than a
/// line's end in the same place (the model's corner, not one of its
/// edges' ends). Nothing is gathered first: it runs on every pointer move,
/// over a big part's every edge.
fn underlay_point(
    model: &SketchModel,
    p: Point2,
    tolerance: f64,
    takes: &impl Fn(usize) -> bool,
) -> Option<(SketchItem, f64)> {
    // (element, its point, where, a vertex, how far)
    let mut best: Option<(GeoId, PointPos, Point2, bool, f64)> = None;
    for (k, g) in model.underlay_geometry().iter().enumerate() {
        if !takes(k) || !model.in_reach(g.id) {
            continue;
        }
        // a line seen end-on comes as a point, but is a curve: a vertex
        // there is taken before it
        let vertex = model
            .underlay()
            .get(k)
            .is_some_and(|u| !crate::model::underlay_curve(u));
        for pos in crate::model::underlay_pickable(&g.geometry) {
            let Some(q) = geometry::point_of(&g.geometry, *pos) else {
                continue;
            };
            let d = geometry::distance(p, q);
            if d > tolerance {
                continue;
            }
            let better = match best {
                None => true,
                // in the same place, the vertex
                Some((.., at, was_vertex, _)) if geometry::distance(at, q) < 1e-6 => {
                    vertex && !was_vertex
                }
                Some((.., bd)) => d < bd,
            };
            // a seam looked for only where it would be picked: it runs
            // through the whole underlay
            if better && !(vertex && seam(model, k, q)) {
                best = Some((g.id, *pos, q, vertex, d));
            }
        }
    }
    let (geo, pos, q, _, d) = best?;
    Some((linked(model, geo, Some((pos, q))), d))
}

/// Whether underlay vertex `index`, at `q`, is only where a full circle
/// closes on itself (the engine's circle has a vertex there, a user
/// sees none): on a circle of the same object, ending no other curve there.
/// Nobody means it, and picked over the circle through it, it took the
/// click meant for a circle drawn on the model's. The
/// engine leaves these out of a part sketch's underlay (the kernel's
/// `_seams`); a drawing view's projection, which a drawing's sketch takes
/// as its underlay, keeps them.
fn seam(model: &SketchModel, index: usize, q: Point2) -> bool {
    let near = |a: Point2| geometry::distance(a, q) < 1e-6;
    let Some(object) = model.underlay().get(index).map(|u| &u.source.object) else {
        return false;
    };
    let mut on_circle = false;
    for (u, g) in model.underlay().iter().zip(model.underlay_geometry()) {
        match &g.geometry {
            Geometry::Circle { center, radius } => {
                on_circle |= u.source.object == *object
                    && (geometry::distance(*center, q) - radius).abs() < 1e-6;
            }
            Geometry::Point { .. } | Geometry::Ellipse { .. } => {}
            g if [PointPos::Start, PointPos::End]
                .into_iter()
                .any(|pos| geometry::point_of(g, pos).is_some_and(near)) =>
            {
                return false;
            }
            _ => {}
        }
    }
    on_circle
}

fn underlay_edge(
    model: &SketchModel,
    p: Point2,
    tolerance: f64,
    takes: &impl Fn(usize) -> bool,
) -> Option<(SketchItem, f64)> {
    model
        .underlay_geometry()
        .iter()
        .enumerate()
        .filter(|(k, g)| {
            takes(*k) && model.in_reach(g.id) && !matches!(g.geometry, Geometry::Point { .. })
        })
        .filter_map(|(_, g)| {
            geometry::distance_within(p, &g.geometry, tolerance).map(|d| (g.id, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(geo, d)| (linked(model, geo, None), d))
}

/// `item` again, where it is of the underlay and the sketch links that
/// element now: its external (a pick kept across the step that linked
/// it).
pub fn as_linked(model: &SketchModel, item: SketchItem) -> SketchItem {
    match item {
        SketchItem::Edge { geo } if underlay_index(geo).is_some() => linked(model, geo, None),
        SketchItem::Point { geo, pos } if underlay_index(geo).is_some() => {
            match model.point(geo, pos) {
                Some(q) => linked(model, geo, Some((pos, q))),
                None => item,
            }
        }
        _ => item,
    }
}

/// Underlay element `geo` picked (a point of it at `at`, else the whole):
/// the sketch's external of it where there is one, its point the one in
/// that place (the engine may run a line the other way).
fn linked(model: &SketchModel, geo: GeoId, at: Option<(PointPos, Point2)>) -> SketchItem {
    let external = underlay_index(geo).and_then(|k| model.linked_external(k));
    match (external, at) {
        (None, Some((pos, _))) => SketchItem::Point { geo, pos },
        (None, None) => SketchItem::Edge { geo },
        (Some(ext), None) => SketchItem::Edge { geo: ext },
        (Some(ext), Some((pos, q))) => {
            let nearest = [PointPos::Start, PointPos::End, PointPos::Mid]
                .into_iter()
                .filter_map(|pos| Some((pos, geometry::distance(model.point(ext, pos)?, q))))
                .filter(|(_, d)| *d < 1e-6)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            match nearest {
                Some((pos, _)) => SketchItem::Point { geo: ext, pos },
                None => SketchItem::Point { geo, pos },
            }
        }
    }
}

/// Box selection. `window` keeps what lies entirely inside the polygon
/// (drag left to right), otherwise anything touching it (right to left).
/// The points a click picks (ends, centres) that lie inside are taken too
/// (a box round a corner took nothing), except where a
/// curve taken has a point in that place: the curve stands for its ends
/// (a box round two lines still makes them Equal), and for the other
/// curve's end at its corner. The origin is never boxed: it is no point
/// of the sketch's own.
pub fn in_box(model: &SketchModel, poly: &[Point2], window: bool) -> Vec<SketchItem> {
    let inside = |p: Point2| geometry::point_in_polygon(p, poly);
    let crosses = |a: Point2, b: Point2| {
        (0..poly.len())
            .any(|i| geometry::segments_intersect(a, b, poly[i], poly[(i + 1) % poly.len()]))
    };
    let mut out = Vec::new();
    let mut taken_curves = std::collections::HashSet::new();
    for item in model
        .state
        .geometry
        .iter()
        // an absorbed round is not there to take: it goes with its offset
        .filter(|g| !model.is_hidden(g.id) && !model.is_absorbed(g.id))
    {
        let samples = samples(&item.geometry);
        let taken = if window {
            samples.iter().all(|p| inside(*p))
        } else {
            samples.iter().any(|p| inside(*p)) || samples.windows(2).any(|w| crosses(w[0], w[1]))
        };
        if taken {
            out.push(SketchItem::Edge { geo: item.id });
            taken_curves.insert(item.id);
        }
    }
    let points = pickable_points(model);
    let covered: Vec<Point2> = points
        .iter()
        .filter(|(geo, ..)| taken_curves.contains(geo))
        .map(|(.., p)| *p)
        .collect();
    for (geo, pos, p) in points {
        if !geo.is_axis()
            && !taken_curves.contains(&geo)
            && inside(p)
            && !covered.iter().any(|q| geometry::distance(*q, p) < 1e-9)
        {
            out.push(SketchItem::Point { geo, pos });
        }
    }
    out
}

/// Points along a curve, enough to box-test it.
fn samples(g: &Geometry) -> Vec<Point2> {
    match g {
        Geometry::Point { at } => vec![*at],
        Geometry::Line { start, end } => vec![*start, *end],
        Geometry::Circle { center, radius } => (0..=32)
            .map(|i| {
                let a = i as f64 / 32.0 * std::f64::consts::TAU;
                [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
            })
            .collect(),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let mut span = end_angle - start_angle;
            if span <= 0.0 {
                span += std::f64::consts::TAU;
            }
            (0..=24)
                .map(|i| {
                    let a = start_angle + span * i as f64 / 24.0;
                    [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
                })
                .collect()
        }
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => crate::ellipse::points(g, 0.2),
        Geometry::BSpline { .. } => crate::spline::points(g),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{GeometryItem, SketchState};

    fn model() -> SketchModel {
        let line = |id, start, end| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [10.0, 0.0], [10.0, 10.0]),
            ],
            ..Default::default()
        })
    }

    #[test]
    fn points_win_over_edges() {
        let m = model();
        assert_eq!(
            hit(&m, [9.9, 0.1], 0.5),
            Some(SketchItem::Point {
                geo: GeoId(0),
                pos: PointPos::End
            })
        );
        assert_eq!(
            hit(&m, [5.0, 0.2], 0.5),
            Some(SketchItem::Edge { geo: GeoId(0) })
        );
        assert_eq!(
            hit(&m, [0.1, 0.1], 0.5),
            Some(SketchItem::Point {
                geo: GeoId(0),
                pos: PointPos::Start
            }),
            "geometry on the origin wins over it"
        );
        let empty = SketchModel::default();
        assert_eq!(hit(&empty, [0.1, 0.1], 0.5), Some(SketchItem::origin()));
        assert_eq!(hit(&m, [5.0, 5.0], 0.5), None);
    }

    /// The model under the sketch, where asked for: the
    /// nearest point, a vertex rather than an edge's end there, before a
    /// curve; the sketch's own where it is as near; a linked element as
    /// its external.
    #[test]
    fn the_model_picks_where_asked_points_first_the_sketchs_own_when_as_near() {
        use crate::model::underlay_id;
        use cad_core::ids::{ElementKind, ElementName};
        use cad_protocol::methods::feature::ElementRef;
        use cad_protocol::sketch::{ExternalLink, UnderlayItem};
        let mut m = model();
        let item = |kind, i, geometry| UnderlayItem {
            source: ElementRef {
                object: "Pad".into(),
                element: ElementName::new(kind, i),
            },
            geometry,
            in_plane: true,
            crosses: false,
            space: None,
        };
        m.set_underlay(vec![
            // a model edge along the sketch's first line, and one beside it
            item(
                ElementKind::Edge,
                1,
                Geometry::Line {
                    start: [0.0, 0.0],
                    end: [10.0, 0.0],
                },
            ),
            item(
                ElementKind::Edge,
                2,
                Geometry::Line {
                    start: [20.0, 0.0],
                    end: [20.0, 10.0],
                },
            ),
            item(ElementKind::Vertex, 3, Geometry::Point { at: [20.0, 0.0] }),
        ]);
        let all = |_: usize| true;
        let none = |_: usize| false;
        // on top of the sketch's own: the sketch's
        assert_eq!(
            hit_with(&m, [5.0, 0.1], 0.5, all),
            Some(SketchItem::Edge { geo: GeoId(0) })
        );
        // the model's corner: its vertex, not its edge's end
        assert_eq!(
            hit_with(&m, [20.1, 0.1], 0.5, all),
            Some(SketchItem::Point {
                geo: underlay_id(2),
                pos: PointPos::Start
            })
        );
        assert_eq!(
            hit_with(&m, [20.1, 5.0], 0.5, all),
            Some(SketchItem::Edge {
                geo: underlay_id(1)
            })
        );
        // nearer than the sketch's line beside it
        assert_eq!(
            hit_with(&m, [10.4, 4.0], 0.5, all),
            Some(SketchItem::Edge { geo: GeoId(1) }),
            "the sketch's line, the model's farther"
        );
        assert_eq!(hit_with(&m, [20.1, 5.0], 0.5, none), None);
        assert_eq!(hit(&m, [20.1, 5.0], 0.5), None, "hit is the sketch's");
        assert_eq!(
            underlay_hit(&m, [5.0, 0.1], 0.5, all),
            Some(SketchItem::Edge {
                geo: underlay_id(0)
            }),
            "the underlay alone"
        );
        // linked already (a relation to it): its external, the point the
        // one in that place
        m.state.external = vec![
            cad_protocol::sketch::GeometryItem {
                id: GeoId(-3),
                geometry: Geometry::Line {
                    start: [20.0, 10.0],
                    end: [20.0, 0.0],
                },
                construction: true,
            },
            cad_protocol::sketch::GeometryItem {
                id: GeoId(-4),
                geometry: Geometry::Point { at: [20.0, 0.0] },
                construction: true,
            },
        ];
        m.state.external_links = vec![
            ExternalLink {
                object: "Pad".into(),
                element: ElementName::new(ElementKind::Edge, 2),
                mode: Default::default(),
                missing: false,
            },
            ExternalLink {
                object: "Pad".into(),
                element: ElementName::new(ElementKind::Vertex, 3),
                mode: Default::default(),
                missing: false,
            },
        ];
        assert_eq!(
            hit_with(&m, [20.1, 5.0], 0.5, all),
            Some(SketchItem::Edge { geo: GeoId(-3) })
        );
        assert_eq!(
            hit_with(&m, [20.1, 0.1], 0.5, all),
            Some(SketchItem::Point {
                geo: GeoId(-4),
                pos: PointPos::Start
            })
        );
    }

    /// The sketch's own line under the pointer, not the
    /// model's corner beside it; the corner where the pointer is on it.
    #[test]
    fn the_sketchs_line_under_the_pointer_beats_the_models_corner_beside_it() {
        use crate::model::underlay_id;
        use cad_core::ids::{ElementKind, ElementName};
        use cad_protocol::methods::feature::ElementRef;
        use cad_protocol::sketch::UnderlayItem;
        let mut m = model();
        m.set_underlay(vec![
            UnderlayItem {
                source: ElementRef {
                    object: "Pad".into(),
                    element: ElementName::new(ElementKind::Vertex, 1),
                },
                geometry: Geometry::Point { at: [5.0, 0.4] },
                in_plane: true,
                crosses: false,
                space: None,
            },
            UnderlayItem {
                source: ElementRef {
                    object: "Pad".into(),
                    element: ElementName::new(ElementKind::Edge, 1),
                },
                geometry: Geometry::Line {
                    start: [5.0, 0.4],
                    end: [5.0, 5.0],
                },
                in_plane: true,
                crosses: false,
                space: None,
            },
        ]);
        let all = |_: usize| true;
        let corner = Some(SketchItem::Point {
            geo: underlay_id(0),
            pos: PointPos::Start,
        });
        assert_eq!(
            hit_with(&m, [4.7, 0.0], 0.5, all),
            Some(SketchItem::Edge { geo: GeoId(0) }),
            "on the line, the corner at the reach's edge"
        );
        assert_eq!(hit_with(&m, [5.0, 0.3], 0.5, all), corner);
        assert_eq!(
            hit_with(&m, [5.0, 0.15], 0.5, all),
            corner,
            "within half the reach of the corner"
        );
    }

    /// A full circle of the model has a vertex where it closes (the
    /// engine's, not one a user sees): not picked over the circle through it;
    /// a corner on a circle, where a line ends, still is.
    #[test]
    fn a_circles_seam_vertex_is_not_picked() {
        use crate::model::underlay_id;
        use cad_core::ids::{ElementKind, ElementName};
        use cad_protocol::methods::feature::ElementRef;
        use cad_protocol::sketch::UnderlayItem;
        let mut m = SketchModel::default();
        let item = |kind, i, geometry| UnderlayItem {
            source: ElementRef {
                object: "Pad".into(),
                element: ElementName::new(kind, i),
            },
            geometry,
            in_plane: true,
            crosses: false,
            space: None,
        };
        m.set_underlay(vec![
            item(
                ElementKind::Edge,
                1,
                Geometry::Circle {
                    center: [0.0, 0.0],
                    radius: 5.0,
                },
            ),
            item(ElementKind::Vertex, 1, Geometry::Point { at: [5.0, 0.0] }),
            item(ElementKind::Vertex, 2, Geometry::Point { at: [0.0, 5.0] }),
            item(
                ElementKind::Edge,
                2,
                Geometry::Line {
                    start: [0.0, 5.0],
                    end: [0.0, 10.0],
                },
            ),
        ]);
        let all = |_: usize| true;
        assert_eq!(
            underlay_hit(&m, [5.05, 0.0], 0.5, all),
            Some(SketchItem::Edge {
                geo: underlay_id(0)
            }),
            "the circle, not its seam"
        );
        assert_eq!(
            underlay_hit(&m, [0.05, 5.0], 0.5, all),
            Some(SketchItem::Point {
                geo: underlay_id(2),
                pos: PointPos::Start
            }),
            "a line ends there"
        );
        // an arc ending there, and another sketch's point: both picked
        m.set_underlay(vec![
            item(
                ElementKind::Edge,
                1,
                Geometry::Circle {
                    center: [0.0, 0.0],
                    radius: 5.0,
                },
            ),
            item(ElementKind::Vertex, 1, Geometry::Point { at: [5.0, 0.0] }),
            item(
                ElementKind::Edge,
                2,
                Geometry::Arc {
                    center: [10.0, 0.0],
                    radius: 5.0,
                    start_angle: std::f64::consts::FRAC_PI_2,
                    end_angle: std::f64::consts::PI,
                },
            ),
            UnderlayItem {
                source: ElementRef {
                    object: "Sketch".into(),
                    element: ElementName::new(ElementKind::Vertex, 1),
                },
                geometry: Geometry::Point { at: [0.0, -5.0] },
                in_plane: true,
                crosses: false,
                space: None,
            },
        ]);
        assert_eq!(
            underlay_hit(&m, [5.05, 0.0], 0.5, all),
            Some(SketchItem::Point {
                geo: underlay_id(1),
                pos: PointPos::Start
            }),
            "an arc ends there"
        );
        assert_eq!(
            underlay_hit(&m, [0.0, -5.05], 0.5, all),
            Some(SketchItem::Point {
                geo: underlay_id(3),
                pos: PointPos::Start
            }),
            "another sketch's point on the circle"
        );
    }

    #[test]
    fn window_and_crossing_boxes() {
        let m = model();
        let r = |x0: f64, y0: f64, x1: f64, y1: f64| [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        assert_eq!(
            in_box(&m, &r(-1.0, -1.0, 11.0, 1.0), true),
            [SketchItem::Edge { geo: GeoId(0) }]
        );
        assert_eq!(
            in_box(&m, &r(4.0, -1.0, 11.0, 1.0), false).len(),
            2,
            "crossing takes both lines"
        );
    }

    /// A window round a corner takes the ends there; a
    /// curve taken stands for its own ends and the other's at its corner;
    /// the origin inside is left.
    #[test]
    fn a_window_takes_the_points_inside_it() {
        let m = model();
        let r = |x0: f64, y0: f64, x1: f64, y1: f64| [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let corner = [
            SketchItem::Point {
                geo: GeoId(0),
                pos: PointPos::End,
            },
            SketchItem::Point {
                geo: GeoId(1),
                pos: PointPos::Start,
            },
        ];
        assert_eq!(in_box(&m, &r(4.0, -1.0, 11.0, 1.0), true), corner);
        assert_eq!(
            in_box(&m, &r(-1.0, -1.0, 11.0, 1.0), true),
            [SketchItem::Edge { geo: GeoId(0) }],
            "the line taken stands for its ends and the corner, the origin left"
        );
        assert_eq!(
            in_box(&m, &r(9.0, 9.0, 11.0, 11.0), true),
            [SketchItem::Point {
                geo: GeoId(1),
                pos: PointPos::End
            }],
            "a lone end"
        );
        assert_eq!(in_box(&m, &r(4.0, 4.0, 6.0, 6.0), true), []);
    }
}
