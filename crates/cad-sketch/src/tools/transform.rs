//! Move, Copy, Rotate and Scale Entities:
//! what is selected before the tool starts, or clicked once it runs (Enter
//! when done), then:
//!
//! - Move and Copy: a base point, then where it goes (Length and Angle
//!   can be typed, as a line's);
//! - Rotate: the centre, then the Angle typed, or a point and where it
//!   turns to;
//! - Scale: the base point, then the Scale typed, or a point and where it
//!   goes (as far from the base, times the scale).
//!
//! Points snap as anywhere in the sketch. Move, Rotate and Scale change the
//! curves in place: relations to what stays behind go (the usual default,
//! "Keep relations" off), those among the moved stay; a turn keeps a
//! horizontal or vertical line so (or swaps it, a quarter turn), and a
//! scaling scales the lengths dimensioned among them. Copy adds the copies
//! with the relations and dimensions among them. The tool ends when done.

use super::{
    Anchor, Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, curve_at,
};
use crate::edit::Transform;
use crate::geometry as g;
use crate::items::SketchItem;
use crate::model::SketchModel;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, Point2, SketchOp,
};
use cad_words::sketch::tools_transform as words;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Move,
    Copy,
    Rotate,
    Scale,
}

impl Mode {
    fn name(self) -> cad_words::Msg {
        match self {
            Mode::Move => words::MOVE,
            Mode::Copy => words::COPY,
            Mode::Rotate => words::ROTATE,
            Mode::Scale => words::SCALE,
        }
    }
}

#[derive(Debug)]
pub struct TransformTool {
    mode: Mode,
    picked: Vec<GeoId>,
    /// Done picking (or started with a selection): clicks place points.
    placing: bool,
    base: Option<Anchor>,
    /// Rotate and Scale: the point that is turned or scaled with the
    /// cursor.
    reference: Option<Point2>,
    cursor: Option<Point2>,
    /// Move/Copy: length, angle; Rotate: angle; Scale: factor.
    typed: [Option<f64>; 2],
}

impl TransformTool {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            picked: vec![],
            placing: false,
            base: None,
            reference: None,
            cursor: None,
            typed: [None, None],
        }
    }

    /// The transform as things stand, if it is one yet.
    fn transform(&self, ctx: &ToolContext<'_>) -> Option<Transform> {
        let base = self.base?.point;
        let cursor = self.cursor.unwrap_or(base);
        match self.mode {
            Mode::Move | Mode::Copy => {
                let to = if self.typed[0].is_some() || self.typed[1].is_some() {
                    let d = g::sub(cursor, base);
                    let len = self.typed[0].unwrap_or_else(|| g::length(d));
                    let ang = self.typed[1]
                        .map(f64::to_radians)
                        .unwrap_or_else(|| d[1].atan2(d[0]));
                    g::add(base, [len * ang.cos(), len * ang.sin()])
                } else {
                    ctx.snapper().snap(cursor, &[base], &[]).point
                };
                Some(Transform::Move(g::sub(to, base)))
            }
            Mode::Rotate => {
                let angle = match (self.typed[0], self.reference) {
                    (Some(deg), _) => deg.to_radians(),
                    (None, Some(r)) => g::signed_angle(g::sub(r, base), g::sub(cursor, base)),
                    (None, None) => return None,
                };
                Some(Transform::Rotate { about: base, angle })
            }
            Mode::Scale => {
                let factor = match (self.typed[0], self.reference) {
                    (Some(f), _) => f,
                    (None, Some(r)) => {
                        let d0 = g::distance(base, r);
                        if d0 < 1e-9 {
                            return None;
                        }
                        g::distance(base, cursor) / d0
                    }
                    (None, None) => return None,
                };
                (factor > 1e-6).then_some(Transform::Scale {
                    about: base,
                    factor,
                })
            }
        }
    }

    fn fields(&self, ctx: &ToolContext<'_>) -> Vec<Field> {
        let Some(base) = self.base else {
            return vec![];
        };
        let at = self.cursor.unwrap_or(base.point);
        match (self.mode, self.transform(ctx)) {
            (Mode::Move | Mode::Copy, t) => {
                let d = match t {
                    Some(Transform::Move(d)) => d,
                    _ => [0.0, 0.0],
                };
                let deg = d[1].atan2(d[0]).to_degrees().rem_euclid(360.0);
                vec![
                    Field {
                        label: words::LENGTH,
                        kind: FieldKind::Length,
                        value: self.typed[0].unwrap_or(g::length(d)),
                        locked: self.typed[0].is_some(),
                        at: g::midpoint(base.point, at),
                    },
                    Field {
                        label: words::ANGLE,
                        kind: FieldKind::Angle,
                        value: self.typed[1].unwrap_or(deg),
                        locked: self.typed[1].is_some(),
                        at: base.point,
                    },
                ]
            }
            (Mode::Rotate, t) => vec![Field {
                label: words::ANGLE,
                kind: FieldKind::Angle,
                value: match t {
                    Some(Transform::Rotate { angle, .. }) => angle.to_degrees(),
                    _ => 0.0,
                },
                locked: self.typed[0].is_some(),
                at,
            }],
            (Mode::Scale, t) => vec![Field {
                label: words::SCALE,
                kind: FieldKind::Factor,
                value: match t {
                    Some(Transform::Scale { factor, .. }) => factor,
                    _ => 1.0,
                },
                locked: self.typed[0].is_some(),
                at,
            }],
        }
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let mut preview = vec![];
        if let Some(t) = self.transform(ctx) {
            for geo in &self.picked {
                if let Some(item) = ctx.model.geometry(*geo) {
                    preview.push(Preview::Geometry {
                        geometry: t.apply(&item.geometry),
                        construction: item.construction,
                    });
                }
            }
        }
        if let Some(b) = self.base {
            preview.push(Preview::Vertex(b.point));
        }
        if self.placing
            && let Some(c) = self.cursor
        {
            preview.push(Preview::Snap(ctx.snapper().snap(
                c,
                &self.base.map(|b| vec![b.point]).unwrap_or_default(),
                &[],
            )));
        }
        let title = self.mode.name();
        let hint = if !self.placing {
            if self.picked.is_empty() {
                words::title_click_what_to_title2_then(title, title)
            } else {
                words::count_picked_click_more_or_enter(self.picked.len())
            }
        } else {
            match (self.mode, self.base.is_some(), self.reference.is_some()) {
                (_, false, _) if matches!(self.mode, Mode::Rotate) => {
                    words::CLICK_THE_CENTRE_TO_TURN_ABOUT.into()
                }
                (_, false, _) => words::CLICK_THE_BASE_POINT.into(),
                (Mode::Move | Mode::Copy, true, _) => words::CLICK_WHERE_IT_GOES_OR_TYPE.into(),
                (Mode::Rotate, true, false) => words::TYPE_THE_ANGLE_AND_ENTER_OR.into(),
                (Mode::Scale, true, false) => words::TYPE_THE_SCALE_AND_ENTER_OR.into(),
                (_, true, true) => words::CLICK_WHERE_THAT_POINT_GOES.into(),
            }
        };
        ToolOutput {
            preview,
            fields: self.fields(ctx),
            hint,
            ..Default::default()
        }
    }

    fn commit(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(t) = self.transform(ctx) else {
            return self.output(ctx);
        };
        let commit = match self.mode {
            Mode::Copy => copy_ops(ctx.model, &self.picked, t),
            _ => change_ops(ctx.model, &self.picked, t),
        };
        let mut out = self.output(ctx);
        out.commit = commit;
        out.commit_name = self.mode.name();
        out.done = true;
        out
    }
}

/// Every reference of a relation.
fn refs(c: &Constraint) -> Vec<GeoRef> {
    [Some(c.first), c.second, c.third]
        .into_iter()
        .flatten()
        .collect()
}

/// What a turn does to a relation among the curves turned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turned {
    /// Nothing it reads: moved or scaled, or a length or an angle in space.
    Not,
    /// Turned in the plane it is read on, by so many quarter turns (`None`:
    /// not a whole number of them).
    InPlane(Option<i64>),
    /// Turned out of the plane it is read on (a 3D sketch's): it goes.
    OffPlane,
}

/// What becomes of a relation among the curves changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fate {
    Keeps,
    Goes,
    /// Horizontal for vertical, or the other way, after a quarter turn.
    Swaps(ConstraintKind),
}

/// A turn keeps a horizontal or vertical relation so (or swaps it, a
/// quarter turn), else it goes, with angles to the axes and horizontal or
/// vertical distances; out of its plane, whatever it reads there goes.
pub(crate) fn fate(c: &Constraint, turned: Turned) -> Fate {
    let q = match turned {
        Turned::Not => return Fate::Keeps,
        Turned::OffPlane => return Fate::Goes,
        Turned::InPlane(q) => q,
    };
    match (c.kind, q) {
        (ConstraintKind::Horizontal | ConstraintKind::Vertical, Some(0 | 2)) => Fate::Keeps,
        (ConstraintKind::Horizontal, Some(_)) => Fate::Swaps(ConstraintKind::Vertical),
        (ConstraintKind::Vertical, Some(_)) => Fate::Swaps(ConstraintKind::Horizontal),
        (ConstraintKind::Horizontal | ConstraintKind::Vertical, None) => Fate::Goes,
        (ConstraintKind::DistanceX | ConstraintKind::DistanceY, q) if q != Some(0) => Fate::Goes,
        (ConstraintKind::Angle, _) if c.second.is_none() => Fate::Goes,
        _ => Fate::Keeps,
    }
}

/// How many quarter turns `angle` (radians) is, if a whole number of them.
pub(crate) fn quarter(angle: f64) -> Option<i64> {
    let q = (angle / (PI / 2.0)).round();
    ((angle - q * PI / 2.0).abs() < 1e-9).then_some((q as i64).rem_euclid(4))
}

/// The relations' side of curves changed in place.
pub(crate) struct Changed {
    /// The curves picked, with what each keeps for itself.
    pub picked: Vec<GeoId>,
    /// The relations that go (highest first), then the dimensions scaled.
    pub ops: Vec<SketchOp>,
    /// The relations swapped: the new one's kind, what it holds and what
    /// it was read on (a 3D sketch's plane).
    pub swaps: Vec<(ConstraintKind, GeoRef, Option<GeoRef>)>,
}

/// What becomes of the relations when `picked` are moved, turned
/// (`turned`, each relation's) or scaled by `factor` in place: relations
/// to what stays go, those among them as [`fate`] says, a scaling scales
/// the dimensioned lengths among them. A pattern's original takes its
/// copies and its step along (`pattern::followers`). Shared by a sketch's
/// Move, Rotate and Scale Entities and a 3D sketch's
/// ([`crate::space_transform`]).
pub(crate) fn relations_changed(
    model: &SketchModel,
    picked: &[GeoId],
    turned: impl Fn(&Constraint) -> Turned,
    factor: Option<f64>,
) -> Changed {
    // what a curve keeps for itself goes with it (its control points' circles
    // and knots' points, its polygon, an ellipse's axes and foci): left where
    // they were they hold it back
    let mut picked: Vec<GeoId> = picked.to_vec();
    for geo in picked.clone() {
        for part in crate::control_points::family(&model.state, geo) {
            if !picked.contains(&part) {
                picked.push(part);
            }
        }
    }
    let inside = |r: &GeoRef| picked.contains(&r.geo);
    // an original's pattern follows it: its copies' ties
    // and its step's relations stay, the solver moving them after it
    let followers = super::pattern::followers(model, &picked);
    // the plane a 3D sketch's relation is read on stays with it
    let kept = |r: &GeoRef| inside(r) || followers.contains(&r.geo) || r.geo.as_plane().is_some();
    let mut delete: Vec<ConstraintId> = vec![];
    let mut swap: Vec<(ConstraintId, ConstraintKind, GeoRef, Option<GeoRef>)> = vec![];
    let mut datums: Vec<(ConstraintId, f64)> = vec![];
    for c in &model.state.constraints {
        if model.is_lock(c) || model.is_internal_constraint(c) {
            continue;
        }
        let rs = refs(c);
        if !rs.iter().any(inside) {
            continue;
        }
        let all_in = rs.iter().all(kept);
        // a fix holds still what is moved: it goes
        if !all_in || c.kind == ConstraintKind::Fix {
            delete.push(c.id);
            continue;
        }
        match fate(c, turned(c)) {
            Fate::Keeps => {}
            Fate::Goes => delete.push(c.id),
            Fate::Swaps(other) => swap.push((c.id, other, c.first, c.third)),
        }
        if let Some(factor) = factor
            && matches!(
                c.kind,
                ConstraintKind::Distance
                    | ConstraintKind::DistanceX
                    | ConstraintKind::DistanceY
                    | ConstraintKind::Radius
                    | ConstraintKind::Diameter
            )
            && c.driving
            && let Some(v) = c.value
        {
            datums.push((c.id, v * factor));
        }
    }
    // highest first, as deletions renumber what follows
    let mut gone: Vec<ConstraintId> = delete
        .iter()
        .copied()
        .chain(swap.iter().map(|s| s.0))
        .collect();
    gone.sort_by(|a, b| b.cmp(a));
    gone.dedup();
    // the relations go (highest first), then the scaled dimensions by
    // their ids after that
    let renumbered =
        |id: ConstraintId| ConstraintId(id.0 - gone.iter().filter(|g| g.0 < id.0).count() as u32);
    let scaled: Vec<SketchOp> = datums
        .into_iter()
        .filter(|(id, _)| !gone.contains(id))
        .map(|(id, value)| SketchOp::SetDatum {
            constraint: renumbered(id),
            value,
        })
        .collect();
    let mut ops: Vec<SketchOp> = gone
        .iter()
        .map(|id| SketchOp::DeleteConstraint { constraint: *id })
        .collect();
    ops.extend(scaled);
    Changed {
        picked,
        ops,
        swaps: swap
            .into_iter()
            .map(|(_, kind, first, on)| (kind, first, on))
            .collect(),
    }
}

/// Moved, turned or scaled in place: relations to what stays go, a turn
/// keeps or swaps horizontal and vertical (else they go, with angles to
/// the axes and horizontal or vertical distances), a scaling scales the
/// dimensioned lengths among them ([`relations_changed`]).
pub fn change_ops(model: &SketchModel, picked: &[GeoId], t: Transform) -> Vec<SketchOp> {
    // a text or a copy of a template whole: its base point
    // moved, the entity turned or scaled with it, never a curve of it alone
    let mut entities: Vec<&cad_protocol::sketch::SketchEntity> = vec![];
    let mut plain: Vec<GeoId> = vec![];
    for g in picked {
        match model.entity_of(*g) {
            Some(e) if !entities.iter().any(|x| x.id == e.id) => {
                entities.push(e);
                // its box points too, for what holds them to what stays;
                // they follow the base point, never set themselves
                plain.push(e.base);
                plain.extend(e.points.iter().map(|p| p.geo));
            }
            Some(_) => {}
            None => plain.push(*g),
        }
    }
    let picked = plain.as_slice();
    let turned = |_: &Constraint| match t {
        Transform::Rotate { angle, .. } => Turned::InPlane(quarter(angle)),
        _ => Turned::Not,
    };
    let factor = match t {
        Transform::Scale { factor, .. } => Some(factor),
        _ => None,
    };
    let changed = relations_changed(model, picked, turned, factor);
    let mut ops: Vec<SketchOp> = vec![];
    // a control point's circle: its radius is the point's weight, no size
    let weight_of = |geo: GeoId| {
        model.state.constraints.iter().any(|c| {
            c.kind == ConstraintKind::InternalAlignment
                && c.first.geo == geo
                && c.first.pos == cad_protocol::sketch::PointPos::Mid
        })
    };
    for geo in &changed.picked {
        if model.entity_of(*geo).is_some_and(|e| e.base != *geo) {
            continue;
        }
        if let Some(item) = model.geometry(*geo) {
            let mut geometry = t.apply(&item.geometry);
            if let (
                Geometry::Circle { radius, .. },
                cad_protocol::sketch::Geometry::Circle { radius: was, .. },
            ) = (&mut geometry, &item.geometry)
                && weight_of(*geo)
            {
                *radius = *was;
            }
            ops.push(SketchOp::SetGeometry {
                geo: *geo,
                geometry,
            });
        }
    }
    ops.extend(changed.ops);
    for (kind, first, _) in changed.swaps {
        ops.push(crate::autoconstrain::constraint(kind, &[first], None));
    }
    for e in entities {
        let (rotation, scale) = match t {
            Transform::Rotate { angle, .. } => (Some(e.rotation + angle.to_degrees()), None),
            Transform::Scale { factor, .. } => (None, Some(e.scale * factor)),
            Transform::Move(_) => continue,
        };
        ops.push(SketchOp::SetEntity {
            id: e.id,
            // a text's height is its capitals' as shown: scaled with it
            source: match t {
                Transform::Scale { factor, .. } => crate::clipboard::text_scaled(&e.source, factor),
                _ => None,
            },
            local: None,
            bounds: None,
            rotation,
            scale,
            free_scale: None,
            copy: None,
            construction: vec![],
            was: None,
        });
    }
    ops
}

/// Copied: the copies, and the relations and dimensions among them, as
/// ⌘C and ⌘V copy them (`crate::clipboard`), moved, turned or scaled.
pub fn copy_ops(model: &SketchModel, picked: &[GeoId], t: Transform) -> Vec<SketchOp> {
    crate::clipboard::Clip::of(model, picked)
        .map(|clip| clip.transformed(t).paste_ops())
        .unwrap_or_default()
}

impl SketchTool for TransformTool {
    fn id(&self) -> &'static str {
        match self.mode {
            Mode::Move => "sketch.move",
            Mode::Copy => "sketch.copy",
            Mode::Rotate => "sketch.rotate",
            Mode::Scale => "sketch.scale",
        }
    }

    fn busy(&self) -> bool {
        !self.picked.is_empty()
    }

    fn takes_selection(&self) -> bool {
        true
    }

    /// While picking, the curve a click takes in or out; then clicks
    /// place points (the snap shows where).
    fn takes_at(&self, p: Point2, ctx: &ToolContext<'_>) -> Option<SketchItem> {
        (!self.placing)
            .then(|| curve_at(ctx, p))
            .flatten()
            .map(|geo| SketchItem::Edge { geo })
    }

    fn begin_with(&mut self, selection: &[SketchItem]) {
        for item in selection {
            let geo = match item {
                SketchItem::Edge { geo } | SketchItem::Point { geo, .. } => *geo,
                SketchItem::Constraint { .. } => continue,
            };
            if geo.0 >= 0 && !self.picked.contains(&geo) {
                self.picked.push(geo);
            }
        }
        self.placing = !self.picked.is_empty();
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                if !self.placing {
                    if let Some(geo) = curve_at(ctx, p) {
                        match self.picked.iter().position(|g| *g == geo) {
                            Some(i) => {
                                self.picked.remove(i);
                            }
                            None => self.picked.push(geo),
                        }
                    }
                    return self.output(ctx);
                }
                let snap = ctx.snapper().snap(
                    p,
                    &self.base.map(|b| vec![b.point]).unwrap_or_default(),
                    &[],
                );
                match (self.mode, self.base, self.reference) {
                    (_, None, _) => {
                        self.base = Some(Anchor {
                            point: snap.point,
                            snap,
                        });
                        self.output(ctx)
                    }
                    (Mode::Rotate | Mode::Scale, Some(_), None) if self.typed[0].is_none() => {
                        self.reference = Some(snap.point);
                        self.output(ctx)
                    }
                    _ => self.commit(ctx),
                }
            }
            ToolEvent::SetField { index, value } => {
                if index < 2 {
                    self.typed[index] = value;
                }
                self.output(ctx)
            }
            ToolEvent::Confirm | ToolEvent::Finish => {
                if !self.placing {
                    self.placing = !self.picked.is_empty();
                    return self.output(ctx);
                }
                if self.base.is_some() && (self.typed[0].is_some() || self.typed[1].is_some()) {
                    return self.commit(ctx);
                }
                self.output(ctx)
            }
            ToolEvent::Cancel => {
                let was = self.busy();
                *self = Self::new(self.mode);
                let mut out = self.output(ctx);
                out.done = !was;
                out
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::test_support::{added, ctx};
    use cad_protocol::sketch::{Geometry, GeometryItem, PointPos, SketchState};

    /// A horizontal line from the origin with its length dimensioned, and
    /// a line apart.
    fn model() -> SketchModel {
        let line = |id, a, b| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start: a, end: b },
            construction: false,
        };
        let c = |id, kind, first, second, value| Constraint {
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
        SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [20.0, 0.0], [20.0, 5.0]),
            ],
            constraints: vec![
                c(
                    0,
                    ConstraintKind::Coincident,
                    GeoRef {
                        geo: GeoId(0),
                        pos: PointPos::Start,
                    },
                    Some(crate::autoconstrain::origin()),
                    None,
                ),
                c(
                    1,
                    ConstraintKind::Horizontal,
                    crate::autoconstrain::edge(GeoId(0)),
                    None,
                    None,
                ),
                c(
                    2,
                    ConstraintKind::Distance,
                    crate::autoconstrain::edge(GeoId(0)),
                    None,
                    Some(10.0),
                ),
            ],
            ..Default::default()
        })
    }

    #[test]
    fn moved_it_lets_go_of_the_origin_and_keeps_its_own() {
        let m = model();
        let c = ctx(&m);
        let mut t = TransformTool::new(Mode::Move);
        t.begin_with(&[SketchItem::Edge { geo: GeoId(0) }]);
        t.handle(ToolEvent::Click([5.0, 5.0]), &c);
        let out = t.handle(ToolEvent::Click([8.0, 9.0]), &c);
        assert_eq!(
            out.commit,
            vec![
                SketchOp::SetGeometry {
                    geo: GeoId(0),
                    geometry: Geometry::Line {
                        start: [3.0, 4.0],
                        end: [13.0, 4.0]
                    }
                },
                SketchOp::DeleteConstraint {
                    constraint: ConstraintId(0)
                },
            ]
        );
        assert!(out.done);
    }

    #[test]
    fn a_quarter_turn_swaps_horizontal_for_vertical_and_scaling_scales_lengths() {
        let m = model();
        let ops = change_ops(
            &m,
            &[GeoId(0)],
            Transform::Rotate {
                about: [0.0, 0.0],
                angle: PI / 2.0,
            },
        );
        assert!(ops.contains(&SketchOp::DeleteConstraint {
            constraint: ConstraintId(1)
        }));
        assert!(ops.iter().any(|op| matches!(
            op,
            SketchOp::AddConstraint {
                kind: ConstraintKind::Vertical,
                ..
            }
        )));
        let ops = change_ops(
            &m,
            &[GeoId(0)],
            Transform::Scale {
                about: [0.0, 0.0],
                factor: 2.0,
            },
        );
        // the origin's coincident (id 0) goes first: the length is id 1 then
        assert!(ops.contains(&SketchOp::SetDatum {
            constraint: ConstraintId(1),
            value: 20.0
        }));
    }

    #[test]
    fn a_copy_takes_its_relations_along() {
        let m = model();
        let c = ctx(&m);
        let mut t = TransformTool::new(Mode::Copy);
        // picked once it runs, then Enter
        t.handle(ToolEvent::Click([5.0, 0.0]), &c);
        t.handle(ToolEvent::Confirm, &c);
        t.handle(ToolEvent::Click([0.0, 0.0]), &c);
        let out = t.handle(ToolEvent::Click([0.0, 30.0]), &c);
        assert_eq!(
            added(&out.commit),
            vec![Geometry::Line {
                start: [0.0, 30.0],
                end: [10.0, 30.0]
            }]
        );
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
            [ConstraintKind::Horizontal, ConstraintKind::Distance]
        );
    }
}
