//! The surface tools after Cut while they run: Thicken, Offset Surface, Delete Face and
//! Extend Surface; Split Surface; and Repair Surface, the cuts its edges bound put back,
//! in any number of surfaces. GPUI-free. What each takes is its contract's
//! (`cad_tools::THICKEN`…), picked, lit and listed by the one panel and carried into these
//! fields by `tool_bind`: Thicken surface bodies (a face of each, or their rows in the
//! Outliner), Offset Surface and Delete Face faces, Extend Surface open edges (a face: all
//! its open edges), Split Surface a sketch and the faces it splits.
//!
//! The value is the tool's, dragged on the arrow or typed: Thicken's
//! thickness and Offset Surface's distance are signed by which way the
//! arrow goes (Thicken: Side 1 along the surface's normal, Side 2 against
//! it, unless Both; an offset with or against its faces' normals, 0 a
//! copy), Extend Surface's distance goes out past the edges; Delete Face
//! has none. Its choices are one of several each (`controls::segmented`):
//! Thicken's side and result, Delete Face's option, Extend Surface's
//! extension; Delete and Fill's Tangent is a switch, and so is Split
//! Surface's Extend curves (a curve that stops inside a face carried on
//! straight to its edge; off, such a curve fails it).

use crate::feature_edit::FeatureTool;
use crate::feature_ops::{Field, OpKind};
use crate::tool_words::{DeleteFaceOption, SurfaceExtension, ThickenResult};
use cad_core::ids::ObjectName;
use cad_protocol::methods::feature::{ElementRef, FeatureResult, PlacedRef};
use cad_sketch::tools::FieldKind;
use cad_words::ui::feature_surface as words;

/// One of the surface tools running.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceOp {
    pub kind: OpKind,
    /// Thicken: the surface bodies, by id (as the kernel names them).
    pub bodies: Vec<ObjectName>,
    /// Thicken: what each body's faces say on the part before the tool
    /// (id, that name), to light it by: once a feature has changed a
    /// body, its faces name that feature's state, not its id.
    pub shown: Vec<(ObjectName, ObjectName)>,
    /// Offset Surface, Delete Face, Split Surface: the faces.
    pub faces: Vec<ElementRef>,
    /// Split Surface: the sketch whose curves split the faces.
    pub sketch: Option<ObjectName>,
    /// Split Surface: a curve that stops inside a face carried on.
    pub extend: bool,
    /// Extend Surface: the edges (a face: its open edges); Repair Surface:
    /// an edge of each cut.
    pub edges: Vec<ElementRef>,
    /// Thicken: half each way; else the value's sign says which side.
    pub both: bool,
    pub result: ThickenResult,
    pub option: DeleteFaceOption,
    /// Delete and Fill: tangent to the faces round the gap.
    pub tangent: bool,
    pub extension: SurfaceExtension,
    /// Whether the kernel has said where the arrow goes (its first face's
    /// middle, its first edge's).
    pub arrow: bool,
}

impl SurfaceOp {
    pub fn new(kind: OpKind) -> Self {
        Self {
            kind,
            bodies: vec![],
            shown: vec![],
            faces: vec![],
            sketch: None,
            extend: false,
            edges: vec![],
            both: false,
            result: ThickenResult::NewBody,
            option: DeleteFaceOption::Delete,
            tangent: false,
            extension: SurfaceExtension::SameSurface,
            arrow: false,
        }
    }

    /// How many it has picked.
    pub fn count(&self) -> usize {
        match self.kind {
            OpKind::Thicken => self.bodies.len(),
            OpKind::ExtendSurface | OpKind::RepairSurface => self.edges.len(),
            _ => self.faces.len(),
        }
    }
}

/// What a click gives it.
#[derive(Clone, Debug, PartialEq)]
pub enum Click {
    /// A body, by a face of it or its row: Thicken's; by id, and what
    /// its faces say (`SurfaceOp::shown`).
    Body { id: ObjectName, shown: ObjectName },
    /// A face: Offset Surface's, Delete Face's; Extend Surface's (all its
    /// open edges).
    Face(ElementRef),
    /// An edge: Extend Surface's, Repair Surface's.
    Edge(ElementRef),
    /// A sketch, whole: Split Surface's.
    Sketch(ObjectName),
}

pub fn waiting(s: &SurfaceOp) -> bool {
    s.count() == 0 || (s.kind == OpKind::SplitSurface && s.sketch.is_none())
}

/// Remembers what `id` shows as, for lighting it.
fn show_as(s: &mut SurfaceOp, id: &ObjectName, shown: ObjectName) {
    match s.shown.iter_mut().find(|(b, _)| b == id) {
        Some(entry) => entry.1 = shown,
        None => s.shown.push((id.clone(), shown)),
    }
}

/// What the bodies the kernel names show as (`PlacedRef::body`), for a
/// build or an edit opened.
pub fn shown_from(s: &mut SurfaceOp, refs: &[PlacedRef]) {
    for r in refs {
        if let Some(shown) = &r.body {
            show_as(s, &r.element.object, shown.clone());
        }
    }
}

/// What was selected when it started, each once (a click toggles; a
/// selection of thousands of faces must not search the list for each).
pub fn start_with(s: &mut SurfaceOp, clicks: impl IntoIterator<Item = Click>) {
    let mut seen = std::collections::HashSet::new();
    for c in clicks {
        let item = match (s.kind, c) {
            (OpKind::Thicken, Click::Body { id, shown }) => {
                show_as(s, &id, shown);
                ElementRef {
                    object: id,
                    element: cad_core::ids::ElementName(String::new()),
                }
            }
            (OpKind::OffsetSurface | OpKind::DeleteFace | OpKind::SplitSurface, Click::Face(f)) => {
                f
            }
            (OpKind::ExtendSurface, Click::Edge(e) | Click::Face(e)) => e,
            (OpKind::RepairSurface, Click::Edge(e)) => e,
            (OpKind::SplitSurface, Click::Sketch(sketch)) => {
                if s.sketch.is_none() {
                    s.sketch = Some(sketch);
                }
                continue;
            }
            _ => continue,
        };
        if !seen.insert(item.clone()) {
            continue;
        }
        match s.kind {
            OpKind::Thicken => s.bodies.push(item.object),
            OpKind::ExtendSurface | OpKind::RepairSurface => s.edges.push(item),
            _ => s.faces.push(item),
        }
    }
}

/// Where its value goes in its spec (`Expressions`' keys).
pub fn value_path(s: &SurfaceOp) -> Option<&'static str> {
    match s.kind {
        OpKind::Thicken => Some("thickness"),
        OpKind::OffsetSurface | OpKind::ExtendSurface => Some("distance"),
        _ => None,
    }
}

pub fn fields(tool: &FeatureTool, s: &SurfaceOp) -> Vec<Field> {
    let label = match s.kind {
        OpKind::Thicken => words::THICKNESS.text(),
        OpKind::OffsetSurface | OpKind::ExtendSurface => words::DISTANCE.text(),
        _ => return vec![],
    };
    vec![Field {
        label,
        value: tool.value,
        kind: FieldKind::Length,
        whole: false,
        path: value_path(s),
    }]
}

/// Whether its value builds nothing: an offset of 0 is a copy; an
/// extension back into the surface is none.
pub fn builds_nothing(tool: &FeatureTool, s: &SurfaceOp) -> Option<bool> {
    match s.kind {
        OpKind::OffsetSurface
        | OpKind::DeleteFace
        | OpKind::RepairSurface
        | OpKind::SplitSurface => Some(false),
        OpKind::ExtendSurface => Some(tool.value < 1e-3),
        _ => None,
    }
}

pub fn zero_value(kind: OpKind) -> Option<cad_words::Msg> {
    match kind {
        OpKind::Thicken => Some(words::DRAG_THE_ARROW_OR_TYPE_A),
        OpKind::ExtendSurface => Some(words::DRAG_THE_ARROW_OUT_OR_TYPE),
        _ => None,
    }
}

pub fn result_name(s: &SurfaceOp) -> &'static str {
    match s.kind {
        OpKind::Thicken if s.result == ThickenResult::Cut => words::CUT_THICKEN.text(),
        OpKind::Thicken => words::THICKEN.text(),
        OpKind::OffsetSurface => words::SURFACE_OFFSET.text(),
        OpKind::DeleteFace => words::DELETE_FACE.text(),
        OpKind::RepairSurface => words::REPAIR_SURFACE.text(),
        OpKind::SplitSurface => words::SPLIT_SURFACE.text(),
        _ => words::SURFACE_EXTEND.text(),
    }
}

/// A build came back: what it takes as the kernel names it (picked on
/// the preview, it names them on the part before it), where they are,
/// and where the arrow goes. `still`: no other build is on its way.
pub fn built(
    s: &mut SurfaceOp,
    placed: &mut Vec<PlacedRef>,
    still: bool,
    result: &FeatureResult,
) -> Option<([f64; 3], [f64; 3])> {
    if still && !result.refs.is_empty() {
        match s.kind {
            OpKind::Thicken => {
                s.bodies = result
                    .refs
                    .iter()
                    .map(|r| r.element.object.clone())
                    .collect();
                shown_from(s, &result.refs);
            }
            OpKind::ExtendSurface | OpKind::RepairSurface => {
                s.edges = result.refs.iter().map(|r| r.element.clone()).collect()
            }
            _ => s.faces = result.refs.iter().map(|r| r.element.clone()).collect(),
        }
        *placed = result.refs.clone();
    }
    let arrow = result.anchor.zip(result.axis);
    if arrow.is_some() {
        s.arrow = true;
    }
    arrow
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_edit::{Request, Target};
    use crate::feature_ops::Op;
    use crate::tool_model::OnContract;
    use cad_core::ids::ElementName;
    use cad_protocol::methods::feature::{PickRef, ToolCall};
    use cad_tools::{Element, FaceFacts, Pick};
    use glam::DVec3;

    fn r(o: &str, e: &str) -> ElementRef {
        ElementRef {
            object: o.into(),
            element: ElementName(e.into()),
        }
    }

    /// Started with nothing, on its contract.
    fn start(kind: OpKind, value: f64) -> FeatureTool {
        let mut t = FeatureTool::start_op(
            kind,
            ObjectName::from("Part"),
            Target::Op,
            value,
            DVec3::ZERO,
            DVec3::Z,
        );
        let tool = crate::tool_bind::contract_of(t.kind).expect("on its contract");
        t.contract = Some(OnContract::new(tool, &crate::tool_bind::options_of(&t)));
        t
    }

    /// A click into its one box: in, or out again.
    fn click(t: &mut FeatureTool, pick: Pick) {
        let o = crate::tool_bind::options_of(t);
        let on = t.contract.as_mut().expect("on its contract");
        let input = on.active_now(&o).expect("a box").id;
        on.toggle(&o, input, pick);
        crate::tool_bind::sync(t);
        t.rebuild();
    }

    fn face(o: &str, e: &str) -> Pick {
        Pick::new(Element::Face(FaceFacts::UNKNOWN), o, e)
    }

    fn op(t: &mut FeatureTool) -> &mut SurfaceOp {
        match t.op.as_mut() {
            Some(Op::Surface(s)) => s,
            _ => panic!("not a surface tool"),
        }
    }

    /// The calls it sent.
    fn calls(t: &mut FeatureTool) -> Vec<ToolCall> {
        t.take_requests()
            .into_iter()
            .filter_map(|q| match q {
                Request::Call { call, .. } => Some(call),
                _ => None,
            })
            .collect()
    }

    /// Input `id`'s picks of a call as references.
    fn refs(c: &ToolCall, id: &str) -> Vec<ElementRef> {
        c.input(id)
            .iter()
            .map(|p| ElementRef {
                object: p.object.clone(),
                element: p.element.clone(),
            })
            .collect()
    }

    /// An edit of `kind` opened on `call`, as the app opens one.
    fn opened(kind: OpKind, call: &ToolCall) -> FeatureTool {
        let mut t = FeatureTool::edit_call(
            crate::feature_edit::ToolKind::Op(kind),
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
        crate::tool_bind::open_call(&d, &mut t, call);
        t
    }

    fn reply(t: &mut FeatureTool, refs: Vec<PlacedRef>) {
        t.built(&FeatureResult {
            feature: ObjectName::from("Thicken"),
            recompute: cad_protocol::methods::doc::RecomputeResult {
                ok: true,
                failures: vec![],
                changed: vec![],
                tree: Default::default(),
            },
            operation: None,
            follows: vec![],
            refs,
            anchor: Some([1.0, 2.0, 3.0]),
            axis: Some([0.0, 0.0, 1.0]),
            pivot: None,
            found: vec![],
            file: None,
            updated: None,
            pieces: vec![],
            reach: vec![],
            only: vec![],
            verdicts: Default::default(),
            named_before: None,
        });
    }

    #[test]
    fn thicken_waits_for_its_surfaces_then_goes_on_the_side_the_arrow_says() {
        let mut t = start(OpKind::Thicken, 2.0);
        assert!(t.waiting());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some(
                "Select the surfaces to thicken. Select a face of each, or their rows in the Outliner."
            )
        );
        assert!(calls(&mut t).is_empty(), "nothing builds while it waits");
        click(&mut t, Pick::whole(Element::Body, "Extrude"));
        let built = calls(&mut t);
        let [c] = built.as_slice() else {
            panic!("{built:?}")
        };
        assert_eq!(refs(c, "bodies"), [r("Extrude", "")]);
        assert_eq!(
            (
                c.param("thickness"),
                c.choice("side"),
                c.choice("thicken_op"),
                c.switch("thicken_merge")
            ),
            (Some(2.0), Some("side1"), Some("add"), false),
            "a new body"
        );
        assert!(
            crate::gizmos::of(&t).is_empty(),
            "until the kernel says where"
        );
        reply(
            &mut t,
            vec![PlacedRef {
                element: r("Extrude", ""),
                points: vec![],
                problem: None,
                label: Some("Surface-Extrude1".into()),
                body: Some("Extrude".into()),
                met: None,
                joined: false,
                section: None,
                tension: None,
            }],
        );
        let arrow = crate::gizmos::of(&t);
        assert_eq!(arrow.len(), 1);
        assert_eq!(arrow[0].anchor, DVec3::new(1.0, 2.0, 3.0));
        // the shared arrow dragged: its dot where the pointer's ray
        // crosses its way, 5 mm out
        let ray = |z: f64| (DVec3::new(50.0, 2.0, z), DVec3::NEG_X);
        let (o, d) = ray(5.0);
        assert!(crate::gizmos::begin(&mut t, "thickness", o, d));
        let (o, d) = ray(8.0);
        crate::gizmos::drag_to(&mut t, o, d, 0.0);
        crate::gizmos::end(&mut t);
        t.drag_end();
        assert!((t.value - 5.0).abs() < 1e-6, "{}", t.value);
        reply(&mut t, vec![]);
        // dragged through the surface: Side 2; typing keeps it there
        t.set_value(-3.0);
        let c = calls(&mut t).pop().unwrap();
        assert_eq!(
            (c.param("thickness"), c.choice("side")),
            (Some(3.0), Some("side2"))
        );
        let o = crate::tool_bind::options_of(&t);
        assert_eq!(
            o.get("side"),
            Some(&cad_tools::Value::Choice("side2".into()))
        );
        reply(&mut t, vec![]);
        for c in "4".chars() {
            assert!(t.type_char(c));
        }
        assert!(t.tab());
        assert!((t.value + 4.0).abs() < 1e-9, "{}", t.value);
        assert_eq!(t.result_name(), "Thicken");
        op(&mut t).result = ThickenResult::Cut;
        assert_eq!(t.result_name(), "Cut-Thicken");
        assert_eq!(t.value_path(), Some("thickness"));
        // Add again: merged; Merge result off, a new body
        assert!(crate::tool_bind::set_option(
            &mut t,
            &serde_json::json!({ "thicken_op": "add" })
        ));
        assert_eq!(op(&mut t).result, ThickenResult::Add);
        crate::tool_bind::set_option(&mut t, &serde_json::json!({ "thicken_merge": false }));
        assert_eq!(op(&mut t).result, ThickenResult::NewBody);
        click(&mut t, Pick::whole(Element::Body, "Loft"));
        assert_eq!(
            op(&mut t).bodies,
            vec![ObjectName::from("Extrude"), "Loft".into()]
        );
        click(&mut t, Pick::whole(Element::Body, "Loft"));
        assert_eq!(
            op(&mut t).bodies,
            vec![ObjectName::from("Extrude")],
            "out again"
        );
    }

    #[test]
    fn an_offset_of_nothing_is_a_copy_and_faces_go_in_and_out() {
        let mut t = start(OpKind::OffsetSurface, 0.0);
        click(&mut t, face("Part", "Face6"));
        click(&mut t, face("Part", "Face2"));
        click(&mut t, face("Part", "Face2"));
        let c = calls(&mut t).pop().unwrap();
        assert_eq!(
            (refs(&c, "faces"), c.param("distance")),
            (vec![r("Part", "Face6")], Some(0.0)),
            "0 builds: a copy"
        );
        assert!(t.error.is_none());
        assert_eq!(t.result_name(), "Surface-Offset");
        let mut on = t.contract.clone().expect("on its contract");
        assert!(on.remove("faces", 0));
        t.contract = Some(on);
        crate::tool_bind::sync(&mut t);
        assert!(t.waiting());
    }

    #[test]
    fn delete_face_has_no_value_and_an_extension_goes_out() {
        let mut t = start(OpKind::DeleteFace, 0.0);
        assert!(!t.kind.has_value());
        op(&mut t).option = DeleteFaceOption::Fill;
        op(&mut t).tangent = true;
        click(&mut t, face("Part", "Face3"));
        let c = calls(&mut t).pop().unwrap();
        assert_eq!(refs(&c, "faces"), [r("Part", "Face3")]);
        assert_eq!(
            (c.choice("delete_option"), c.switch("tangent")),
            (Some("fill"), true)
        );
        assert!(crate::gizmos::of(&t).is_empty());
        // outlined where they were, not lit
        let on = t.contract.as_ref().expect("on its contract");
        let o = crate::tool_bind::options_of(&t);
        assert_eq!(on.lit(&o).count(), 0);
        assert_eq!(on.shown(&o, cad_tools::Shows::Removed).count(), 1);
        let mut t = start(OpKind::ExtendSurface, 10.0);
        assert_eq!(op(&mut t).count(), 0);
        assert!(
            t.view_takes().looks_for(cad_tools::Kind::Edge)
                && t.view_takes().looks_for(cad_tools::Kind::Face)
        );
        click(&mut t, Pick::new(Element::Edge(None), "Part", "Edge4"));
        assert!(matches!(
            calls(&mut t).as_slice(),
            [c] if c.param("distance") == Some(10.0)
                && c.choice("extension") == Some("same_surface")
        ));
        reply(&mut t, vec![]);
        // dragged back into the surface: nothing to build, said so
        t.set_value(-2.0);
        assert!(calls(&mut t).is_empty());
        assert_eq!(
            t.error.as_ref().map(|e| e.english()).as_deref(),
            Some("Drag the arrow outwards or type a distance")
        );
        // reopened from its call
        let mut e = opened(
            OpKind::ExtendSurface,
            &ToolCall::of(&cad_tools::EXTEND_SURFACE)
                .with_picks("edges", [PickRef::of("Part", "Edge4")])
                .with_param("distance", 7.0)
                .with_choice("extension", "linear"),
        );
        assert_eq!(
            (op(&mut e).extension, e.value),
            (SurfaceExtension::Linear, 7.0)
        );
        assert_eq!(op(&mut e).edges, [r("Part", "Edge4")]);
    }

    /// Split Surface waits for its sketch and its faces,
    /// the sketch's box first: a sketch picked moves clicks on to the
    /// faces; Extend curves is its switch; an edit opens as it was.
    #[test]
    fn split_surface_waits_for_its_sketch_and_faces_and_extends_on_its_switch() {
        let mut t = start(OpKind::SplitSurface, 0.0);
        assert!(!t.kind.has_value());
        assert!(t.waiting());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select the sketch whose curves split the faces")
        );
        click(&mut t, Pick::whole(Element::Sketch, "Sketch2"));
        assert!(t.waiting(), "no faces yet");
        assert!(calls(&mut t).is_empty());
        click(&mut t, face("Part", "Face6"));
        let c = calls(&mut t).pop().unwrap();
        assert_eq!(
            (refs(&c, "sketch"), refs(&c, "faces"), c.switch("extend")),
            (vec![r("Sketch2", "")], vec![r("Part", "Face6")], false)
        );
        assert_eq!(t.result_name(), "Split Surface");
        // its build back, or the switch's waits for it (this
        // asked for a second build with the first still out)
        reply(&mut t, vec![]);
        assert!(crate::tool_bind::set_option(
            &mut t,
            &serde_json::json!({ "extend": true })
        ));
        let o = crate::tool_bind::options_of(&t);
        assert_eq!(o.get("extend"), Some(&cad_tools::Value::Switch(true)));
        assert!(calls(&mut t).pop().is_some_and(|c| c.switch("extend")));
        // the faces lit, the sketch the sketch's
        let on = t.contract.as_ref().expect("on its contract");
        assert_eq!(on.inputs.of("sketch").len(), 1);
        assert_eq!(on.inputs.of("faces").len(), 1);
        let mut e = opened(
            OpKind::SplitSurface,
            &ToolCall::of(&cad_tools::SPLIT_SURFACE)
                .with_picks("sketch", [PickRef::whole("Sketch2")])
                .with_picks(
                    "faces",
                    [PickRef::of("Part", "Face6"), PickRef::of("Part", "Face3")],
                )
                .with_switch("extend", true),
        );
        let back = op(&mut e).clone();
        assert_eq!(back.sketch, Some("Sketch2".into()));
        assert_eq!((back.faces.len(), back.extend), (2, true));
    }
}
