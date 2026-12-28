//! Read-only queries over a sketch state received from the kernel.

use crate::geometry;
use crate::tracked::{Index, Tracked};
use cad_core::ids::{ElementName, ObjectName};
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, EntitySource, ExternalLink, GeoId, GeoRef, Geometry,
    GeometryItem, Point2, PointPos, SketchState, SpacePlane, SpaceShape, UnderlayItem,
};
use cad_words::sketch::model as words;
use std::collections::HashMap;

/// Ids for the model under the sketch ([`SketchModel::underlay`]) while it
/// takes part in snapping: far below any id the engine uses. They never
/// reach the engine: [`crate::underlay::resolve`] turns a relation to one
/// into a projected external and a relation to that.
const UNDERLAY_BASE: i32 = -1_000_000;

pub fn underlay_id(index: usize) -> GeoId {
    GeoId(UNDERLAY_BASE - index as i32)
}

/// Not a plane a 3D sketch's relation is read on (`GeoId::plane`), whose
/// ids lie further down still: taken for the underlay, Duplicate of a line
/// held Vertical in the Curves sent the plane as an external to link that
/// no op linked ("pending external 0 does not exist in this batch").
pub fn underlay_index(id: GeoId) -> Option<usize> {
    (id.0 <= UNDERLAY_BASE && id.as_plane().is_none()).then(|| (UNDERLAY_BASE - id.0) as usize)
}

/// What a relation holding a curve or point of the sketch on the model is
/// ([`SketchModel::holds`]): projected, On Edge on a curve and Coincident on
/// a point; where the model crosses the plane, On Intersection on a curve
/// and Pierce on a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    OnEdge,
    Coincident,
    OnIntersection,
    Pierce,
}

impl Hold {
    pub fn title(self) -> &'static str {
        match self {
            Hold::OnEdge => words::ON_EDGE.text(),
            Hold::Coincident => words::COINCIDENT.text(),
            Hold::OnIntersection => words::ON_INTERSECTION.text(),
            Hold::Pierce => words::PIERCE.text(),
        }
    }
}

/// Whether underlay item `u` is a curve, of the model or of another sketch:
/// a line seen end-on is one too, though it comes as the point it is seen
/// as, named for the line (`GeoN`, `EdgeN`), and Pierce holds
/// a point where it crosses.
pub fn underlay_curve(u: &UnderlayItem) -> bool {
    let e = u.source.element.as_str();
    !matches!(u.geometry, Geometry::Point { .. }) || e.starts_with("Geo") || e.starts_with("Edge")
}

/// The points of an underlay element worth picking: a vertex, a line's
/// ends, an arc's or a circle's centre. Not an arc's ends: the engine's
/// numbering of a projected arc's ends need not follow its drawing,
/// and the model's vertex lies there anyway.
pub fn underlay_pickable(g: &Geometry) -> &'static [PointPos] {
    match g {
        Geometry::Point { .. } => &[PointPos::Start],
        Geometry::Line { .. } => &[PointPos::Start, PointPos::End],
        Geometry::Arc { .. }
        | Geometry::Circle { .. }
        | Geometry::Ellipse { .. }
        | Geometry::EllipticalArc { .. } => &[PointPos::Mid],
        Geometry::BSpline { .. } => &[],
    }
}

/// `id` in `items`, looked for first where the engine puts it (ids
/// number the list from 0, the externals from -3 down), so the lookups a
/// selection of every curve makes do not each walk the sketch.
fn find(items: &[GeometryItem], id: GeoId, at: i32) -> Option<&GeometryItem> {
    usize::try_from(at)
        .ok()
        .and_then(|i| items.get(i))
        .filter(|g| g.id == id)
        .or_else(|| items.iter().find(|g| g.id == id))
}

/// The kind of curve a step shrank to a point, if it did: `after` has more
/// degenerate geometry than `before`. Solvers satisfy Horizontal plus
/// Vertical on one line, or a zero length, by collapsing it, and say
/// nothing (planegcs only logs). Counted rather than matched by id because
/// a delete renumbers geometry.
/// An offset's round absorbed into a corner ([`absorbed`]) has not collapsed.
pub fn collapsed(before: &SketchState, after: &SketchState) -> Option<&'static str> {
    let gone = |s: &SketchState| -> Vec<&'static str> {
        // a 3D sketch's lines where they are: seen end on, one looks a point
        if let Some(space) = &s.space {
            return space
                .geometry
                .iter()
                .filter_map(|shape| match shape {
                    SpaceShape::Line { start, end } => geometry::degenerate(&Geometry::Line {
                        start: [0.0; 2],
                        end: [
                            (end[0] - start[0]).hypot(end[1] - start[1]),
                            end[2] - start[2],
                        ],
                    }),
                    _ => None,
                })
                .collect();
        }
        s.geometry
            .iter()
            .filter(|g| !absorbed(s, g))
            .filter_map(|g| geometry::degenerate(&g.geometry))
            .collect()
    };
    let now = gone(after);
    if now.len() <= gone(before).len() {
        return None;
    }
    now.first().copied()
}

/// Whether `g` is an offset's round that its distance has used up
/// ([`Geometry::is_dot`]): the curves either side of it meet at
/// a corner, and it waits there, shown nowhere, until the distance leaves it a
/// radius again.
pub fn absorbed(state: &SketchState, g: &GeometryItem) -> bool {
    g.geometry.is_dot()
        && state
            .constraints
            .iter()
            .any(|c| c.kind == ConstraintKind::Offset && c.second.is_some_and(|s| s.geo == g.id))
}

#[derive(Debug, Default, PartialEq)]
pub struct SketchModel {
    /// With what its relations say of each curve kept until it is next
    /// written to ([`Tracked`]).
    pub state: Tracked,
    /// The model under the sketch, projected into it (`sketch.underlay`):
    /// snapped to, and picked by Project Geometry, but not part of the
    /// sketch until projected. Survives state changes ([`Self::set_state`]).
    underlay: Vec<UnderlayItem>,
    /// The same, as geometry with [`underlay_id`]s, so that what snaps to
    /// it reads it like any geometry.
    underlay_geo: Vec<GeometryItem>,
    /// What the underlay holds, by where each comes from: a link to one
    /// of them is to something shown ([`Self::snaps_to`]).
    underlay_sources: std::collections::HashSet<cad_protocol::methods::feature::ElementRef>,
    /// Snaps and picks take only what shows ([`Self::set_seen_only`]).
    seen_only: bool,
    /// Of the underlay off the plane, what is in reach now
    /// ([`Self::set_off_plane`]).
    off_plane: OffPlane,
    /// Curves hidden, each with all that is part of it
    /// ([`Self::set_hidden`]): Freeform's Curves hide one by one.
    hidden: std::collections::HashSet<GeoId>,
    /// The curves the host hid, as it gave them.
    hidden_curves: Vec<GeoId>,
    /// In a 3D sketch, the plane the view is normal to
    /// ([`Self::set_reads_on`]).
    reads_on: Option<SpacePlane>,
}

/// What of the underlay off the sketch's plane a snap or a pick takes
/// now, where only what shows is taken ([`SketchModel::set_seen_only`]):
/// such an element is drawn where it is, its projection into the plane
/// nowhere to be seen, so it is taken only where the view draws it, at
/// the point the host found it there (in a turned view a snap to a
/// projection says nothing of what it took).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OffPlane {
    /// None of it: the pointer where it meets the plane.
    #[default]
    None,
    /// Underlay element `k`: the model's edge or vertex, or another
    /// sketch's curve or point, the view draws under the pointer.
    Element(usize),
}

impl Clone for SketchModel {
    fn clone(&self) -> Self {
        Self {
            state: Tracked::new(self.state.clone()),
            underlay: self.underlay.clone(),
            underlay_geo: self.underlay_geo.clone(),
            underlay_sources: self.underlay_sources.clone(),
            seen_only: self.seen_only,
            off_plane: self.off_plane,
            hidden: self.hidden.clone(),
            hidden_curves: self.hidden_curves.clone(),
            reads_on: self.reads_on.clone(),
        }
    }
}

impl SketchModel {
    pub fn new(state: SketchState) -> Self {
        Self {
            state: state.into(),
            ..Self::default()
        }
    }

    /// What the relations say of the curves, once for a state.
    fn curves(&self) -> &Index {
        self.state.curves(|state| {
            let ellipse = |g: GeoId| {
                g.0 >= 0
                    && find(&state.geometry, g, g.0).is_some_and(|g| {
                        matches!(
                            g.geometry,
                            Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. }
                        )
                    })
            };
            let mut out = Index {
                legs: crate::control_points::legs(state),
                untaken: state
                    .entities
                    .iter()
                    .flat_map(|e| -> Vec<GeoId> {
                        match e.source {
                            EntitySource::Text { .. } => e.curves.clone(),
                            EntitySource::Template { .. } => {
                                e.points.iter().map(|p| p.geo).collect()
                            }
                        }
                    })
                    .collect(),
                ..Index::default()
            };
            let dots: std::collections::HashSet<GeoId> = state
                .geometry
                .iter()
                .filter(|g| g.id.0 >= 0 && g.geometry.is_dot())
                .map(|g| g.id)
                .collect();
            let bad: std::collections::HashSet<ConstraintId> =
                state.solve.conflicting.iter().copied().collect();
            for (at, c) in state.constraints.iter().enumerate() {
                out.relations.entry(c.id).or_insert(at);
                if c.kind == ConstraintKind::InternalAlignment {
                    let of = c.second.map(|s| s.geo);
                    match of.filter(|e| c.first.pos == PointPos::None && ellipse(*e)) {
                        Some(e) => {
                            out.axes.entry(c.first.geo).or_insert(e);
                        }
                        None => {
                            out.internal.insert(c.first.geo);
                        }
                    }
                    if c.first.pos == PointPos::Mid {
                        out.poles.insert(c.first.geo);
                    }
                } else if c.kind == ConstraintKind::Offset
                    && let Some(round) = c.second.map(|s| s.geo).filter(|g| dots.contains(g))
                {
                    out.absorbed.insert(round);
                }
                if bad.contains(&c.id) {
                    out.conflicting.extend(
                        [Some(c.first), c.second, c.third]
                            .into_iter()
                            .flatten()
                            .map(|r| r.geo),
                    );
                }
            }
            out.internal.extend(out.absorbed.iter().copied());
            out
        })
    }

    /// Which relations hold the sketch on the model, and what they hold,
    /// once for a state.
    fn locks(&self) -> &Index {
        self.state.locks(|| {
            let mut out = Index::default();
            for c in self
                .state
                .constraints
                .iter()
                .filter(|c| self.reads_as_lock(c))
            {
                out.locks.insert(c.id);
                let refs = [Some(c.first), c.second, c.third];
                let crosses = refs.into_iter().flatten().any(|r| {
                    r.geo.is_external()
                        && self.link_of(r.geo).is_some_and(|l| {
                            l.mode == cad_protocol::sketch::ExternalMode::Intersection && !l.missing
                        })
                });
                if crosses {
                    out.crossings.insert(c.id);
                }
                let lost = refs.into_iter().flatten().any(|r| {
                    r.geo.is_external()
                        && underlay_index(r.geo).is_none()
                        && self.link_of(r.geo).is_some_and(|l| l.missing)
                });
                let own = refs.into_iter().flatten().map(|r| r.geo).find(|g| g.0 >= 0);
                let Some(own) = own.filter(|_| !lost) else {
                    continue;
                };
                let own = self.axis_of(own).unwrap_or(own);
                let at = *out.first_of.entry(own).or_insert_with(|| {
                    out.holds.push((own, vec![]));
                    out.holds.len() - 1
                });
                if let Some((_, locks)) = out.holds.get_mut(at) {
                    locks.push(c.id);
                }
                out.held_by.insert(c.id, at);
            }
            out
        })
    }

    /// The relation or dimension `id`.
    pub fn constraint(&self, id: ConstraintId) -> Option<&Constraint> {
        self.state
            .constraints
            .get(*self.curves().relations.get(&id)?)
    }

    /// Whether a relation in conflict is on `geo`.
    pub fn in_conflict(&self, geo: GeoId) -> bool {
        self.curves().conflicting.contains(&geo)
    }

    pub fn set_state(&mut self, state: SketchState) {
        self.state = state.into();
        if !self.hidden_curves.is_empty() {
            let curves = std::mem::take(&mut self.hidden_curves);
            self.set_hidden(curves);
        }
    }

    /// The plane a relation added to a 3D sketch now is read on, as the view
    /// turns: Horizontal and Vertical on one plane say nothing of another's.
    pub fn set_reads_on(&mut self, plane: Option<SpacePlane>) {
        self.reads_on = plane;
    }

    /// The plane [`Self::set_reads_on`] was given.
    pub fn reads_on(&self) -> Option<&SpacePlane> {
        self.reads_on.as_ref()
    }

    /// Curves hidden from the view, as Hide hides a body (Freeform's
    /// Curves, each one by itself): not drawn, picked, boxed or snapped
    /// to, each with its control points and its control polygon (the
    /// polygon's legs stayed). The host keeps which; they hold through a
    /// new state.
    pub fn set_hidden(&mut self, curves: impl IntoIterator<Item = GeoId>) {
        self.hidden_curves = curves.into_iter().collect();
        self.hidden = crate::control_points::whole(&self.state, &self.hidden_curves);
    }

    /// Whether `geo` is hidden ([`Self::set_hidden`]), a curve or part of
    /// one.
    pub fn is_hidden(&self, geo: GeoId) -> bool {
        self.hidden.contains(&geo)
    }

    /// The curves hidden, as [`Self::set_hidden`] was given them.
    pub fn hidden_curves(&self) -> &[GeoId] {
        &self.hidden_curves
    }

    /// Whether a relation or dimension holds a curve hidden: it goes from
    /// the view with it. So does one that waits for a round absorbed into a
    /// corner ([`Self::waits`]).
    pub fn touches_hidden(&self, c: &Constraint) -> bool {
        (!self.hidden.is_empty()
            && [Some(c.first), c.second, c.third]
                .into_iter()
                .flatten()
                .any(|r| self.hidden.contains(&r.geo)))
            || self.waits(c)
    }

    /// Whether `geo` is an offset's round absorbed into a corner
    /// ([`absorbed`]).
    pub fn is_absorbed(&self, geo: GeoId) -> bool {
        self.curves().absorbed.contains(&geo)
    }

    /// Whether `c` needs the radius of a round absorbed into a corner (its
    /// size, an equal), so holds nothing until it is a round again. One that
    /// holds where the round is holds the corner meanwhile, and shows.
    pub fn waits(&self, c: &Constraint) -> bool {
        use ConstraintKind as K;
        let holds = match c.kind {
            K::Offset
            | K::PointOnCurve
            | K::Tangent
            | K::Curvature
            | K::Perpendicular
            | K::Symmetric
            | K::Concentric => true,
            K::Distance => c.second.is_some(),
            _ => false,
        };
        !holds
            && [Some(c.first), c.second, c.third]
                .into_iter()
                .flatten()
                .any(|r| r.pos == PointPos::None && self.is_absorbed(r.geo))
    }

    /// The curves that show their control points (`SketchOp::ShowControlPoints`):
    /// each with its control points' geometry (circles centred on them),
    /// in curve order.
    pub fn control_points(&self) -> Vec<(GeoId, Vec<GeoId>)> {
        let mut out: Vec<(GeoId, Vec<GeoId>)> = Vec::new();
        for c in &self.state.constraints {
            if c.kind != ConstraintKind::InternalAlignment || c.first.pos != PointPos::Mid {
                continue;
            }
            let Some(curve) = c.second.map(|s| s.geo) else {
                continue;
            };
            match out.iter_mut().find(|(g, _)| *g == curve) {
                Some((_, poles)) => poles.push(c.first.geo),
                None => out.push((curve, vec![c.first.geo])),
            }
        }
        out
    }

    /// The sketch entity `geo` is a curve, the base point or a box point of: a text or a template put down, which moves as one.
    pub fn entity_of(&self, geo: GeoId) -> Option<&cad_protocol::sketch::SketchEntity> {
        self.state.entities.iter().find(|e| e.owns(geo))
    }

    /// Whether `geo` is a part of an entity nothing is made to: a text's
    /// curve (letters take no relations, no snaps and no dimensions, their
    /// ends never drawn), or a point of a template's box that an older copy
    /// still has for a relation it holds (a template's own points and curves
    /// take them now).
    pub fn is_untaken(&self, geo: GeoId) -> bool {
        geo.0 >= 0 && self.curves().untaken.contains(&geo)
    }

    /// Geometry the engine keeps for a curve: a control point's circle, a
    /// knot point, an ellipse's focus. It draws as a handle, or not at
    /// all, never as itself. An ellipse's axes are not: they draw and pick
    /// as construction lines ([`Self::is_ellipse_axis`]).
    /// Nor is a round absorbed into a corner ([`Self::is_absorbed`]) there to
    /// draw, pick or run a chain along.
    pub fn is_internal(&self, geo: GeoId) -> bool {
        self.curves().internal.contains(&geo)
    }

    /// An ellipse's major or minor axis, held to it: a
    /// construction line to dimension and drag, which goes with its
    /// ellipse and not alone.
    pub fn is_ellipse_axis(&self, geo: GeoId) -> bool {
        self.curves().axes.contains_key(&geo)
    }

    /// Geometry that goes with a curve, internal, an ellipse's axis or a
    /// leg of a curve's control polygon: Trim, Split, Extend, the corners
    /// and Offset leave it alone, as Delete does, or it would come apart
    /// from what holds it.
    pub fn is_curve_part(&self, geo: GeoId) -> bool {
        self.is_internal(geo) || self.is_ellipse_axis(geo) || self.is_control_leg(geo)
    }

    /// Every curve of [`Self::is_curve_part`] at once, for what asks it of
    /// every curve of the sketch: one pass over the relations.
    pub fn curve_parts(&self) -> std::collections::HashSet<GeoId> {
        crate::control_points::owners(&self.state)
            .into_keys()
            .chain(
                self.state
                    .geometry
                    .iter()
                    .filter(|g| absorbed(&self.state, g))
                    .map(|g| g.id),
            )
            .collect()
    }

    /// The legs of the curves' control polygons: each a
    /// construction line held end to end, by coincident relations, to the
    /// centres of two control points of one curve next to each other, as
    /// Show Control Points makes it, so the polygon takes every relation
    /// and dimension a line does (a control polygon). By its
    /// line: its curve, and its place (between control points `k` and
    /// `k + 1`). Two passes over the relations.
    pub fn control_legs(&self) -> &HashMap<GeoId, (GeoId, usize)> {
        &self.curves().legs
    }

    /// Whether `geo` is a leg of a curve's control polygon
    /// ([`Self::control_legs`]); a construction line is asked first.
    pub fn is_control_leg(&self, geo: GeoId) -> bool {
        self.curves().legs.contains_key(&geo)
    }

    /// A coincident relation that holds a control polygon's leg to its
    /// control point: the curve's, as its control points'
    /// own are.
    fn holds_leg(&self, c: &Constraint) -> bool {
        let Some(second) = c.second.filter(|_| c.kind == ConstraintKind::Coincident) else {
            return false;
        };
        [(c.first, second), (second, c.first)]
            .into_iter()
            .any(|(a, b)| {
                b.pos == PointPos::Mid
                    && matches!(a.pos, PointPos::Start | PointPos::End)
                    && self.is_control_point(b.geo)
                    && self.is_control_leg(a.geo)
            })
    }

    /// A control point's circle (dragged by its centre).
    pub fn is_control_point(&self, geo: GeoId) -> bool {
        self.curves().poles.contains(&geo)
    }

    /// A relation the engine keeps between a curve and its control
    /// points: never drawn, never picked. The kind is asked first: whether
    /// a curve is internal reads every relation, and asked of every
    /// relation it was their square, every frame.
    pub fn is_internal_constraint(&self, c: &Constraint) -> bool {
        c.kind == ConstraintKind::InternalAlignment
            || (matches!(c.kind, ConstraintKind::Equal | ConstraintKind::Other)
                && [Some(c.first), c.second, c.third]
                    .into_iter()
                    .flatten()
                    .all(|r| self.is_internal(r.geo)))
            || self.holds_leg(c)
    }

    pub fn set_underlay(&mut self, items: Vec<UnderlayItem>) {
        self.underlay_sources = items.iter().map(|i| i.source.clone()).collect();
        self.underlay_geo = items
            .iter()
            .enumerate()
            .map(|(i, item)| GeometryItem {
                id: underlay_id(i),
                geometry: item.geometry.clone(),
                construction: true,
            })
            .collect();
        self.underlay = items;
    }

    pub fn underlay(&self) -> &[UnderlayItem] {
        &self.underlay
    }

    /// Snaps and picks take only what shows: a part's sketch, whose host
    /// leaves what is hidden out of the underlay and says what of the
    /// rest is under the pointer ([`Self::set_off_plane`]); not a
    /// drawing's, whose underlay lies in its sheet.
    pub fn set_seen_only(&mut self, on: bool) {
        self.seen_only = on;
    }

    /// What of the underlay off the plane is in reach now ([`OffPlane`]).
    pub fn set_off_plane(&mut self, reach: OffPlane) {
        self.off_plane = reach;
    }

    /// Whether a snap or a pick takes `geo` now. Anything, but where only
    /// what shows is taken ([`Self::set_seen_only`]): of the underlay,
    /// what lies in the plane, and what lies off it only where the view
    /// draws it ([`OffPlane`]); of the sketch's links to the model, none
    /// that shows nowhere: one to what is hidden or not shown, its source
    /// left out of the underlay, and a crossing, which the sketch's own
    /// copy of it or its point held there stands for. A link the model
    /// lost is drawn where it was, and is taken (nothing hidden is
    /// counted, by a drag or a tool either, nor a projection nobody
    /// sees).
    pub fn in_reach(&self, geo: GeoId) -> bool {
        // a curve hidden is nothing to snap to (`set_hidden`), nor is a
        // round absorbed into a corner: the curves that meet there are
        if self.hidden.contains(&geo) || self.is_absorbed(geo) {
            return false;
        }
        if !self.seen_only {
            return true;
        }
        if let Some(k) = underlay_index(geo) {
            // a plane, an axis or a point selected in the tree is drawn
            // nowhere in the sketch: taken only where the host gives it
            if self.underlay.get(k).is_some_and(crate::datum::added) {
                return self.off_plane == OffPlane::Element(k);
            }
            return self.underlay.get(k).is_some_and(|u| u.in_plane)
                || match self.off_plane {
                    OffPlane::None => false,
                    OffPlane::Element(i) => i == k,
                };
        }
        if !geo.is_external() {
            return true;
        }
        let Some(link) = self.link_of(geo) else {
            return true;
        };
        // a link to a plane, an axis or a point is drawn nowhere either
        link.missing
            || (link.mode != cad_protocol::sketch::ExternalMode::Intersection
                && !link.element.as_str().is_empty()
                && self
                    .underlay_sources
                    .contains(&cad_protocol::methods::feature::ElementRef {
                        object: link.object.clone(),
                        element: link.element.clone(),
                    }))
    }

    /// The underlay as geometry, with [`underlay_id`]s.
    pub fn underlay_geometry(&self) -> &[GeometryItem] {
        &self.underlay_geo
    }

    /// Whether underlay vertex `id`, at `at`, is where a curve of the same
    /// object ends: another sketch's line's end comes as its vertex too.
    pub fn underlay_end_at(&self, id: GeoId, at: Point2) -> bool {
        let Some(object) = underlay_index(id)
            .and_then(|k| self.underlay.get(k))
            .map(|u| &u.source.object)
        else {
            return false;
        };
        self.underlay
            .iter()
            .zip(&self.underlay_geo)
            .filter(|(u, g)| {
                &u.source.object == object && !matches!(g.geometry, Geometry::Point { .. })
            })
            .any(|(_, g)| {
                [PointPos::Start, PointPos::End].into_iter().any(|pos| {
                    geometry::point_of(&g.geometry, pos)
                        .is_some_and(|q| geometry::distance(q, at) < 1e-6)
                })
            })
    }

    /// Named points of the underlay: a vertex, and the ends, midpoints and
    /// centres of edges; with whether each lies in the sketch plane.
    pub fn underlay_points(&self) -> Vec<(GeoId, PointPos, Point2, bool)> {
        let mut out = Vec::new();
        for (item, g) in self.underlay.iter().zip(&self.underlay_geo) {
            let point = matches!(g.geometry, Geometry::Point { .. });
            for pos in [PointPos::Start, PointPos::End, PointPos::Mid] {
                if point && pos != PointPos::Start {
                    continue;
                }
                if let Some(p) = geometry::point_of(&g.geometry, pos) {
                    out.push((g.id, pos, p, item.in_plane));
                }
            }
        }
        out
    }

    /// The external that links underlay element `index` already, if the
    /// sketch has one: what a relation or dimension to it refers to, so it
    /// is not linked twice and what holds already is seen to. One linked
    /// from the same element, else (a drawing's sketch keeps no links) one
    /// that is the same curve; never one the model lost,
    /// which a new relation would hold to nothing.
    pub fn linked_external(&self, index: usize) -> Option<GeoId> {
        let item = self.underlay.get(index)?;
        let same = |g: &GeometryItem| geometry::same_curve(&g.geometry, &item.geometry, 1e-6);
        let alive = |g: &GeometryItem| !self.link_of(g.id).is_some_and(|l| l.missing);
        let externals = || self.state.external.iter().filter(|g| alive(g));
        externals()
            .find(|g| self.link_of(g.id).is_some_and(|l| l.projects(&item.source)) && same(g))
            .or_else(|| externals().find(|g| same(g)))
            .map(|g| g.id)
    }

    /// What external `geo` comes from, as the engine says
    /// ([`SketchState::external_links`], in id order).
    pub fn link_of(&self, geo: GeoId) -> Option<&ExternalLink> {
        usize::try_from(-3 - geo.0)
            .ok()
            .and_then(|i| self.state.external_links.get(i))
    }

    /// Whether Project Geometry has brought `source` in: the sketch has its
    /// own copy held to an external of it. A link alone (a relation or a
    /// dimension to the model) is not a copy.
    pub fn projected(&self, source: &cad_protocol::methods::feature::ElementRef) -> bool {
        let links = &self.state.external_links;
        let of_source: Vec<GeoId> = self
            .state
            .external
            .iter()
            .enumerate()
            .filter(|(i, _)| links.get(*i).is_some_and(|l| l.projects(source)))
            .map(|(_, g)| g.id)
            .collect();
        !of_source.is_empty()
            && self.state.constraints.iter().any(|c| {
                self.is_lock(c)
                    && [Some(c.first), c.second, c.third]
                        .into_iter()
                        .flatten()
                        .any(|r| of_source.contains(&r.geo))
            })
    }

    /// What Project Geometry has brought in, all of it ([`Self::projected`]
    /// asked of thousands of picks at once).
    pub fn projected_sources(&self) -> std::collections::HashSet<(ObjectName, ElementName)> {
        use cad_protocol::sketch::ExternalMode;
        let held: std::collections::HashSet<GeoId> = (self.state.constraints.iter())
            .filter(|c| self.is_lock(c))
            .flat_map(|c| [Some(c.first), c.second, c.third])
            .flatten()
            .map(|r| r.geo)
            .collect();
        (self.state.external.iter())
            .zip(&self.state.external_links)
            .filter(|(g, l)| {
                l.mode != ExternalMode::Intersection && !l.missing && held.contains(&g.id)
            })
            .map(|(_, l)| (l.object.clone(), l.element.clone()))
            .collect()
    }

    pub fn geometry(&self, id: GeoId) -> Option<&GeometryItem> {
        if let Some(i) = underlay_index(id) {
            self.underlay_geo.get(i)
        } else if id.is_external() {
            find(&self.state.external, id, -3 - id.0)
        } else {
            find(&self.state.geometry, id, id.0)
        }
    }

    pub fn point(&self, id: GeoId, pos: PointPos) -> Option<Point2> {
        if id == GeoId::H_AXIS || id == GeoId::V_AXIS {
            return (pos == PointPos::Start).then_some([0.0, 0.0]);
        }
        geometry::point_of(&self.geometry(id)?.geometry, pos)
    }

    /// All geometry, internal and external.
    pub fn all_geometry(&self) -> impl Iterator<Item = &GeometryItem> {
        self.state.geometry.iter().chain(self.state.external.iter())
    }

    /// Named points of every geometry: endpoints, midpoints, centres.
    pub fn all_points(&self) -> Vec<(GeoId, PointPos, Point2)> {
        let mut out = Vec::new();
        for item in self.all_geometry() {
            for pos in [PointPos::Start, PointPos::End, PointPos::Mid] {
                if let Some(p) = geometry::point_of(&item.geometry, pos) {
                    out.push((item.id, pos, p));
                }
            }
        }
        out.push((GeoId::H_AXIS, PointPos::Start, [0.0, 0.0]));
        out
    }

    /// Whether `c` holds projected geometry to the model: it ties sketch
    /// geometry to an external that is the same curve, by a relation
    /// Project Geometry holds its copy with (a coincident, read back as
    /// concentric for a circle's centre; an equal; a centre's distance of
    /// nothing). Such relations are the projection's, not the user's: no
    /// glyph or count of their own; all those on one copy read as one On
    /// Edge relation ([`Self::holds`]). A point of the sketch's own made coincident
    /// with the model's vertex is the user's relation (made
    /// directly): Project Geometry's copy of a vertex
    /// is construction. What an intersection holds (Intersection Curve's
    /// copy, a Pierce) is the engine's. A projected ellipse is held by its
    /// axes too (to the other sketch's, to the seam, its minor axis's end
    /// on the curve): those are the projection's while their ellipse is
    /// the same curve as an external.
    pub fn is_lock(&self, c: &Constraint) -> bool {
        self.locks().locks.contains(&c.id)
    }

    /// [`Self::is_lock`], read from the curves.
    fn reads_as_lock(&self, c: &Constraint) -> bool {
        if !matches!(
            c.kind,
            ConstraintKind::Coincident
                | ConstraintKind::Concentric
                | ConstraintKind::Equal
                | ConstraintKind::DistanceX
                | ConstraintKind::DistanceY
                | ConstraintKind::PointOnCurve
                | ConstraintKind::Parallel
        ) {
            return false;
        }
        let refs = [Some(c.first), c.second, c.third];
        let mut external = None;
        let mut own = None;
        for r in refs.into_iter().flatten() {
            if r.geo.is_external() && underlay_index(r.geo).is_none() {
                external = Some(r.geo);
            } else if r.geo.0 >= 0 {
                own = Some(r.geo);
            }
        }
        let (Some(e), Some(g)) = (external, own) else {
            return false;
        };
        // A lost link reads as a crossing whatever it was (its link is
        // gone, the engine cannot say): judged as a projection, a point of
        // the user's held to it stays the user's relation.
        let crossing = self.link_of(e).is_some_and(|l| {
            l.mode == cad_protocol::sketch::ExternalMode::Intersection && !l.missing
        });
        if let Some(ellipse) = self.axis_of(g) {
            return self.projects(ellipse);
        }
        // an ellipse's copy faces the way the model's does: no tool makes a
        // Parallel of two ellipses
        if c.kind == ConstraintKind::Parallel {
            let ellipse = |id| {
                self.geometry(id).is_some_and(|g| {
                    matches!(
                        g.geometry,
                        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. }
                    )
                })
            };
            return ellipse(g) && ellipse(e);
        }
        // a copy whose ends were dragged along its edge is
        // still the edge's copy: held on it, a stretch of it
        if c.kind == ConstraintKind::PointOnCurve {
            return self.held_on_carrier(g, e);
        }
        if let (Some(eg), Some(gg)) = (self.geometry(e), self.geometry(g))
            && !geometry::same_curve(&eg.geometry, &gg.geometry, 1e-6)
            && self.held_on_carrier(g, e)
        {
            return true;
        }
        match (self.geometry(e), self.geometry(g)) {
            (Some(e), Some(g)) => {
                (crossing || g.construction || !matches!(g.geometry, Geometry::Point { .. }))
                    && geometry::same_curve(&e.geometry, &g.geometry, 1e-6)
            }
            _ => false,
        }
    }

    /// Whether own curve `g` is a stretch of external `e` and held on it
    /// (a projected copy whose ends were dragged along its
    /// edge): a line on its line, held there by both ends (on its end or on
    /// it); an arc on its circle, held by its centre on its centre.
    fn held_on_carrier(&self, g: GeoId, e: GeoId) -> bool {
        let (Some(eg), Some(gg)) = (self.geometry(e), self.geometry(g)) else {
            return false;
        };
        let tol = 1e-6;
        let between = |c: &Constraint, a: GeoRef, b: GeoRef| {
            c.third.is_none()
                && ((c.first == a && c.second == Some(b)) || (c.first == b && c.second == Some(a)))
        };
        match (&eg.geometry, &gg.geometry) {
            (Geometry::Line { start, end }, Geometry::Line { start: a, end: b }) => {
                let d = geometry::sub(*end, *start);
                let n = geometry::length(d);
                let off = |p: Point2| {
                    let q = geometry::sub(p, *start);
                    (q[0] * d[1] - q[1] * d[0]).abs() / n.max(1e-300)
                };
                if n < tol || off(*a) > tol || off(*b) > tol {
                    return false;
                }
                [PointPos::Start, PointPos::End].into_iter().all(|pos| {
                    let me = GeoRef { geo: g, pos };
                    self.state.constraints.iter().any(|c| {
                        (c.kind == ConstraintKind::PointOnCurve
                            && between(
                                c,
                                me,
                                GeoRef {
                                    geo: e,
                                    pos: PointPos::None,
                                },
                            ))
                            || (c.kind == ConstraintKind::Coincident
                                && [PointPos::Start, PointPos::End]
                                    .into_iter()
                                    .any(|p| between(c, me, GeoRef { geo: e, pos: p })))
                    })
                })
            }
            (
                Geometry::Arc {
                    center: c0,
                    radius: r0,
                    ..
                },
                Geometry::Arc {
                    center: c1,
                    radius: r1,
                    ..
                },
            ) => {
                geometry::distance(*c0, *c1) <= tol
                    && (r0 - r1).abs() <= tol
                    && self.state.constraints.iter().any(|c| {
                        // its centre on the edge's: Coincident of the centres,
                        // kept as Concentric of the curves
                        (c.kind == ConstraintKind::Coincident
                            && between(
                                c,
                                GeoRef {
                                    geo: g,
                                    pos: PointPos::Mid,
                                },
                                GeoRef {
                                    geo: e,
                                    pos: PointPos::Mid,
                                },
                            ))
                            || (c.kind == ConstraintKind::Concentric
                                && between(
                                    c,
                                    GeoRef {
                                        geo: g,
                                        pos: PointPos::None,
                                    },
                                    GeoRef {
                                        geo: e,
                                        pos: PointPos::None,
                                    },
                                ))
                    })
            }
            _ => false,
        }
    }

    /// Whether relation `id` is one of the locks holding the sketch's own curve
    /// or point where the model crosses its plane (Intersection Curve's copies,
    /// a Pierce's point). These read as a relation of their own (the curve is
    /// held to the intersection, and says so): all the locks on one curve are
    /// one On Intersection relation (a point's one Pierce), with a glyph,
    /// counted, listed and deleted as one; Project Geometry's read so too
    /// since, as On Edge ([`Self::holds`]).
    pub fn is_crossing_lock(&self, id: ConstraintId) -> bool {
        self.locks().crossings.contains(&id)
    }

    /// The sketch's own curves and points held on the model, each with the
    /// locks holding it, the first standing for the one relation they read
    /// as (its glyph, its row; deleted, they all go, the curve left free
    /// where it was): where the model crosses the plane, On Intersection
    /// (a point's Pierce, [`Self::is_crossing_lock`]); a copy Project
    /// Geometry made, On Edge (a point's Coincident), its ellipse's axes'
    /// locks its ellipse's (the user's ask, a projection
    /// acts as a relation that is deleted, bringing in the geometry free).
    /// Not what holds to what the model lost, which Missing geometry says.
    pub fn holds(&self) -> &[(GeoId, Vec<ConstraintId>)] {
        &self.locks().holds
    }

    /// The relation lock `id` is one of ([`Self::holds`]): what it holds
    /// and every lock holding it, which go together.
    pub fn hold_of(&self, id: ConstraintId) -> Option<&(GeoId, Vec<ConstraintId>)> {
        let locks = self.locks();
        locks.holds.get(*locks.held_by.get(&id)?)
    }

    /// What the hold of `geo` is, held by `locks` ([`Self::holds`]): where
    /// the model crosses the plane when a lock is a crossing's.
    pub fn hold_kind(&self, geo: GeoId, locks: &[ConstraintId]) -> Hold {
        let crossing = locks.iter().any(|id| self.is_crossing_lock(*id));
        let point = self
            .geometry(geo)
            .is_some_and(|g| matches!(g.geometry, Geometry::Point { .. }));
        match (crossing, point) {
            (true, true) => Hold::Pierce,
            (true, false) => Hold::OnIntersection,
            (false, true) => Hold::Coincident,
            (false, false) => Hold::OnEdge,
        }
    }

    /// What the relation lock `id` is one of is ([`Self::hold_kind`]).
    pub fn hold_kind_of(&self, id: ConstraintId) -> Option<Hold> {
        self.hold_of(id)
            .map(|(geo, locks)| self.hold_kind(*geo, locks))
    }

    /// The ellipse `line` is an axis of (its internal geometry), if any.
    fn axis_of(&self, line: GeoId) -> Option<GeoId> {
        self.curves().axes.get(&line).copied()
    }

    /// Whether construction geometry `id` is a projection's copy: the same
    /// curve as an external of the sketch.
    fn projects(&self, id: GeoId) -> bool {
        self.geometry(id).is_some_and(|g| {
            g.construction
                && self
                    .state
                    .external
                    .iter()
                    .any(|e| geometry::same_curve(&e.geometry, &g.geometry, 1e-6))
        })
    }

    pub fn constraints_on(&self, id: GeoId) -> impl Iterator<Item = &Constraint> {
        self.state.constraints.iter().filter(move |c| {
            c.first.geo == id
                || c.second.is_some_and(|r| r.geo == id)
                || c.third.is_some_and(|r| r.geo == id)
        })
    }

    /// The externals whose model element is gone, or no longer crosses
    /// the plane: the engine keeps each where it was, and
    /// the sketch says "missing geometry" until nothing holds to them.
    pub fn missing_externals(&self) -> Vec<GeoId> {
        let links = &self.state.external_links;
        self.state
            .external
            .iter()
            .enumerate()
            .filter(|(i, _)| links.get(*i).is_some_and(|l| l.missing))
            .map(|(_, g)| g.id)
            .collect()
    }

    /// The sketch's own curves and points kept on what the model lost, and the curves of a template's copy its template no
    /// longer has: drawn in the missing colour.
    pub fn lost_copies(&self) -> std::collections::HashSet<GeoId> {
        let templates = self.state.entities.iter().flat_map(|e| {
            let curve = |k: &u32| e.curves.get(*k as usize).copied();
            e.lost.iter().filter_map(curve)
        });
        self.missing_externals()
            .into_iter()
            .flat_map(|g| self.held_to(g).0)
            .chain(templates)
            .collect()
    }

    /// The sketch's own curves and points kept on the model, lost or not
    /// (Project Geometry's and Intersection Curve's copies, a Pierce's
    /// point): drawn in the reference colour, as construction they lie on
    /// the model's edges and would read as them.
    pub fn held_copies(&self) -> std::collections::HashSet<GeoId> {
        self.state
            .constraints
            .iter()
            .filter(|c| self.is_lock(c))
            .flat_map(|c| [Some(c.first), c.second, c.third])
            .flatten()
            .map(|r| r.geo)
            .filter(|g| g.0 >= 0)
            .collect()
    }

    /// What of the sketch holds to external `ext`: its own curves and
    /// points kept on it (Project Geometry's and Intersection Curve's
    /// copies), and the user's relations and dimensions to it.
    pub fn held_to(&self, ext: GeoId) -> (Vec<GeoId>, Vec<ConstraintId>) {
        let mut geos = vec![];
        let mut constraints = vec![];
        for c in self.constraints_on(ext) {
            if self.is_lock(c) {
                for r in [Some(c.first), c.second, c.third].into_iter().flatten() {
                    if r.geo.0 >= 0 && !geos.contains(&r.geo) {
                        geos.push(r.geo);
                    }
                }
            } else {
                constraints.push(c.id);
            }
        }
        (geos, constraints)
    }

    /// Nearest curve within `tolerance` (sketch units), closest first.
    pub fn hit_curve(&self, p: Point2, tolerance: f64) -> Option<(GeoId, f64)> {
        self.all_geometry()
            .map(|g| (g.id, geometry::distance_to_curve(p, &g.geometry)))
            .filter(|(_, d)| *d <= tolerance)
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Axis-aligned bounds of all geometry, for zoom-to-fit.
    pub fn bounds(&self) -> Option<[Point2; 2]> {
        self.state.bounds()
    }
}

/// Axis-aligned bounds of `items` (a circle's or arc's whole circle, an
/// ellipse's major circle, a spline's poles), for framing a sketch:
/// zoom-to-fit, and the view as an existing sketch opens.
pub fn bounds_of<'a>(items: impl IntoIterator<Item = &'a GeometryItem>) -> Option<[Point2; 2]> {
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    let mut any = false;
    let mut grow = |p: Point2| {
        any = true;
        min = [min[0].min(p[0]), min[1].min(p[1])];
        max = [max[0].max(p[0]), max[1].max(p[1])];
    };
    let mut round = |c: Point2, r: f64| {
        grow([c[0] - r, c[1] - r]);
        grow([c[0] + r, c[1] + r]);
    };
    for item in items {
        match &item.geometry {
            Geometry::Circle { center, radius } => round(*center, *radius),
            // the arc itself, not its whole circle: a long arc nearly
            // straight has its centre metres off
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => {
                let sweep = (end_angle - start_angle).rem_euclid(std::f64::consts::TAU);
                let sweep = if sweep == 0.0 {
                    std::f64::consts::TAU
                } else {
                    sweep
                };
                for i in 0..=64 {
                    let a = start_angle + sweep * f64::from(i) / 64.0;
                    round(
                        [center[0] + radius * a.cos(), center[1] + radius * a.sin()],
                        0.0,
                    );
                }
            }
            Geometry::Ellipse {
                center,
                major_radius,
                ..
            }
            | Geometry::EllipticalArc {
                center,
                major_radius,
                ..
            } => round(*center, *major_radius),
            Geometry::BSpline { poles, .. } => poles.iter().for_each(|p| round(*p, 0.0)),
            other => {
                for pos in [PointPos::Start, PointPos::End, PointPos::Mid] {
                    if let Some(p) = geometry::point_of(other, pos) {
                        round(p, 0.0);
                    }
                }
            }
        }
    }
    any.then_some([min, max])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model_with_line() -> SketchModel {
        SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [10.0, 0.0],
                },
                construction: false,
            }],
            ..Default::default()
        })
    }

    #[test]
    fn points_and_hits() {
        let m = model_with_line();
        assert_eq!(m.point(GeoId(0), PointPos::Mid), Some([5.0, 0.0]));
        assert_eq!(m.point(GeoId::H_AXIS, PointPos::Start), Some([0.0, 0.0]));
        assert_eq!(m.hit_curve([5.0, 0.4], 0.5).map(|h| h.0), Some(GeoId(0)));
        assert_eq!(m.hit_curve([5.0, 2.0], 0.5), None);
        assert_eq!(m.bounds(), Some([[0.0, 0.0], [10.0, 0.0]]));
    }

    /// A projection whose model edge is gone: its copy and a relation of
    /// the user's to it are what hold to it; a link still there is not
    /// missing.
    #[test]
    fn what_holds_to_a_missing_external() {
        use cad_core::ids::{ElementKind, ElementName};
        use cad_protocol::sketch::{ExternalLink, GeoRef};
        let line = |start, end| Geometry::Line { start, end };
        let item = |id, geometry, construction| GeometryItem {
            id: GeoId(id),
            geometry,
            construction,
        };
        let at = |geo, pos| GeoRef {
            geo: GeoId(geo),
            pos,
        };
        let relation = |id, kind, first, second| Constraint {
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
        let link = |n, missing| ExternalLink {
            object: "Pad".into(),
            element: ElementName::new(ElementKind::Edge, n),
            mode: Default::default(),
            missing,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                item(0, line([0.0, 0.0], [10.0, 0.0]), true),
                item(1, line([0.0, 0.0], [0.0, 5.0]), false),
            ],
            external: vec![
                item(-3, line([0.0, 0.0], [10.0, 0.0]), true),
                item(-4, line([0.0, 9.0], [10.0, 9.0]), true),
            ],
            external_links: vec![link(1, true), link(2, false)],
            constraints: vec![
                // Project Geometry's hold of its copy
                relation(
                    0,
                    ConstraintKind::Coincident,
                    at(0, PointPos::Start),
                    at(-3, PointPos::Start),
                ),
                relation(
                    1,
                    ConstraintKind::Coincident,
                    at(0, PointPos::End),
                    at(-3, PointPos::End),
                ),
                // the user's, to the model
                relation(
                    2,
                    ConstraintKind::Coincident,
                    at(1, PointPos::Start),
                    at(-3, PointPos::Start),
                ),
                relation(
                    3,
                    ConstraintKind::PointOnCurve,
                    at(1, PointPos::End),
                    at(-4, PointPos::None),
                ),
            ],
            ..Default::default()
        });
        assert_eq!(m.missing_externals(), vec![GeoId(-3)]);
        assert_eq!(
            m.held_to(GeoId(-3)),
            (vec![GeoId(0)], vec![ConstraintId(2)])
        );
        assert_eq!(m.held_to(GeoId(-4)), (vec![], vec![ConstraintId(3)]));
        assert_eq!(
            m.lost_copies().into_iter().collect::<Vec<_>>(),
            vec![GeoId(0)]
        );

        // A lost vertex the engine can only call a crossing: the user's
        // point on it is still the user's relation, not a hold.
        let mut m = m;
        let mut state = m.state.clone();
        state
            .geometry
            .push(item(2, Geometry::Point { at: [0.0, 9.0] }, false));
        state
            .external
            .push(item(-5, Geometry::Point { at: [0.0, 9.0] }, true));
        let mut lost = link(3, true);
        lost.mode = cad_protocol::sketch::ExternalMode::Intersection;
        state.external_links.push(lost);
        state.constraints.push(relation(
            4,
            ConstraintKind::Coincident,
            at(2, PointPos::Start),
            at(-5, PointPos::Start),
        ));
        m.set_state(state);
        assert_eq!(m.held_to(GeoId(-5)), (vec![], vec![ConstraintId(4)]));
    }

    /// A long arc nearly straight frames as itself, not as its whole circle
    /// metres away (zoom to a sketch took its centre).
    #[test]
    fn an_arc_bounds_as_itself_not_its_circle() {
        let arc = GeometryItem {
            id: GeoId(0),
            geometry: Geometry::Arc {
                center: [20.0, -4999.96],
                radius: 5000.0,
                start_angle: std::f64::consts::FRAC_PI_2 - 0.004,
                end_angle: std::f64::consts::FRAC_PI_2 + 0.004,
            },
            construction: false,
        };
        let [lo, hi] = bounds_of([&arc]).unwrap();
        assert!(lo[1] > -1.0 && hi[1] < 1.0, "{lo:?} {hi:?}");
        assert!((hi[0] - lo[0] - 40.0).abs() < 0.5, "{lo:?} {hi:?}");
    }

    #[test]
    fn underlay_reads_like_geometry_and_survives_a_new_state() {
        use cad_protocol::methods::feature::ElementRef;
        let mut m = model_with_line();
        m.set_underlay(vec![UnderlayItem {
            source: ElementRef {
                object: "Pad".into(),
                element: cad_core::ids::ElementName::new(cad_core::ids::ElementKind::Edge, 1),
            },
            geometry: Geometry::Circle {
                center: [3.0, 4.0],
                radius: 2.0,
            },
            in_plane: false,
            crosses: false,
            space: None,
        }]);
        let id = underlay_id(0);
        assert_eq!(underlay_index(id), Some(0));
        assert_eq!(underlay_index(GeoId(-3)), None);
        assert_eq!(underlay_index(GeoId::plane(0)), None);
        assert_eq!(m.point(id, PointPos::Mid), Some([3.0, 4.0]));
        assert_eq!(
            m.underlay_points(),
            vec![(id, PointPos::Mid, [3.0, 4.0], false)]
        );
        assert!(
            m.all_points().iter().all(|(g, _, _)| *g != id),
            "not sketch geometry"
        );
        m.set_state(SketchState::default());
        assert_eq!(m.underlay().len(), 1);
    }

    #[test]
    fn a_line_shrunk_to_a_point_is_collapsed() {
        let before = model_with_line().state;
        let mut after = before.clone();
        after.geometry[0].geometry = Geometry::Line {
            start: [5.0, 0.0],
            end: [5.0, 1e-9],
        };
        assert_eq!(collapsed(&before, &after), Some("line"));
        assert_eq!(
            collapsed(&after, &after),
            None,
            "already a point: not this step"
        );
        assert_eq!(collapsed(&before, &before), None);
        let mut circle = before.clone();
        circle.geometry.push(GeometryItem {
            id: GeoId(1),
            geometry: Geometry::Circle {
                center: [0.0, 0.0],
                radius: 0.0,
            },
            construction: true,
        });
        assert_eq!(collapsed(&before, &circle), Some("circle"));
    }

    /// A projected ellipse is held by its axes as well as itself: those
    /// relations are the projection's; a point of the user's on the same
    /// ellipse is the user's.
    #[test]
    fn a_projected_ellipses_axes_hold_it_for_the_projection() {
        use cad_protocol::sketch::GeoRef;
        let line = |start, end| Geometry::Line { start, end };
        let ellipse = Geometry::Ellipse {
            center: [30.0, 20.0],
            major_radius: 15.0,
            minor_radius: 8.0,
            angle: 0.0,
        };
        let item = |id, geometry, construction| GeometryItem {
            id: GeoId(id),
            geometry,
            construction,
        };
        let at = |geo, pos| GeoRef {
            geo: GeoId(geo),
            pos,
        };
        let relation = |id, kind, first, second| Constraint {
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
        let (major, minor) = (
            line([15.0, 20.0], [45.0, 20.0]),
            line([30.0, 12.0], [30.0, 28.0]),
        );
        let none = PointPos::None;
        let m = SketchModel::new(SketchState {
            geometry: vec![
                item(0, ellipse.clone(), true),
                item(1, major.clone(), true),
                item(2, minor.clone(), true),
                item(3, line([0.0, 0.0], [30.0, 28.0]), false),
            ],
            external: vec![
                item(-3, ellipse, true),
                item(-4, major, true),
                item(-5, minor, true),
            ],
            constraints: vec![
                relation(
                    0,
                    ConstraintKind::InternalAlignment,
                    at(1, none),
                    at(0, none),
                ),
                relation(
                    1,
                    ConstraintKind::InternalAlignment,
                    at(2, none),
                    at(0, none),
                ),
                relation(
                    2,
                    ConstraintKind::Coincident,
                    at(1, PointPos::Start),
                    at(-4, PointPos::Start),
                ),
                relation(
                    3,
                    ConstraintKind::Coincident,
                    at(1, PointPos::End),
                    at(-4, PointPos::End),
                ),
                relation(4, ConstraintKind::Equal, at(2, none), at(-5, none)),
                relation(
                    5,
                    ConstraintKind::PointOnCurve,
                    at(2, PointPos::Start),
                    at(-3, none),
                ),
                relation(
                    6,
                    ConstraintKind::PointOnCurve,
                    at(3, PointPos::End),
                    at(-3, none),
                ),
            ],
            ..Default::default()
        });
        let lock = |i: usize| m.is_lock(&m.state.constraints[i]);
        assert!(lock(2) && lock(3) && lock(4) && lock(5));
        assert!(!lock(6), "the user's point on it");
    }
}
