//! On Plane (On Plane in a 3D sketch): the curves and points selected of a 3D
//! sketch, or of the Curves in Freeform, held on the reference plane or flat
//! face selected with them, a curve by every point that makes it (the
//! engine's `on_plane`). The plane is where it is when the relation is added;
//! a 3D sketch's planes follow nothing yet. A child module of `app_state`.

use super::*;
use cad_protocol::sketch::{ConstraintKind, GeoRef, PointPos, SketchOp, SpacePlane};
use cad_sketch::items::SketchItem;
use cad_words::ui::app_on_plane as words;

/// What the status bar says when there is no plane to hold to.
const NO_PLANE: cad_words::Msg = words::ON_PLANE_SELECT_A_PLANE_OR;

impl AppState {
    /// `constraint.on_plane`; `None` for any other command.
    pub(super) fn on_plane_command(&mut self, id: &str) -> Option<Result<(), cad_words::Text>> {
        (id == "constraint.on_plane").then(|| self.on_plane())
    }

    fn on_plane(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let plane = d.on_plane_target();
        let e = d
            .editor
            .as_mut()
            .filter(|e| e.space.is_some())
            .ok_or(cad_words::Text::from(words::ON_PLANE_IS_A_3D_SKETCHS))?;
        let picked: Vec<GeoRef> = e
            .selection
            .iter()
            .filter_map(|i| match *i {
                SketchItem::Edge { geo } if geo.0 >= 0 => Some(GeoRef {
                    geo,
                    pos: PointPos::None,
                }),
                SketchItem::Point { geo, pos } if geo.0 >= 0 => Some(GeoRef { geo, pos }),
                _ => None,
            })
            .collect();
        let plane = plane.ok_or(NO_PLANE)?;
        if picked.is_empty() {
            return Err(words::ON_PLANE_SELECT_THE_CURVES_OR.into());
        }
        let mut ops = vec![SketchOp::OnPlane { plane: Some(plane) }];
        ops.extend(picked.into_iter().map(|first| SketchOp::AddConstraint {
            kind: ConstraintKind::OnPlane,
            first,
            second: None,
            third: None,
            value: None,
            driving: true,
            picked_first: None,
        }));
        e.send_batch(words::ON_PLANE, ops, None);
        self.after_sketch_input();
        Ok(())
    }
}

impl OpenDocument {
    /// The plane On Plane holds to: a face of the model selected in the 3D
    /// sketch, else a reference plane or a flat face among the selection.
    fn on_plane_target(&self) -> Option<SpacePlane> {
        if let Some((object, element)) = self.space_face_selected()
            && let Some(p) = self.plane_to_hold(&object, Some(&element))
        {
            return Some(p);
        }
        let curves = self.free_curves();
        self.selection
            .items
            .iter()
            .filter(|i| Some(&i.object) != curves)
            .find_map(|i| self.plane_to_hold(&i.object, i.element.as_ref()))
    }

    /// The reference plane `object`, or its flat face `element`, as a plane
    /// a relation is read on.
    fn plane_to_hold(
        &self,
        object: &ObjectName,
        element: Option<&ElementName>,
    ) -> Option<SpacePlane> {
        let Some(element) = element else {
            let plane = self.plane_of(object)?;
            return Some(SpacePlane {
                object: Some(plane.name.clone()),
                label: plane.kept_label.clone(),
                frame: plane.frame,
            });
        };
        let (frame, true) = self.normal_frame_of(object, Some(element))? else {
            return None;
        };
        let body = self
            .body_of_face(object, element)
            .and_then(|b| self.body_by_name(b))
            .map(|b| b.label.clone());
        Some(SpacePlane {
            object: None,
            // kept in the sketch: English, `sketch_space::plane_shown` draws it
            label: body.map_or_else(
                || words::FACE.english().to_owned(),
                |b| cad_words::StepName::from(words::b_face(&b)).into(),
            ),
            frame: frame.map(|v| v.to_array()),
        })
    }
}
