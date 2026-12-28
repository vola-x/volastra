//! Projected Curve while it runs (a sketch on a
//! sketch). GPUI-free. Its two sketches are
//! its contract's (`cad_tools::PROJECTED_CURVE`), picked, lit and
//! listed by the one panel; here, the spec they make. The curve is where
//! they cross, each swept square to its plane. Nothing to drag or type:
//! the view shows the curve the kernel made.

use crate::tool_words::Contact;
use cad_core::ids::ObjectName;
use cad_protocol::methods::feature::ElementRef;

/// A Projected Curve running.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Projected {
    pub sketches: Vec<ObjectName>,
}

pub fn waiting(p: &Projected) -> bool {
    p.sketches.len() < 2
}

/// One end of a Bridge Curve running: where it is, how it meets, on what.
#[derive(Clone, Debug, PartialEq)]
pub struct EndPick {
    pub at: Option<ElementRef>,
    pub contact: Contact,
    pub face: Option<ElementRef>,
    pub tension: f64,
}

/// A Bridge Curve running: what its two ends are is its
/// contract's, picked, lit and listed by the one panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Bridging {
    pub ends: [EndPick; 2],
}

impl Bridging {
    pub fn new() -> Self {
        let end = EndPick {
            at: None,
            contact: Contact::Contact,
            face: None,
            tension: 1.0,
        };
        Self {
            ends: [end.clone(), end],
        }
    }
}

impl Default for Bridging {
    fn default() -> Self {
        Self::new()
    }
}

pub fn bridge_waiting(b: &Bridging) -> bool {
    b.ends.iter().any(|e| e.at.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_edit::{FeatureTool, Target, ToolKind};
    use crate::feature_ops::{Op, OpKind};
    use cad_tools::{Element, Pick};
    use glam::DVec3;

    /// A tool of `kind` on its contract, `picks` in its boxes, as the app
    /// runs it.
    fn tool_on(kind: OpKind, picks: &[(&'static str, Pick)]) -> FeatureTool {
        let mut t =
            FeatureTool::start_op(kind, "Part".into(), Target::Op, 0.0, DVec3::ZERO, DVec3::Z);
        let tool = crate::tool_bind::contract_of(t.kind).unwrap();
        let o = crate::tool_bind::options_of(&t);
        let mut on = crate::tool_model::OnContract::new(tool, &o);
        for (id, p) in picks {
            on.inputs.put(id, p.clone());
        }
        t.contract = Some(on);
        crate::tool_bind::sync(&mut t);
        t
    }

    /// Its call opened again as an edit, as the app opens one.
    fn reopened(t: &FeatureTool) -> FeatureTool {
        let call = crate::tool_bind::call_of(t).expect("a call");
        let mut e = FeatureTool::edit_call(
            t.kind,
            "Part".into(),
            DVec3::ZERO,
            DVec3::Z,
            "Edited".into(),
            "Edited1".into(),
        );
        let d = crate::app_state::OpenDocument::new(
            cad_core::ids::DocId(1),
            cad_core::document::DocumentState::default(),
        );
        crate::tool_bind::open_call(&d, &mut e, &call);
        e
    }

    #[test]
    fn it_waits_for_two_sketches_then_makes_its_call() {
        let mut p = Projected::default();
        assert!(waiting(&p));
        p.sketches.push("Sketch".into());
        assert!(waiting(&p));
        p.sketches.push("Sketch001".into());
        assert!(!waiting(&p));
        let t = tool_on(
            OpKind::ProjectedCurve,
            &[
                ("sketches", Pick::whole(Element::Sketch, "Sketch")),
                ("sketches", Pick::whole(Element::Sketch, "Sketch001")),
            ],
        );
        assert_eq!(t.kind, ToolKind::Op(OpKind::ProjectedCurve));
        assert_eq!(reopened(&t).op, Some(Op::Projected(p)));
    }

    #[test]
    fn a_bridge_waits_for_both_ends_then_makes_its_call() {
        let mut b = Bridging::new();
        assert!(bridge_waiting(&b));
        let edge = ElementRef {
            object: "Part".into(),
            element: cad_core::ids::ElementName("Edge3".into()),
        };
        b.ends[0].at = Some(edge.clone());
        assert!(bridge_waiting(&b));
        b.ends[1].at = Some(edge.clone());
        b.ends[1].contact = Contact::Curvature;
        b.ends[0].tension = 1.25;
        assert!(!bridge_waiting(&b));
        let pick = || Pick::new(Element::Edge(None), "Part", "Edge3");
        let mut t = tool_on(OpKind::BridgeCurve, &[("start", pick()), ("end", pick())]);
        t.contract
            .as_mut()
            .unwrap()
            .each
            .push(("end", crate::tool_bind::core(&edge), "curvature"));
        t.tension[0] = 1.25;
        crate::tool_bind::sync(&mut t);
        assert_eq!(t.op, Some(Op::Bridging(b.clone())));
        assert_eq!(reopened(&t).op, Some(Op::Bridging(b)));
    }
}
