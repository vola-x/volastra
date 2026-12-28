//! Per-geometry constraint state, for colouring (blue under-defined,
//! black fully defined, red over-defined). A redundant relation is no
//! fault (a sketch often holds one on purpose, so a later change
//! keeps a shape): what it ties is coloured by its freedom, as any
//! geometry.

use crate::model::SketchModel;
use cad_protocol::sketch::{GeoId, SolveStatus};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeometryState {
    FullyConstrained,
    UnderConstrained,
    /// Takes part in a conflicting constraint.
    Conflicting,
}

/// Classifies every geometry item. Conflicts win over the DOF-based states.
pub fn classify(model: &SketchModel) -> Vec<(GeoId, GeometryState)> {
    let report = &model.state.solve;
    let mut free: HashSet<GeoId> = report.free.iter().map(|r| r.geo).collect();
    // an entity's curves and box points are as free as it is: each moves with its base point, so any of them free
    // means it can move
    for e in &model.state.entities {
        let moves = free.contains(&e.base)
            || e.points.iter().any(|p| free.contains(&p.geo))
            || e.curves.iter().any(|g| free.contains(g));
        if moves {
            free.insert(e.base);
            free.extend(e.points.iter().map(|p| p.geo));
            free.extend(e.curves.iter().copied());
        }
    }
    let failed = matches!(report.status, SolveStatus::Failed | SolveStatus::Malformed);

    model
        .state
        .geometry
        .iter()
        .map(|g| {
            let mut state = if failed || free.contains(&g.id) {
                GeometryState::UnderConstrained
            } else {
                GeometryState::FullyConstrained
            };
            if model.in_conflict(g.id) {
                state = GeometryState::Conflicting;
            }
            (g.id, state)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{
        Constraint, ConstraintId, ConstraintKind, GeoRef, Geometry, GeometryItem, PointPos,
        SketchState, SolveReport,
    };

    #[test]
    fn free_params_make_under_constrained() {
        let state = SketchState {
            geometry: vec![
                GeometryItem {
                    id: GeoId(0),
                    geometry: Geometry::Point { at: [0.0, 0.0] },
                    construction: false,
                },
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Point { at: [1.0, 0.0] },
                    construction: false,
                },
            ],
            constraints: vec![Constraint {
                id: ConstraintId(0),
                kind: ConstraintKind::Fix,
                first: GeoRef {
                    geo: GeoId(1),
                    pos: PointPos::None,
                },
                second: None,
                third: None,
                value: None,
                name: None,
                driving: true,
                active: true,
                label: None,
                expression: None,
            }],
            external: vec![],
            external_links: vec![],
            solve: SolveReport {
                dof: 2,
                free: vec![GeoRef {
                    geo: GeoId(0),
                    pos: PointPos::Start,
                }],
                conflicting: vec![ConstraintId(0)],
                ..Default::default()
            },
            space: None,
            entities: Default::default(),
            templates: Default::default(),
        };
        let classes = classify(&SketchModel::new(state));
        assert_eq!(classes[0].1, GeometryState::UnderConstrained);
        assert_eq!(classes[1].1, GeometryState::Conflicting);
    }
}
