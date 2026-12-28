//! Draft while it runs (Neutral Plane
//! draft). GPUI-free. The neutral plane (a plane, or a flat face) and the
//! faces to draft are the op's; the angle is the tool's value, typed
//! (a handle turns the first face about where it meets the neutral plane). Clicks go into one box at a time,
//! as in every tool panel: the neutral plane's first, then the
//! faces'; a plane clicked (in the tree) is always the neutral plane.

use crate::feature_edit::FeatureTool;
use crate::feature_ops::Field;
use cad_words::ui::feature_draft as words;

use cad_protocol::methods::feature::ElementRef;
use cad_sketch::tools::FieldKind;

/// A draft running.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub faces: Vec<ElementRef>,
    pub neutral: Option<ElementRef>,
    /// Pulled the other way: the faces lean out instead of in.
    pub reversed: bool,
    /// A point on the line the first face leans about, once the kernel
    /// has it: the handle turns the face's middle about it.
    pub pivot: Option<glam::DVec3>,
}

pub fn waiting(d: &Draft) -> bool {
    d.faces.is_empty() || d.neutral.is_none()
}

pub fn fields(tool: &FeatureTool) -> Vec<Field> {
    vec![Field {
        label: words::DRAFT_ANGLE.text(),
        value: tool.value,
        kind: FieldKind::Angle,
        whole: false,
        path: Some("angle"),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_edit::{Request, Target};
    use crate::feature_ops::{Op, OpKind};
    use cad_core::ids::{ElementName, ObjectName};
    use cad_tools::{Element, FaceFacts, Pick};
    use glam::DVec3;

    fn r(o: &str, e: &str) -> ElementRef {
        ElementRef {
            object: o.into(),
            element: ElementName(e.into()),
        }
    }

    /// On its contract: the neutral plane first, then
    /// the faces, the prompt saying which; a plane clicked while the faces
    /// take clicks is the neutral plane all the same; built once it has
    /// both; its dot the first face's middle turned about where it meets
    /// the neutral plane (`gizmos`), once the engine has placed it.
    #[test]
    fn the_neutral_plane_first_then_the_faces() {
        let mut t = FeatureTool::start_op(
            OpKind::Draft,
            ObjectName::from("Part"),
            Target::Op,
            1.0,
            DVec3::new(0.0, 0.0, 10.0),
            DVec3::Y,
        );
        let o = crate::tool_bind::options_of(&t);
        t.contract = Some(crate::tool_model::OnContract::new(&cad_tools::DRAFT, &o));
        assert!(t.waiting());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select the neutral plane: a plane or a flat face")
        );
        let face = |e: &str| Pick::new(Element::Face(FaceFacts::found_flat(true)), "Part", e);
        let on = t.contract.as_mut().unwrap();
        on.toggle(&o, "neutral", face("Face5"));
        assert_eq!(on.active, Some("faces"), "clicks go on to the faces");
        on.toggle(&o, "faces", face("Face1"));
        on.toggle(&o, "faces", face("Face2"));
        on.toggle(&o, "faces", face("Face2"));
        let plane = Pick::whole(Element::Plane, "XY_Plane");
        let routed = cad_tools::DRAFT
            .route(&o, "faces", &plane.element)
            .expect("a plane is the neutral plane's");
        assert_eq!(routed.input, "neutral");
        on.toggle(&o, routed.input, plane);
        crate::tool_bind::sync(&mut t);
        t.rebuild();
        assert!(!t.waiting());
        // its call
        let built: Vec<cad_protocol::methods::feature::ToolCall> = t
            .take_requests()
            .into_iter()
            .filter_map(|q| match q {
                Request::Call { call, .. } => Some(call),
                _ => None,
            })
            .collect();
        let Some(c) = built.last() else {
            panic!("nothing built");
        };
        let named = |id: &str| -> Vec<ElementRef> {
            c.input(id)
                .iter()
                .map(|p| ElementRef {
                    object: p.object.clone(),
                    element: p.element.clone(),
                })
                .collect()
        };
        assert_eq!(named("faces"), vec![r("Part", "Face1")]);
        assert_eq!(named("neutral"), vec![r("XY_Plane", "")]);
        assert_eq!(c.param("angle"), Some(1.0), "not reversed: leaning in");
        assert_eq!(t.result_name(), "Draft");
        // its dot: a face's middle 10 above its hinge along x, leaning
        // about +y, a quarter turn over
        assert!(!t.has_handle(), "not placed by the engine yet");
        if let Some(Op::Draft(d)) = t.op.as_mut() {
            d.pivot = Some(DVec3::ZERO);
        }
        t.value = 90.0;
        assert!(t.has_handle());
        assert!((t.tip() - DVec3::new(10.0, 0.0, 0.0)).length() < 1e-9);
        // Reverse: its call's angle the other way
        if let Some(Op::Draft(d)) = t.op.as_mut() {
            d.reversed = true;
        }
        assert_eq!(
            crate::tool_bind::call_of(&t).and_then(|c| c.param("angle")),
            Some(-90.0)
        );
    }
}
