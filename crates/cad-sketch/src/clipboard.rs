//! Cut, Copy and Paste of a sketch's curves: ⌘C keeps the curves and points selected with the
//! relations and dimensions among them, as data of their own free of the
//! sketch's ids, and ⌘V adds them back where they were, to the same sketch
//! or another (a drawing's too), as one batch of `add_geometry` and
//! `add_constraint` ops whose relations name the new curves by their
//! pending ids. Copy Entities copies through it too ([`Clip::transformed`]).
//!
//! What goes with a curve goes with it: an ellipse's axes and foci, held to
//! it as they were; a spline's control points and its control polygon's
//! legs, shown again on the copy (`show_control_points`: the engine keeps
//! them, and the relations that hold them carry what the protocol does
//! not). What is left behind keeps
//! its relations: those to the origin and the axes, the model, other
//! sketches and curves not copied stay with the original, as do fixes and
//! what holds projected geometry to the model. A dimension keeps its value
//! and where its label sits; one bound to the part's variables comes as its
//! value. A text or a copy of a template comes whole: its
//! words or its template and values, its curves and its place, pasted as a
//! new entity; a template's kept copy with it, so it pastes into any sketch.

use crate::edit::Transform;
use crate::model::SketchModel;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, DimLabel, EntitySource, GeoId, GeoRef, Geometry,
    GeometryItem, Point2, PointPos, SketchOp, TemplateCopy, pending_geo,
};
use std::collections::{HashMap, HashSet};

/// What ⌘C keeps of a sketch.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    /// The copies, in the sketch's order, each curve's ellipse axes and
    /// foci after it; a copy's `id` is its index here.
    pub geometry: Vec<GeometryItem>,
    /// Relations and dimensions among them, naming them by index.
    pub constraints: Vec<Constraint>,
    /// The copies (by index) that go with a curve (an ellipse's axes and
    /// foci): pasted, the others are selected.
    pub parts: Vec<usize>,
    /// The splines (by index) whose control points showed.
    pub control_points: Vec<usize>,
    /// Each copy's original in the sketch, by index (a pattern ties its
    /// copies to them).
    pub from: Vec<GeoId>,
    /// The texts and copies of templates taken whole.
    pub entities: Vec<ClipEntity>,
}

/// A text's source with its height, its capitals' as shown, scaled by
/// `factor`; none for anything else.
pub fn text_scaled(source: &EntitySource, factor: f64) -> Option<EntitySource> {
    match source {
        EntitySource::Text {
            words,
            font,
            style,
            height,
        } => Some(EntitySource::Text {
            words: words.clone(),
            font: font.clone(),
            style: style.clone(),
            height: height * factor,
        }),
        EntitySource::Template { .. } => None,
    }
}

/// A sketch entity as ⌘C keeps it: what an `add_entity` puts it down with.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipEntity {
    pub source: EntitySource,
    pub local: Vec<Geometry>,
    pub bounds: [Point2; 2],
    /// Where its base point is.
    pub at: Point2,
    pub rotation: f64,
    pub scale: f64,
    pub free_scale: bool,
    /// A template's kept copy, for a sketch that has none.
    pub copy: Option<Box<TemplateCopy>>,
    /// Which of `local` are construction, by their places in it.
    pub construction: Vec<u32>,
}

impl Clip {
    /// The sketch's own curves and points among `picked`, with what goes
    /// with them and the relations among them; `None` when none of them
    /// is the sketch's own (the axes, the model's edges, another sketch's
    /// curves, a control point alone).
    pub fn of(model: &SketchModel, picked: &[GeoId]) -> Option<Clip> {
        let is_ellipse = |g: GeoId| {
            model.geometry(g).is_some_and(|i| {
                matches!(
                    i.geometry,
                    Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. }
                )
            })
        };
        // One pass over the relations for what each curve holds (its parts)
        // and what is the engine's: a whole big sketch selected is
        // thousands of curves, and asking the model's `is_curve_part` or
        // `is_internal_constraint` of each walks every relation each time.
        let mut held: HashMap<GeoId, Vec<GeoId>> = HashMap::new();
        let mut parts: HashSet<GeoId> = HashSet::new();
        let mut internal: HashSet<GeoId> = HashSet::new();
        for c in &model.state.constraints {
            if c.kind != ConstraintKind::InternalAlignment {
                continue;
            }
            parts.insert(c.first.geo);
            let curve = c.second.map(|s| s.geo);
            // an ellipse's axes are lines of their own, not internal
            if !(c.first.pos == PointPos::None && curve.is_some_and(is_ellipse)) {
                internal.insert(c.first.geo);
            }
            if let Some(curve) = curve {
                held.entry(curve).or_default().push(c.first.geo);
            }
        }
        // a control polygon's legs come again with the control points
        // shown on the copy: never copied themselves
        parts.extend(model.control_legs().keys().copied());
        // an entity whole, by any of its curves or points, once
        let mut entities: Vec<ClipEntity> = vec![];
        let mut taken: HashSet<u32> = HashSet::new();
        for g in picked {
            let Some(e) = model.entity_of(*g) else {
                continue;
            };
            if !taken.insert(e.id) {
                continue;
            }
            let Some(at) = model.point(e.base, PointPos::Start) else {
                continue;
            };
            let copy = match &e.source {
                EntitySource::Template { key, .. } => {
                    model.state.templates.get(key).cloned().map(Box::new)
                }
                EntitySource::Text { .. } => None,
            };
            entities.push(ClipEntity {
                source: e.source.clone(),
                local: e.local.clone(),
                bounds: e.bounds,
                at,
                rotation: e.rotation,
                scale: e.scale,
                free_scale: e.free_scale,
                copy,
                construction: (0u32..)
                    .zip(&e.curves)
                    .filter(|(_, g)| model.geometry(**g).is_some_and(|g| g.construction))
                    .map(|(k, _)| k)
                    .collect(),
            });
        }
        let mut curves: Vec<GeoId> = picked
            .iter()
            .copied()
            .filter(|g| {
                g.0 >= 0
                    && model.geometry(*g).is_some()
                    && !parts.contains(g)
                    && model.entity_of(*g).is_none()
            })
            .collect();
        // an offset's round absorbed into a corner is nothing to pick: it is
        // copied with its offset, to come back there too
        let dots: HashSet<GeoId> = if model.state.geometry.iter().any(|g| g.geometry.is_dot()) {
            let picked: HashSet<GeoId> = curves.iter().copied().collect();
            model
                .state
                .constraints
                .iter()
                .filter(|c| c.kind == ConstraintKind::Offset)
                .filter(|c| {
                    picked.contains(&c.first.geo)
                        && c.third.is_some_and(|t| picked.contains(&t.geo))
                })
                .filter_map(|c| c.second.map(|s| s.geo))
                .filter(|g| model.is_absorbed(*g))
                .collect()
        } else {
            HashSet::new()
        };
        curves.extend(&dots);
        curves.sort();
        curves.dedup();
        if curves.is_empty() && entities.is_empty() {
            return None;
        }
        let mut clip = Clip {
            geometry: vec![],
            constraints: vec![],
            parts: vec![],
            control_points: vec![],
            from: vec![],
            entities,
        };
        let mut index: HashMap<GeoId, usize> = HashMap::new();
        let add = |clip: &mut Clip, index: &mut HashMap<GeoId, usize>, geo: GeoId| {
            let item = model.geometry(geo)?;
            let at = clip.geometry.len();
            clip.geometry.push(GeometryItem {
                id: GeoId(at as i32),
                ..item.clone()
            });
            clip.from.push(geo);
            index.insert(geo, at);
            Some(at)
        };
        for curve in curves {
            let Some(at) = add(&mut clip, &mut index, curve) else {
                continue;
            };
            if dots.contains(&curve) {
                clip.parts.push(at);
            }
            let parts = held.get(&curve).map(Vec::as_slice).unwrap_or_default();
            if is_ellipse(curve) {
                for part in parts {
                    if let Some(p) = add(&mut clip, &mut index, *part) {
                        clip.parts.push(p);
                    }
                }
            } else if !parts.is_empty() {
                clip.control_points.push(at);
            }
        }
        let map = |r: GeoRef| {
            // the plane a 3D sketch's relation is read on stays as it is
            if r.geo.as_plane().is_some() {
                return Some(r);
            }
            index.get(&r.geo).map(|i| GeoRef {
                geo: GeoId(*i as i32),
                pos: r.pos,
            })
        };
        for c in &model.state.constraints {
            // every reference copied, else it stays behind with the one
            // left
            let Some(first) = map(c.first) else { continue };
            let second = match c.second.map(map) {
                Some(None) => continue,
                r => r.flatten(),
            };
            let third = match c.third.map(map) {
                Some(None) => continue,
                r => r.flatten(),
            };
            // the engine's: a spline's control points (shown again on the
            // copy), not an ellipse's axes and foci (held as they were)
            let engines = match c.kind {
                ConstraintKind::InternalAlignment => !c.second.is_some_and(|s| is_ellipse(s.geo)),
                ConstraintKind::Equal | ConstraintKind::Other => [Some(c.first), c.second, c.third]
                    .into_iter()
                    .flatten()
                    .all(|r| internal.contains(&r.geo)),
                _ => false,
            };
            if engines
                || !c.active
                || c.kind == ConstraintKind::Fix
                || model.is_lock(c)
                // a point's distance across or up from the origin measures
                // from what stays
                || (matches!(c.kind, ConstraintKind::DistanceX | ConstraintKind::DistanceY)
                    && c.second.is_none())
            {
                continue;
            }
            clip.constraints.push(Constraint {
                id: ConstraintId(clip.constraints.len() as u32),
                first,
                second,
                third,
                name: None,
                expression: None,
                ..c.clone()
            });
        }
        Some(clip)
    }

    /// How many curves and points the user copied (not counting what
    /// goes with them).
    pub fn len(&self) -> usize {
        self.geometry.len() - self.parts.len() + self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Moved, turned or scaled by `t` (Copy Entities): a scaling scales
    /// the lengths dimensioned among them.
    pub fn transformed(mut self, t: Transform) -> Clip {
        for g in &mut self.geometry {
            g.geometry = t.apply(&g.geometry);
        }
        // an entity's base point goes where the transform takes it, the
        // entity turned or scaled with it
        for e in &mut self.entities {
            e.at = t.point(e.at);
            match t {
                Transform::Rotate { angle, .. } => e.rotation += angle.to_degrees(),
                Transform::Scale { factor, .. } => {
                    e.scale *= factor;
                    if let Some(s) = text_scaled(&e.source, factor) {
                        e.source = s;
                    }
                }
                Transform::Move(_) => {}
            }
        }
        if let Transform::Scale { factor, .. } = t {
            for c in &mut self.constraints {
                if c.kind != ConstraintKind::Angle
                    && let Some(v) = &mut c.value
                {
                    *v *= factor;
                }
            }
        }
        self
    }

    /// The batch that adds it to a sketch: the copies, then the relations
    /// among them by their pending ids, then the control points shown.
    /// The engine replies with the new curves and relations in this order.
    pub fn paste_ops(&self) -> Vec<SketchOp> {
        let pending = |r: GeoRef| GeoRef {
            geo: pending_geo(r.geo.0 as usize),
            pos: r.pos,
        };
        let mut ops: Vec<SketchOp> = self
            .geometry
            .iter()
            .map(|g| SketchOp::AddGeometry {
                geometry: g.geometry.clone(),
                construction: g.construction,
            })
            .collect();
        ops.extend(self.constraints.iter().map(|c| SketchOp::AddConstraint {
            kind: c.kind,
            first: pending(c.first),
            second: c.second.map(pending),
            // a plane is a 3D sketch's ([`crate::space_transform::copy_ops`])
            third: c.third.filter(|r| r.geo.as_plane().is_none()).map(pending),
            value: c.value,
            driving: c.driving,
            picked_first: None,
        }));
        ops.extend(
            self.control_points
                .iter()
                .map(|i| SketchOp::ShowControlPoints {
                    geo: pending_geo(*i),
                }),
        );
        // the entities after the curves, so the curves' pending ids stand
        ops.extend(self.entities.iter().map(|e| SketchOp::AddEntity {
            source: e.source.clone(),
            local: e.local.clone(),
            bounds: e.bounds,
            at: e.at,
            rotation: e.rotation,
            scale: e.scale,
            free_scale: e.free_scale,
            copy: e.copy.clone(),
            construction: e.construction.clone(),
        }));
        ops
    }

    /// Where each pasted dimension's label goes, by the new relations'
    /// ids (`new` the engine's reply, in [`Self::paste_ops`]' order): put
    /// where the original's was, once the engine has made them.
    pub fn labels(&self, new: &[ConstraintId]) -> Vec<SketchOp> {
        self.constraints
            .iter()
            .zip(new)
            .filter_map(|(c, id)| {
                let label: DimLabel = c.label?;
                Some(SketchOp::SetLabel {
                    constraint: *id,
                    label,
                })
            })
            .collect()
    }

    /// Of the new curves the engine made (`new`, in [`Self::paste_ops`]'
    /// order), those the user copied, to select.
    pub fn picked<'a>(&'a self, new: &'a [GeoId]) -> impl Iterator<Item = GeoId> + 'a {
        new.iter()
            .take(self.geometry.len())
            .enumerate()
            .filter(|(i, _)| !self.parts.contains(i))
            .map(|(_, g)| *g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autoconstrain::{edge, origin};
    use cad_protocol::sketch::SketchState;

    fn c(id: u32, kind: ConstraintKind, first: GeoRef, second: Option<GeoRef>) -> Constraint {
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

    fn at(geo: i32, pos: PointPos) -> GeoRef {
        GeoRef {
            geo: GeoId(geo),
            pos,
        }
    }

    fn line(id: i32, start: [f64; 2], end: [f64; 2]) -> GeometryItem {
        GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        }
    }

    /// Two lines joined at a corner, the first from the origin and its
    /// length dimensioned (its label placed), the second fixed; a third
    /// line apart, tangent to nothing, equal to the first; an ellipse with
    /// its axes and foci.
    fn model() -> SketchModel {
        let mut length = c(2, ConstraintKind::Distance, edge(GeoId(0)), None);
        length.value = Some(10.0);
        length.label = Some(DimLabel {
            distance: 4.0,
            position: 0.5,
        });
        length.expression = Some("=width".into());
        let mut across = c(5, ConstraintKind::DistanceX, at(1, PointPos::End), None);
        across.value = Some(10.0);
        let ellipse = GeometryItem {
            id: GeoId(3),
            geometry: Geometry::Ellipse {
                center: [40.0, 0.0],
                major_radius: 6.0,
                minor_radius: 3.0,
                angle: 0.0,
            },
            construction: false,
        };
        let point = |id, x: f64| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Point { at: [x, 0.0] },
            construction: true,
        };
        let held = |id, geo, pos| {
            c(
                id,
                ConstraintKind::InternalAlignment,
                at(geo, pos),
                Some(edge(GeoId(3))),
            )
        };
        SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [10.0, 0.0], [10.0, 5.0]),
                line(2, [20.0, 0.0], [30.0, 0.0]),
                ellipse,
                GeometryItem {
                    construction: true,
                    ..line(4, [34.0, 0.0], [46.0, 0.0])
                },
                GeometryItem {
                    construction: true,
                    ..line(5, [40.0, -3.0], [40.0, 3.0])
                },
                point(6, 34.8),
                point(7, 45.2),
            ],
            constraints: vec![
                c(
                    0,
                    ConstraintKind::Coincident,
                    at(0, PointPos::Start),
                    Some(origin()),
                ),
                c(
                    1,
                    ConstraintKind::Coincident,
                    at(0, PointPos::End),
                    Some(at(1, PointPos::Start)),
                ),
                length,
                c(3, ConstraintKind::Fix, edge(GeoId(1)), None),
                c(
                    4,
                    ConstraintKind::Equal,
                    edge(GeoId(2)),
                    Some(edge(GeoId(0))),
                ),
                across,
                held(6, 4, PointPos::None),
                held(7, 5, PointPos::None),
                held(8, 6, PointPos::Start),
                held(9, 7, PointPos::Start),
            ],
            ..Default::default()
        })
    }

    fn kinds(clip: &Clip) -> Vec<ConstraintKind> {
        clip.constraints.iter().map(|c| c.kind).collect()
    }

    #[test]
    fn a_copy_keeps_the_relations_among_what_it_takes() {
        let m = model();
        let clip = Clip::of(&m, &[GeoId(1), GeoId(0)]).unwrap();
        assert_eq!(clip.len(), 2);
        // the origin's coincident, the fix, the distance from the origin
        // and the equal to the line left behind stay behind
        assert_eq!(
            kinds(&clip),
            [ConstraintKind::Coincident, ConstraintKind::Distance]
        );
        let length = &clip.constraints[1];
        assert_eq!(length.first, edge(GeoId(0)));
        assert_eq!(length.value, Some(10.0));
        assert!(length.label.is_some());
        assert_eq!(
            length.expression, None,
            "a bound dimension comes as its value"
        );
        let ops = clip.paste_ops();
        assert_eq!(
            ops[2],
            SketchOp::AddConstraint {
                kind: ConstraintKind::Coincident,
                first: GeoRef {
                    geo: pending_geo(0),
                    pos: PointPos::End
                },
                second: Some(GeoRef {
                    geo: pending_geo(1),
                    pos: PointPos::Start
                }),
                third: None,
                value: None,
                driving: true,
                picked_first: None,
            }
        );
        assert_eq!(ops.len(), 4);
        // the labels go where they were once the engine has the copies
        assert_eq!(
            clip.labels(&[ConstraintId(20), ConstraintId(21)]),
            vec![SketchOp::SetLabel {
                constraint: ConstraintId(21),
                label: DimLabel {
                    distance: 4.0,
                    position: 0.5
                }
            }]
        );
        // with the line it was equal to, the equal comes too
        let clip = Clip::of(&m, &[GeoId(0), GeoId(2)]).unwrap();
        assert!(kinds(&clip).contains(&ConstraintKind::Equal));
    }

    #[test]
    fn an_ellipse_brings_its_axes_and_nothing_copies_what_is_not_the_sketchs() {
        let m = model();
        // its axis picked with it is not copied twice
        let clip = Clip::of(&m, &[GeoId(3), GeoId(4)]).unwrap();
        assert_eq!(clip.geometry.len(), 5);
        assert_eq!(clip.parts, vec![1, 2, 3, 4]);
        assert_eq!(clip.len(), 1);
        assert_eq!(
            kinds(&clip),
            vec![ConstraintKind::InternalAlignment; 4],
            "held to the copy as to the original"
        );
        assert!(
            clip.constraints
                .iter()
                .all(|c| c.second == Some(edge(GeoId(0))))
        );
        let picked: Vec<GeoId> = clip
            .picked(&[GeoId(8), GeoId(9), GeoId(10), GeoId(11), GeoId(12)])
            .collect();
        assert_eq!(picked, vec![GeoId(8)]);
        // an axis alone, the origin and the model's are nothing to copy
        assert_eq!(Clip::of(&m, &[GeoId(4)]), None);
        assert_eq!(Clip::of(&m, &[GeoId::H_AXIS, GeoId(-3)]), None);
    }

    #[test]
    fn a_spline_shows_its_control_points_again() {
        let spline = GeometryItem {
            id: GeoId(0),
            geometry: Geometry::BSpline {
                poles: vec![[0.0, 0.0], [5.0, 5.0], [10.0, 0.0]],
                weights: vec![1.0; 3],
                knots: vec![0.0, 1.0],
                multiplicities: vec![3, 3],
                degree: 2,
                periodic: false,
            },
            construction: false,
        };
        let circle = |id, x: f64| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Circle {
                center: [x, 0.0],
                radius: 1.0,
            },
            construction: true,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![spline, circle(1, 0.0), circle(2, 10.0)],
            constraints: vec![
                c(
                    0,
                    ConstraintKind::InternalAlignment,
                    at(1, PointPos::Mid),
                    Some(edge(GeoId(0))),
                ),
                c(
                    1,
                    ConstraintKind::InternalAlignment,
                    at(2, PointPos::Mid),
                    Some(edge(GeoId(0))),
                ),
                c(
                    2,
                    ConstraintKind::Equal,
                    edge(GeoId(1)),
                    Some(edge(GeoId(2))),
                ),
            ],
            ..Default::default()
        });
        let all: Vec<GeoId> = (0..3).map(GeoId).collect();
        let clip = Clip::of(&m, &all).unwrap();
        assert_eq!(
            clip.geometry.len(),
            1,
            "the control points are the engine's"
        );
        assert!(clip.constraints.is_empty());
        assert_eq!(
            clip.paste_ops().last(),
            Some(&SketchOp::ShowControlPoints {
                geo: pending_geo(0)
            })
        );
    }

    #[test]
    fn a_scaled_copy_scales_its_lengths_not_its_angles() {
        let m = model();
        let clip = Clip::of(&m, &[GeoId(0)])
            .unwrap()
            .transformed(Transform::Scale {
                about: [0.0, 0.0],
                factor: 2.0,
            });
        assert_eq!(clip.constraints[0].value, Some(20.0));
        assert_eq!(
            clip.geometry[0].geometry,
            Geometry::Line {
                start: [0.0, 0.0],
                end: [20.0, 0.0]
            }
        );
    }
}
