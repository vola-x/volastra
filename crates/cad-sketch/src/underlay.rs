//! The model under a sketch, as the sketch refers to it. Drawing snaps to
//! the underlay ([`crate::snap`]) and the relation that snap stands for
//! names it by an underlay id ([`crate::model::underlay_id`]), which the
//! engine does not know. Before a batch goes out, [`resolve`] projects each
//! underlay element it refers to (`SketchOp::AddExternal`, as Project
//! Geometry does) and points the relation at the projection, so the
//! sketch follows the model when the model changes: "On Edge"
//! relations.

use crate::model::{SketchModel, underlay_index};
use cad_protocol::sketch::{GeoRef, SketchOp, pending_external};

/// `ops` with every reference to the underlay replaced by the external
/// that projects it, the projections first (one per element, in the order
/// they are referred to). Unchanged when nothing refers to the underlay.
pub fn resolve(model: &SketchModel, ops: Vec<SketchOp>) -> Vec<SketchOp> {
    let mut used: Vec<usize> = Vec::new();
    let mut rewrite = |r: &mut GeoRef| {
        if let Some(k) = underlay_index(r.geo) {
            let j = used.iter().position(|u| *u == k).unwrap_or_else(|| {
                used.push(k);
                used.len() - 1
            });
            r.geo = pending_external(j);
        }
    };
    let mut ops = ops;
    for op in &mut ops {
        if let SketchOp::AddConstraint {
            first,
            second,
            third,
            ..
        } = op
        {
            rewrite(first);
            second.as_mut().map(&mut rewrite);
            third.as_mut().map(&mut rewrite);
        }
        // a mirrored spline held about a line of the model
        if let SketchOp::HoldMirror { axis, .. } = op {
            let mut r = GeoRef {
                geo: *axis,
                pos: cad_protocol::sketch::PointPos::None,
            };
            rewrite(&mut r);
            *axis = r.geo;
        }
    }
    if used.is_empty() {
        return ops;
    }
    let mut out: Vec<SketchOp> = used
        .iter()
        .filter_map(|k| model.underlay().get(*k))
        .map(|item| SketchOp::AddExternal {
            object: item.source.object.clone(),
            element: item.source.element.clone(),
        })
        .collect();
    out.extend(ops);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autoconstrain::{at, constraint, edge};
    use crate::model::underlay_id;
    use cad_core::ids::{ElementKind, ElementName};
    use cad_protocol::methods::feature::ElementRef;
    use cad_protocol::sketch::{
        ConstraintKind, GeoId, Geometry, PointPos, UnderlayItem, pending_geo,
    };

    fn model() -> SketchModel {
        let mut m = SketchModel::default();
        let item = |element: ElementName| UnderlayItem {
            source: ElementRef {
                object: "Pad".into(),
                element,
            },
            geometry: Geometry::Point { at: [0.0, 0.0] },
            in_plane: true,
            crosses: false,
            space: None,
        };
        m.set_underlay(vec![
            item(ElementName::new(ElementKind::Vertex, 1)),
            item(ElementName::new(ElementKind::Edge, 4)),
            item(ElementName::new(ElementKind::Edge, 9)),
        ]);
        m
    }

    #[test]
    fn relations_to_the_model_project_it_first() {
        let m = model();
        let line = SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: [0.0, 0.0],
                end: [1.0, 1.0],
            },
            construction: false,
        };
        let me = |pos| at(pending_geo(0), pos);
        let ops = vec![
            line.clone(),
            constraint(
                ConstraintKind::Coincident,
                &[me(PointPos::Start), at(underlay_id(2), PointPos::Start)],
                None,
            ),
            constraint(
                ConstraintKind::PointOnCurve,
                &[me(PointPos::End), edge(underlay_id(1))],
                None,
            ),
            constraint(
                ConstraintKind::Coincident,
                &[me(PointPos::Mid), at(underlay_id(2), PointPos::Start)],
                None,
            ),
        ];
        let out = resolve(&m, ops);
        let projected = |index| SketchOp::AddExternal {
            object: "Pad".into(),
            element: ElementName::new(ElementKind::Edge, index),
        };
        assert_eq!(out[0], projected(9));
        assert_eq!(out[1], projected(4));
        assert_eq!(out[2], line);
        let second = |op: &SketchOp| match op {
            SketchOp::AddConstraint { second, .. } => second.unwrap().geo,
            _ => panic!("not a constraint"),
        };
        assert_eq!(second(&out[3]), pending_external(0));
        assert_eq!(second(&out[4]), pending_external(1));
        assert_eq!(second(&out[5]), pending_external(0), "projected once");
        assert_eq!(out.len(), 6);
    }

    #[test]
    fn batches_without_the_model_pass_through() {
        let ops = vec![constraint(
            ConstraintKind::Coincident,
            &[at(GeoId(0), PointPos::End), at(GeoId(-3), PointPos::Start)],
            None,
        )];
        assert_eq!(resolve(&model(), ops.clone()), ops);
    }
}
