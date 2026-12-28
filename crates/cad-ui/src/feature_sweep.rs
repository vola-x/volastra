//! Sweep while it runs (Swept Boss/Base,
//! Swept Cut and Surface-Sweep). GPUI-free. The profile is the tool's
//! target as an extrude's or a revolve's (a sketch, its regions or a flat
//! face); the path is the op's: a whole sketch, clicked in the view or
//! the tree (Path box takes the sketch), or model edges
//! joined end to end. It has no value to drag: what it makes is the
//! profile and the path, how the profile twists, adding or cutting, and
//! Merge result.

use crate::feature_edit::{FeatureTool, Target};
use crate::tool_words::SweepTwist;
use cad_protocol::methods::feature::{ElementRef, Operation};
use cad_words::ui::feature_sweep as words;

/// A sweep running: its path as picked, and how the profile twists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sweep {
    /// A whole sketch (its object, no element), or edges (and sketch
    /// curves, `GeoN`) end to end; empty while it waits for one.
    pub path: Vec<ElementRef>,
    pub twist: SweepTwist,
}

/// Whether it lacks what its spec needs (on its contract its inputs say
/// what to click, `FeatureTool::waiting`).
pub fn waiting(tool: &FeatureTool, s: &Sweep) -> bool {
    matches!(tool.target, Target::Pending) || s.path.is_empty()
}

pub fn result_name(tool: &FeatureTool) -> &'static str {
    if tool.surface {
        words::SURFACE_SWEEP.text()
    } else if tool.effective_operation() == Operation::Cut {
        words::CUT_SWEEP.text()
    } else {
        words::SWEEP.text()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_edit::Request;
    use crate::feature_ops::{Op, OpKind};
    use cad_core::ids::{ElementName, ObjectName};
    use glam::DVec3;

    fn r(o: &str, e: &str) -> ElementRef {
        ElementRef {
            object: o.into(),
            element: ElementName(e.into()),
        }
    }

    fn start(target: Target) -> FeatureTool {
        FeatureTool::start_op(
            OpKind::Sweep,
            ObjectName::from("Part"),
            target,
            0.0,
            DVec3::ZERO,
            DVec3::Z,
        )
    }

    fn sweep(t: &mut FeatureTool) -> &mut Sweep {
        match t.op.as_mut() {
            Some(Op::Sweep(s)) => s,
            _ => panic!("not a sweep"),
        }
    }

    fn calls(t: &mut FeatureTool) -> Vec<cad_protocol::methods::feature::ToolCall> {
        t.take_requests()
            .into_iter()
            .filter_map(|q| match q {
                Request::Call { call, .. } => Some(call),
                _ => None,
            })
            .collect()
    }

    /// On its contract: waiting for its profile, then
    /// its path, its prompt saying which; a whole sketch the path, or
    /// edges and curves end to end (the box keeps them); built once it has
    /// both; nothing to drag.
    #[test]
    fn on_its_contract_it_waits_for_its_profile_then_its_path() {
        use cad_tools::{Element, Pick};
        let mut t = start(Target::Pending);
        let o = crate::tool_bind::options_of(&t);
        t.contract = Some(crate::tool_model::OnContract::new(&cad_tools::SWEEP, &o));
        assert!(t.waiting());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select a sketch, a sketch region, a flat face or curves to sweep")
        );
        let on = t.contract.as_mut().unwrap();
        on.toggle(&o, "profile", Pick::whole(Element::Sketch, "Profile"));
        crate::tool_bind::sync(&mut t);
        assert!(t.waiting(), "still no path");
        assert!(
            t.waiting_for()
                .map(|m| m.english())
                .unwrap()
                .starts_with("Select the path")
        );
        assert!(calls(&mut t).is_empty(), "nothing builds while it waits");
        let on = t.contract.as_mut().unwrap();
        on.toggle(&o, "path", Pick::new(Element::Edge(None), "Part", "Edge3"));
        on.toggle(&o, "path", Pick::new(Element::Edge(None), "Part", "Edge7"));
        crate::tool_bind::sync(&mut t);
        assert_eq!(
            sweep(&mut t).path,
            vec![r("Part", "Edge3"), r("Part", "Edge7")]
        );
        let on = t.contract.as_mut().unwrap();
        on.remove("path", 0);
        on.remove("path", 0);
        on.toggle(&o, "path", Pick::whole(Element::Sketch, "Path"));
        crate::tool_bind::sync(&mut t);
        t.rebuild();
        assert!(!t.waiting());
        let built = calls(&mut t);
        let Some(c) = built.last() else {
            panic!("{built:?}");
        };
        let path: Vec<ElementRef> = c
            .input("path")
            .iter()
            .map(|p| r(p.object.as_str(), p.element.as_str()))
            .collect();
        assert_eq!(path, vec![r("Path", "")]);
        assert_eq!(c.chosen(&cad_tools::SWEEP, "twist"), Some("none"));
        assert_eq!(t.result_name(), "Sweep");
        assert!(!t.has_handle(), "nothing to drag");
        // its guide curves are to come: no box takes clicks for them
        assert!(cad_tools::SWEEP.input(&o, "guides").is_none());
        assert!(cad_tools::SWEEP.stub(&o, "guides").is_some());
    }

    #[test]
    fn an_edited_sweep_opens_with_its_values() {
        use cad_protocol::methods::feature::{PickRef, ToolCall};
        let call = ToolCall::of(&cad_tools::SWEEP)
            .with_picks(
                "profile",
                vec![PickRef {
                    inside: Some([1.0, 2.0]),
                    ..PickRef::of(ObjectName::from("S"), "Region1")
                }],
            )
            .with_picks("path", vec![PickRef::whole(ObjectName::from("P"))])
            .with_choice("twist", "natural")
            .with_choice("operation", "cut")
            .with_switch("merge", false);
        let mut e = FeatureTool::edit_call(
            crate::feature_edit::ToolKind::Op(OpKind::Sweep),
            ObjectName::from("Part"),
            DVec3::ZERO,
            DVec3::Z,
            ObjectName::from("Sweep"),
            "Cut-Sweep1".into(),
        );
        let d = crate::app_state::OpenDocument::new(
            cad_core::ids::DocId(1),
            cad_core::document::DocumentState::default(),
        );
        crate::tool_bind::open_call(&d, &mut e, &call);
        assert_eq!(
            e.target,
            Target::Sketch(ObjectName::from("S"), vec![[1.0, 2.0]])
        );
        let s = sweep(&mut e);
        assert_eq!(s.twist, SweepTwist::Natural);
        assert_eq!(s.path, vec![r("P", "")]);
        assert_eq!(
            (e.operation, e.surface, e.merge),
            (Operation::Cut, false, false)
        );
        assert_eq!(e.result_name(), "Cut-Sweep");
    }
}
