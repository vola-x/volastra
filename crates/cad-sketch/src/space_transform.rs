//! A 3D sketch's curves and points moved, turned and scaled in space: Freeform's Curves by the gizmo, Move, Rotate, Scale
//! and Duplicate. What becomes of the relations is a sketch's Move, Rotate
//! and Scale Entities' ([`crate::tools::transform`]): those to what stays go,
//! those among them keep, a scaling scales the lengths dimensioned among
//! them, and a turn keeps what is read on a plane only as a turn in that
//! plane would (horizontal and vertical kept or swapped by quarter turns),
//! anything read on a plane it turns out of going. A copy is ⌘C's
//! ([`crate::clipboard::Clip`]), in space.
//!
//! Scale's X, Y and Z apart (`stretch`, along a frame of the orientation's) keeps only what an affine map keeps: where curves meet,
//! touch and lie on each other, how smoothly they meet, parallels, a midpoint;
//! a length, an angle, a square corner, an equal pair, a symmetry and anything
//! read on a plane go. An arc stretched unevenly is no circle, so the app
//! refuses it.
//!
//! A curve's own point (a line's or a spline's end, a control point, a
//! circle's or an arc's centre) changes by itself where its curve is not
//! taken whole, its curve reshaped about it and its relations left to the
//! solver, as a drag leaves them; an arc's end alone does not, as an arc is
//! what its three points make it.

use crate::clipboard::Clip;
use crate::control_points::{handles, legs, pole_of};
use crate::model::SketchModel;
use crate::tools::transform::{Turned, quarter, relations_changed};
use cad_protocol::sketch::{
    Constraint, ConstraintKind, GeoId, GeoRef, Point3, PointPos, SketchOp, SpacePlane, SpaceShape,
    pending_geo,
};

/// Turned about `axis` through `about` by `angle`, scaled about it by
/// `factor` and along each of `frame`'s axes by its `stretch`, then moved by
/// `shift`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpaceTransform {
    pub about: Point3,
    /// Unit.
    pub axis: Point3,
    /// Radians, right-handed about `axis`.
    pub angle: f64,
    pub factor: f64,
    /// Each of `frame`'s axes scaled by its own, after `factor`: Scale's X,
    /// Y and Z apart. All 1, none.
    pub stretch: Point3,
    /// The axes `stretch` goes along: unit, square to each other.
    pub frame: [Point3; 3],
    pub shift: Point3,
}

impl Default for SpaceTransform {
    fn default() -> Self {
        Self {
            about: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            angle: 0.0,
            factor: 1.0,
            stretch: [1.0; 3],
            frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            shift: [0.0; 3],
        }
    }
}

/// Whether an affine map keeps relation `kind` among what it maps: where
/// curves meet, touch and lie on each other, how smoothly they meet (G1 to G3
/// hold under any smooth map), parallels and a midpoint.
fn kept_stretched(kind: ConstraintKind) -> bool {
    matches!(
        kind,
        ConstraintKind::Coincident
            | ConstraintKind::Parallel
            | ConstraintKind::Tangent
            | ConstraintKind::Collinear
            | ConstraintKind::Concentric
            | ConstraintKind::Curvature
            | ConstraintKind::Flow
            | ConstraintKind::Midpoint
            | ConstraintKind::PointOnCurve
            | ConstraintKind::InternalAlignment
            | ConstraintKind::Pattern
    )
}

fn add(a: Point3, b: Point3) -> Point3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: Point3, b: Point3) -> Point3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: Point3, k: f64) -> Point3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn dot(a: Point3, b: Point3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point3, b: Point3) -> Point3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

impl SpaceTransform {
    /// Moved by `by` alone.
    pub fn moved(by: Point3) -> Self {
        Self {
            shift: by,
            ..Self::default()
        }
    }

    /// Whether it turns at all.
    pub fn turns(&self) -> bool {
        self.angle.abs() > 1e-12
    }

    /// Whether it scales one way more than another.
    pub fn uneven(&self) -> bool {
        self.stretch.iter().any(|k| (k - 1.0).abs() > 1e-12)
    }

    /// Whether it changes anything.
    pub fn still(&self) -> bool {
        !self.turns()
            && (self.factor - 1.0).abs() < 1e-12
            && !self.uneven()
            && dot(self.shift, self.shift) < 1e-24
    }

    /// `v` turned (Rodrigues').
    pub fn turn(&self, v: Point3) -> Point3 {
        if !self.turns() {
            return v;
        }
        let k = self.axis;
        let (s, c) = self.angle.sin_cos();
        add(
            add(scale(v, c), scale(cross(k, v), s)),
            scale(k, dot(k, v) * (1.0 - c)),
        )
    }

    /// Where `p` goes.
    pub fn point(&self, p: Point3) -> Point3 {
        add(add(self.about, self.linear(sub(p, self.about))), self.shift)
    }

    /// What it does to a direction `v`: turned, scaled and stretched, not
    /// moved.
    pub fn linear(&self, v: Point3) -> Point3 {
        let v = scale(self.turn(v), self.factor);
        if !self.uneven() {
            return v;
        }
        (0..3).fold([0.0; 3], |out, k| {
            let a = self.frame[k];
            add(out, scale(a, self.stretch[k] * dot(v, a)))
        })
    }

    /// Where the normal `n` of a plane goes (a unit): the plane's two ways
    /// along it, each as [`Self::linear`] takes it, crossed; `n` turned
    /// where they fold together. What a curve's drawn plane becomes.
    pub fn normal(&self, n: Point3) -> Point3 {
        let seed = if n[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let u = cross(n, seed);
        let v = cross(n, u);
        let m = cross(self.linear(u), self.linear(v));
        let l = dot(m, m).sqrt();
        if l > 1e-12 {
            scale(m, 1.0 / l)
        } else {
            self.turn(n)
        }
    }

    /// Whether it turns a plane's normal: a turn, or a scale one way more
    /// than another (a uniform scale or a move leaves it).
    fn turns_normals(&self) -> bool {
        self.turns() || self.uneven() || self.factor < 0.0
    }

    /// `shape` with the points of it at `which` ([`SpaceShape::points`]'
    /// places; `None`, all of them) where they go. A control point's
    /// circle keeps its radius, its weight; an arc turns its way round with
    /// it.
    pub fn apply_to(&self, shape: &SpaceShape, which: Option<&[usize]>) -> SpaceShape {
        let points: Vec<Point3> = shape
            .points()
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                if which.is_none_or(|w| w.contains(&i)) {
                    self.point(p)
                } else {
                    p
                }
            })
            .collect();
        let mut out = shape.with_points(&points);
        if which.is_none()
            && let (SpaceShape::Arc { normal, .. }, SpaceShape::Arc { normal: was, .. }) =
                (&mut out, shape)
        {
            *normal = self.turn(*was);
        }
        // a whole circle's plane turns with it when all of it is taken: its
        // seam and centre cannot say it
        let all = which.is_none_or(|w| (0..points.len()).all(|i| w.contains(&i)));
        if all
            && let (
                SpaceShape::WholeCircle { normal, .. },
                SpaceShape::WholeCircle { normal: was, .. },
            ) = (&mut out, shape)
        {
            *normal = self.turn(*was);
            // as square to its seam as the turn left it
            out = out.with_points(&points);
        }
        out
    }

    /// What its turn does to relation `c`, read on one of `planes` or in
    /// space; stretched unevenly, what it cannot keep is as good as turned
    /// off its plane: it goes.
    fn turned(&self, c: &Constraint, planes: &[SpacePlane]) -> Turned {
        // On Plane stays while the plane is carried onto
        // itself (moved along it, turned about its normal, scaled about a
        // point of it), and goes when what it holds leaves it, as Horizontal
        // goes turned out of its plane
        if c.kind == ConstraintKind::OnPlane {
            let Some([o, x, y, n]) = c
                .third
                .and_then(|r| r.geo.as_plane())
                .and_then(|k| planes.get(k))
                .map(|p| p.frame)
            else {
                return Turned::OffPlane;
            };
            let stays = [o, add(o, x), add(o, y)]
                .iter()
                .all(|p| dot(sub(self.point(*p), o), n).abs() < 1e-9);
            return if stays { Turned::Not } else { Turned::OffPlane };
        }
        if self.uneven()
            && (!kept_stretched(c.kind) || c.third.is_some_and(|r| r.geo.as_plane().is_some()))
        {
            return Turned::OffPlane;
        }
        if !self.turns() {
            return Turned::Not;
        }
        let Some(k) = c.third.and_then(|r| r.geo.as_plane()) else {
            // a length or an angle in space: a turn keeps it
            return Turned::Not;
        };
        let Some(n) = planes.get(k).map(|p| p.frame[3]) else {
            return Turned::OffPlane;
        };
        let across = cross(n, self.axis);
        if dot(across, across) > 1e-12 {
            return Turned::OffPlane;
        }
        let way = if dot(n, self.axis) < 0.0 { -1.0 } else { 1.0 };
        Turned::InPlane(quarter(self.angle * way))
    }
}

/// The ops that move, turn and scale the 3D sketch's curves and points
/// `whole` (each with what it keeps for itself) and its curves' own points
/// `points` by `t` in place, in space, one batch: each curve's new place,
/// then the relations that go, the lengths scaled and the relations swapped
/// ([`relations_changed`]). Starts with an `OnPlane`, as a batch already in
/// space does. Empty for a sketch on a plane.
pub fn change_ops(
    model: &SketchModel,
    whole: &[GeoId],
    points: &[GeoRef],
    t: &SpaceTransform,
) -> Vec<SketchOp> {
    let Some(space) = model.state.space.as_deref() else {
        return vec![];
    };
    let factor = ((t.factor - 1.0).abs() > 1e-12).then_some(t.factor);
    let changed = relations_changed(model, whole, |c| t.turned(c, &space.planes), factor);
    let mut ops = vec![SketchOp::OnPlane { plane: None }];
    let shape = |g: GeoId| -> Option<&SpaceShape> {
        usize::try_from(g.0)
            .ok()
            .and_then(|i| space.geometry.get(i))
            .filter(|s| !matches!(s, SpaceShape::Face))
    };
    let mut drawn: Vec<SketchOp> = vec![];
    for geo in &changed.picked {
        if let Some(s) = shape(*geo) {
            ops.push(SketchOp::SetSpace {
                geo: *geo,
                shape: t.apply_to(s, None),
            });
            // the plane it was drawn on turns with it
            if t.turns_normals()
                && let Some(n) = space.drawn_on(*geo)
            {
                drawn.push(SketchOp::Drawn {
                    geos: vec![*geo],
                    normal: Some(t.normal(n)),
                });
            }
        }
    }
    for (geo, which) in own_points(model, points, &changed.picked) {
        if let Some(s) = shape(geo) {
            let moved = t.apply_to(s, Some(&which));
            // a curve whose control points move takes its knots' points
            // with it, each where the curve now passes: left where they were,
            // the solve met them part way and the curve moved short of where
            // it was asked to
            if let SpaceShape::BSpline {
                poles,
                weights,
                knots,
                multiplicities,
                degree,
            } = &moved
                && let Some(curve) =
                    crate::spline::Nurbs3::new(poles, weights, knots, multiplicities, *degree)
            {
                for (k, point) in handles(&model.state, geo).1.into_iter().enumerate() {
                    if let (Some(u), Some(SpaceShape::Point { .. })) = (knots.get(k), shape(point))
                    {
                        ops.push(SketchOp::SetSpace {
                            geo: point,
                            shape: SpaceShape::Point { at: curve.at(*u) },
                        });
                    }
                }
            }
            ops.push(SketchOp::SetSpace { geo, shape: moved });
        }
    }
    ops.extend(drawn);
    ops.extend(changed.ops);
    for (kind, first, on) in changed.swaps {
        ops.push(SketchOp::AddConstraint {
            kind,
            first,
            second: None,
            third: on,
            value: None,
            driving: true,
            picked_first: None,
        });
    }
    ops
}

/// Each curve whose own points among `points` change by themselves, with
/// which of its [`SpaceShape::points`] they are: a line's or a spline's end
/// (with the control point's circle shown on it), a control point (its
/// circle and its spline's pole), a circle's or an arc's centre and any
/// point of a whole circle (all of it). Nothing of a curve in `whole`, nor
/// an arc's end. A control point's circle takes with it the ends of the
/// control polygon's legs held to its centre: left where they were, the
/// solve met them half way and the point moved half as far as asked.
fn own_points(model: &SketchModel, points: &[GeoRef], whole: &[GeoId]) -> Vec<(GeoId, Vec<usize>)> {
    let Some(space) = model.state.space.as_deref() else {
        return vec![];
    };
    let mut out: Vec<(GeoId, Vec<usize>)> = vec![];
    let mut take = |geo: GeoId, i: usize| {
        if whole.contains(&geo) {
            return;
        }
        match out.iter_mut().find(|(g, _)| *g == geo) {
            Some((_, w)) if !w.contains(&i) => w.push(i),
            Some(_) => {}
            None => out.push((geo, vec![i])),
        }
    };
    let polygon = legs(&model.state);
    // the legs' ends held to `circle`'s centre, each as its point's index
    let leg_ends = |circle: GeoId| -> Vec<(GeoId, usize)> {
        model
            .state
            .constraints
            .iter()
            .filter(|c| c.kind == ConstraintKind::Coincident)
            .filter_map(|c| {
                let second = c.second?;
                [(c.first, second), (second, c.first)]
                    .into_iter()
                    .find(|(a, b)| {
                        b.geo == circle
                            && b.pos == PointPos::Mid
                            && polygon.contains_key(&a.geo)
                            && matches!(a.pos, PointPos::Start | PointPos::End)
                    })
                    .map(|(a, _)| (a.geo, usize::from(a.pos == PointPos::End)))
            })
            .collect()
    };
    for r in points {
        let Some(s) = usize::try_from(r.geo.0)
            .ok()
            .and_then(|i| space.geometry.get(i))
        else {
            continue;
        };
        let n = s.points().len();
        match (s, r.pos) {
            (SpaceShape::Point { .. }, _) => take(r.geo, 0),
            (
                SpaceShape::Line { .. } | SpaceShape::BSpline { .. },
                PointPos::Start | PointPos::End,
            ) => {
                let i = if r.pos == PointPos::Start { 0 } else { n - 1 };
                take(r.geo, i);
                // the control point shown on a spline's end goes with it
                if let SpaceShape::BSpline { .. } = s
                    && let Some(circle) = handles(&model.state, r.geo).0.get(i)
                {
                    take(*circle, 0);
                    for (leg, end) in leg_ends(*circle) {
                        take(leg, end);
                    }
                }
            }
            (SpaceShape::Circle { .. }, _) => {
                take(r.geo, 0);
                if let Some((curve, k)) = pole_of(&model.state, r.geo) {
                    take(curve, k);
                    for (leg, end) in leg_ends(r.geo) {
                        take(leg, end);
                    }
                }
            }
            (SpaceShape::Arc { .. }, PointPos::Mid) | (SpaceShape::WholeCircle { .. }, _) => {
                for i in 0..n {
                    take(r.geo, i);
                }
            }
            _ => {}
        }
    }
    out
}

/// The ops that add copies of `picked` (each with what goes with it, and
/// the relations and dimensions among them, as ⌘C copies them) moved,
/// turned and scaled by `t`, in space: what Duplicate adds. The copies
/// come in `picked`'s order, the engine naming them so; the relations a
/// turn takes off their plane are left out, those it swaps swapped, and
/// lengths scale. Starts with an `OnPlane`. `None` where nothing of
/// `picked` is the sketch's own.
pub fn copy_ops(
    model: &SketchModel,
    picked: &[GeoId],
    t: &SpaceTransform,
) -> Option<(Clip, Vec<SketchOp>)> {
    let space = model.state.space.as_deref()?;
    let clip = Clip::of(model, picked)?;
    let mut ops = vec![SketchOp::OnPlane { plane: None }];
    for (item, from) in clip.geometry.iter().zip(&clip.from) {
        let shape = usize::try_from(from.0)
            .ok()
            .and_then(|i| space.geometry.get(i))?;
        ops.push(SketchOp::AddSpace {
            shape: t.apply_to(shape, None),
            construction: item.construction,
        });
    }
    let pending = |r: GeoRef| match r.geo.as_plane() {
        Some(_) => r,
        None => GeoRef {
            geo: pending_geo(r.geo.0 as usize),
            pos: r.pos,
        },
    };
    let lengths = |kind: ConstraintKind| {
        matches!(
            kind,
            ConstraintKind::Distance
                | ConstraintKind::DistanceX
                | ConstraintKind::DistanceY
                | ConstraintKind::Radius
                | ConstraintKind::Diameter
        )
    };
    for c in &clip.constraints {
        use crate::tools::transform::{Fate, fate};
        let kind = match fate(c, t.turned(c, &space.planes)) {
            Fate::Keeps => c.kind,
            Fate::Goes => continue,
            Fate::Swaps(other) => other,
        };
        let value = match c.value {
            Some(v) if lengths(c.kind) => Some(v * t.factor),
            v => v,
        };
        ops.push(SketchOp::AddConstraint {
            kind,
            first: pending(c.first),
            second: c.second.map(pending),
            third: c.third.map(pending),
            value,
            driving: c.driving,
            picked_first: None,
        });
    }
    ops.extend(
        clip.control_points
            .iter()
            .map(|i| SketchOp::ShowControlPoints {
                geo: pending_geo(*i),
            }),
    );
    // copies of curves joined together are joined together, apart from
    // their originals (Freeform's Join)
    let mut joins: std::collections::BTreeMap<u32, Vec<GeoId>> = Default::default();
    for (i, from) in clip.from.iter().enumerate() {
        if let Some(&n) = usize::try_from(from.0)
            .ok()
            .and_then(|k| space.joined.get(k))
            && n != 0
        {
            joins.entry(n).or_default().push(pending_geo(i));
        }
    }
    ops.extend(
        joins
            .into_values()
            .filter(|geos| geos.len() > 1)
            .map(|geos| SketchOp::Join { geos }),
    );
    // each copy drawn where its original was, turned with it
    for (i, from) in clip.from.iter().enumerate() {
        if let Some(n) = space.drawn_on(*from) {
            ops.push(SketchOp::Drawn {
                geos: vec![pending_geo(i)],
                normal: Some(t.normal(n)),
            });
        }
    }
    Some((clip, ops))
}

/// `state` with `ops` applied as the engine applies them, before it solves:
/// what a transform shows while its values change. `None` where they do
/// not apply.
pub fn applied(
    state: &cad_protocol::sketch::SketchState,
    ops: &[SketchOp],
) -> Option<cad_protocol::sketch::SketchState> {
    let mut out = state.clone();
    let mut journal = crate::ops::NoJournal;
    let mut bind = |_: &mut cad_protocol::sketch::SketchState,
                    _: cad_protocol::sketch::ConstraintId,
                    _: Option<String>| Ok(());
    let mut ctx = crate::ops::Ctx {
        journal: &mut journal,
        expression: &mut bind,
        links: crate::ops::Refusal::NotBuilt(cad_words::Text::verbatim("links")),
        picked: vec![],
        plane: None,
    };
    crate::ops::apply(&mut out, ops.to_vec(), &mut ctx).ok()?;
    Some(out)
}

/// The middle of what `whole` and `points` are, in space: the middle of the
/// box round every point that places them (an arc's middle for its centre).
pub fn middle(model: &SketchModel, whole: &[GeoId], points: &[GeoRef]) -> Option<Point3> {
    bounds(model, whole, points).map(|(lo, hi)| scale(add(lo, hi), 0.5))
}

/// The box round what `whole` and `points` are, in space, lowest corner
/// first: every point that places them, an arc through its middle and a
/// whole circle by its four quarters. Bodies moved with them stand among it
/// as among each other's boxes.
pub fn bounds(model: &SketchModel, whole: &[GeoId], points: &[GeoRef]) -> Option<(Point3, Point3)> {
    let space = model.state.space.as_deref()?;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut any = false;
    let mut see = |p: Point3| {
        any = true;
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    };
    let shape = |g: GeoId| {
        usize::try_from(g.0)
            .ok()
            .and_then(|i| space.geometry.get(i))
    };
    for g in whole {
        match shape(*g) {
            Some(s @ SpaceShape::Arc { start, end, .. }) => {
                see(*start);
                see(*end);
                if let Some(m) = s.arc_middle() {
                    see(m);
                }
            }
            // a whole circle by its four quarters
            Some(s @ SpaceShape::WholeCircle { start, center, .. }) => {
                let r = sub(*start, *center);
                let q = sub(s.circle_quarter().unwrap_or(*start), *center);
                for p in [
                    add(*center, r),
                    sub(*center, r),
                    add(*center, q),
                    sub(*center, q),
                ] {
                    see(p);
                }
            }
            Some(s) => s.points().into_iter().for_each(&mut see),
            None => {}
        }
    }
    for r in points {
        if let Some(p) = point_of(space, *r) {
            see(p);
        }
    }
    any.then_some((lo, hi))
}

/// Where a curve's own point is, in space, from its shape alone.
fn point_of(space: &cad_protocol::sketch::Space, r: GeoRef) -> Option<Point3> {
    let s = space.geometry.get(usize::try_from(r.geo.0).ok()?)?;
    let pts = s.points();
    match (s, r.pos) {
        (SpaceShape::Point { at }, _) => Some(*at),
        (SpaceShape::Line { start, .. }, PointPos::Start) => Some(*start),
        (SpaceShape::Line { end, .. }, PointPos::End) => Some(*end),
        (SpaceShape::Line { start, end }, _) => Some(scale(add(*start, *end), 0.5)),
        (SpaceShape::BSpline { .. }, PointPos::End) => pts.last().copied(),
        (SpaceShape::BSpline { .. }, _) => pts.first().copied(),
        (SpaceShape::WholeCircle { start, .. }, PointPos::Start | PointPos::End) => Some(*start),
        (SpaceShape::Circle { center, .. } | SpaceShape::WholeCircle { center, .. }, _) => {
            Some(*center)
        }
        (SpaceShape::Arc { start, .. }, PointPos::Start) => Some(*start),
        (SpaceShape::Arc { end, .. }, PointPos::End) => Some(*end),
        (SpaceShape::Arc { center, .. }, _) => Some(*center),
        (SpaceShape::Face, _) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{ConstraintId, GeometryItem, SketchState, Space};
    use std::f64::consts::PI;

    fn on(geo: i32, pos: PointPos) -> GeoRef {
        GeoRef {
            geo: GeoId(geo),
            pos,
        }
    }

    fn relation(
        id: u32,
        kind: ConstraintKind,
        refs: [Option<GeoRef>; 3],
        value: Option<f64>,
    ) -> Constraint {
        Constraint {
            id: ConstraintId(id),
            kind,
            first: refs[0].unwrap(),
            second: refs[1],
            third: refs[2],
            value,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        }
    }

    /// Two lines on the Top plane, the first level on it (read there), 10
    /// long in space, its end on the second's start; and a third line apart.
    fn model() -> SketchModel {
        let shapes = vec![
            SpaceShape::Line {
                start: [0.0, 0.0, 0.0],
                end: [10.0, 0.0, 0.0],
            },
            SpaceShape::Line {
                start: [10.0, 0.0, 0.0],
                end: [10.0, 5.0, 0.0],
            },
            SpaceShape::Line {
                start: [0.0, 0.0, 9.0],
                end: [0.0, 4.0, 9.0],
            },
        ];
        let top = SpacePlane {
            object: None,
            label: "Top".into(),
            frame: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        };
        let plane = Some(GeoRef {
            geo: GeoId::plane(0),
            pos: PointPos::None,
        });
        SketchModel::new(SketchState {
            geometry: shapes
                .iter()
                .enumerate()
                .map(|(i, s)| GeometryItem {
                    id: GeoId(i as i32),
                    geometry: s.top(),
                    construction: false,
                })
                .collect(),
            constraints: vec![
                relation(
                    0,
                    ConstraintKind::Horizontal,
                    [Some(on(0, PointPos::None)), None, plane],
                    None,
                ),
                relation(
                    1,
                    ConstraintKind::Distance,
                    [Some(on(0, PointPos::None)), None, None],
                    Some(10.0),
                ),
                relation(
                    2,
                    ConstraintKind::Coincident,
                    [
                        Some(on(0, PointPos::End)),
                        Some(on(1, PointPos::Start)),
                        None,
                    ],
                    None,
                ),
            ],
            space: Some(Box::new(Space {
                geometry: shapes,
                planes: vec![top],
                ..Default::default()
            })),
            ..Default::default()
        })
    }

    fn turned(axis: Point3, angle: f64) -> SpaceTransform {
        SpaceTransform {
            axis,
            angle,
            ..SpaceTransform::default()
        }
    }

    fn set(ops: &[SketchOp], geo: i32) -> Option<&SpaceShape> {
        ops.iter().find_map(|op| match op {
            SketchOp::SetSpace { geo: g, shape } if g.0 == geo => Some(shape),
            _ => None,
        })
    }

    fn near(a: Point3, b: Point3) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
    }

    #[test]
    fn a_quarter_turn_in_its_plane_swaps_level_for_plumb_and_lets_go_of_what_stays() {
        let m = model();
        let ops = change_ops(&m, &[GeoId(0)], &[], &turned([0.0, 0.0, 1.0], PI / 2.0));
        assert!(matches!(ops[0], SketchOp::OnPlane { plane: None }));
        let Some(SpaceShape::Line { start, end }) = set(&ops, 0) else {
            panic!("{ops:?}")
        };
        assert!(near(*start, [0.0; 3]) && near(*end, [0.0, 10.0, 0.0]));
        // the end on the line that stays goes, level goes for plumb on the
        // plane it was read on, the length in space stays
        assert!(ops.contains(&SketchOp::DeleteConstraint {
            constraint: ConstraintId(2)
        }));
        assert!(ops.contains(&SketchOp::DeleteConstraint {
            constraint: ConstraintId(0)
        }));
        assert!(!ops.contains(&SketchOp::DeleteConstraint {
            constraint: ConstraintId(1)
        }));
        assert!(ops.iter().any(|op| matches!(
            op,
            SketchOp::AddConstraint {
                kind: ConstraintKind::Vertical,
                third: Some(r),
                ..
            } if r.geo.as_plane() == Some(0)
        )));
    }

    #[test]
    fn a_turn_out_of_its_plane_drops_what_is_read_there_and_a_scaling_scales_lengths() {
        let m = model();
        let ops = change_ops(
            &m,
            &[GeoId(0), GeoId(1)],
            &[],
            &turned([1.0, 0.0, 0.0], 0.3),
        );
        assert!(ops.contains(&SketchOp::DeleteConstraint {
            constraint: ConstraintId(0)
        }));
        // the two lines' join goes with them both
        assert!(!ops.contains(&SketchOp::DeleteConstraint {
            constraint: ConstraintId(2)
        }));
        let ops = change_ops(
            &m,
            &[GeoId(0), GeoId(1)],
            &[],
            &SpaceTransform {
                about: [10.0, 0.0, 0.0],
                factor: 2.0,
                ..SpaceTransform::default()
            },
        );
        let Some(SpaceShape::Line { start, .. }) = set(&ops, 0) else {
            panic!("{ops:?}")
        };
        assert!(near(*start, [-10.0, 0.0, 0.0]));
        assert!(ops.contains(&SketchOp::SetDatum {
            constraint: ConstraintId(1),
            value: 20.0
        }));
    }

    #[test]
    fn a_stretch_along_one_axis_keeps_where_curves_meet_and_lets_lengths_go() {
        let m = model();
        let t = SpaceTransform {
            stretch: [2.0, 1.0, 1.0],
            ..SpaceTransform::default()
        };
        assert!(t.uneven() && !t.still());
        let ops = change_ops(&m, &[GeoId(0), GeoId(1)], &[], &t);
        let Some(SpaceShape::Line { start, end }) = set(&ops, 1) else {
            panic!("{ops:?}")
        };
        assert!(near(*start, [20.0, 0.0, 0.0]) && near(*end, [20.0, 5.0, 0.0]));
        // level on a plane and the length go; the join stays
        for (id, goes) in [(0, true), (1, true), (2, false)] {
            assert_eq!(
                ops.contains(&SketchOp::DeleteConstraint {
                    constraint: ConstraintId(id)
                }),
                goes,
                "{id}"
            );
        }
        assert!(!ops.iter().any(|op| matches!(op, SketchOp::SetDatum { .. })));
        // along a frame turned a quarter about Z: X's stretch is Y's
        let t = SpaceTransform {
            stretch: [3.0, 1.0, 1.0],
            frame: [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            ..SpaceTransform::default()
        };
        assert!(near(t.point([1.0, 1.0, 1.0]), [1.0, 3.0, 1.0]));
    }

    #[test]
    fn a_point_of_its_own_moves_alone_and_an_arc_turns_its_way_round() {
        let m = model();
        let ops = change_ops(
            &m,
            &[],
            &[on(1, PointPos::End)],
            &SpaceTransform::moved([0.0, 0.0, 3.0]),
        );
        let Some(SpaceShape::Line { start, end }) = set(&ops, 1) else {
            panic!("{ops:?}")
        };
        assert!(near(*start, [10.0, 0.0, 0.0]) && near(*end, [10.0, 5.0, 3.0]));
        // relations of a curve not taken whole are the solver's
        assert!(
            !ops.iter()
                .any(|op| matches!(op, SketchOp::DeleteConstraint { .. }))
        );

        let arc = SpaceShape::Arc {
            start: [1.0, 0.0, 0.0],
            center: [0.0; 3],
            end: [0.0, 1.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let half = turned([1.0, 0.0, 0.0], PI);
        let SpaceShape::Arc { normal, end, .. } = half.apply_to(&arc, None) else {
            panic!()
        };
        assert!(near(normal, [0.0, 0.0, -1.0]) && near(end, [0.0, -1.0, 0.0]));
    }

    #[test]
    fn a_copy_takes_its_relations_along_and_leaves_the_rest() {
        let m = model();
        let (clip, ops) = copy_ops(
            &m,
            &[GeoId(0), GeoId(1)],
            &SpaceTransform::moved([0.0, 0.0, 20.0]),
        )
        .unwrap();
        assert_eq!(clip.from, vec![GeoId(0), GeoId(1)]);
        let added: Vec<&SpaceShape> = ops
            .iter()
            .filter_map(|op| match op {
                SketchOp::AddSpace { shape, .. } => Some(shape),
                _ => None,
            })
            .collect();
        let SpaceShape::Line { start, .. } = added[0] else {
            panic!()
        };
        assert!(near(*start, [0.0, 0.0, 20.0]));
        let kinds: Vec<(ConstraintKind, bool)> = ops
            .iter()
            .filter_map(|op| match op {
                SketchOp::AddConstraint { kind, third, .. } => {
                    Some((*kind, third.is_some_and(|r| r.geo.as_plane() == Some(0))))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            kinds,
            [
                (ConstraintKind::Horizontal, true),
                (ConstraintKind::Distance, false),
                (ConstraintKind::Coincident, false)
            ]
        );
        assert_eq!(
            middle(&m, &[GeoId(0), GeoId(1)], &[]),
            Some([5.0, 2.5, 0.0])
        );
    }
}
