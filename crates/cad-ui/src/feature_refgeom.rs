//! Reference Axis and Point while they run. GPUI-free. What places them is their contracts'
//! (`cad_tools::REF_AXIS`, `REF_POINT`: an input per method, the
//! first pick choosing the method until the panel does), picked, lit and
//! listed by the one panel and carried into these fields by `tool_bind`.
//! Nothing to drag or type: the view draws where the kernel put it.

use crate::feature_ops::OpKind;
use crate::tool_words::{AxisMethod, PointMethod};
use cad_protocol::methods::feature::ElementRef;
use cad_words::ui::feature_refgeom as words;
use glam::DVec3;

/// What a reference is, as the panel and the inference see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefKind {
    Plane,
    Face,
    Edge,
    Vertex,
    /// A reference axis or one of the origin's.
    Axis,
    /// A reference point or the origin.
    Point,
}

/// An axis or point running.
#[derive(Clone, Debug, PartialEq)]
pub struct RefGeom {
    pub kind: OpKind,
    pub refs: Vec<(ElementRef, RefKind)>,
    pub axis_method: AxisMethod,
    pub point_method: PointMethod,
    /// The panel picked the method: no more inferring.
    pub chosen: bool,
    /// Where the kernel last put it: a point on it, and its direction.
    pub placed: Option<(DVec3, DVec3)>,
}

impl RefGeom {
    pub fn new(kind: OpKind) -> Self {
        Self {
            kind,
            refs: vec![],
            axis_method: AxisMethod::Line,
            point_method: PointMethod::Vertex,
            chosen: false,
            placed: None,
        }
    }
}

/// How many references its method takes.
fn wanted(g: &RefGeom) -> usize {
    match (g.kind, g.axis_method) {
        (OpKind::Axis, AxisMethod::TwoPlanes | AxisMethod::TwoPoints) => 2,
        _ => 1,
    }
}

pub fn waiting(g: &RefGeom) -> bool {
    g.refs.len() < wanted(g)
}

/// The panel's method: kept, whatever is clicked next.
pub fn set_method(g: &mut RefGeom, axis: Option<AxisMethod>, point: Option<PointMethod>) {
    if let Some(m) = axis {
        g.axis_method = m;
    }
    if let Some(m) = point {
        g.point_method = m;
    }
    g.chosen = true;
}

pub fn result_name(g: &RefGeom) -> &'static str {
    if g.kind == OpKind::Point {
        words::POINT.text()
    } else {
        words::AXIS.text()
    }
}

/// Where the kernel put it, from its build: for the view to draw.
pub fn built(g: &mut RefGeom, anchor: Option<[f64; 3]>, axis: Option<[f64; 3]>) {
    if let (Some(a), Some(d)) = (anchor, axis) {
        g.placed = Some((
            DVec3::from_array(a),
            DVec3::from_array(d).normalize_or_zero(),
        ));
    }
}

/// A reference's kind by its element's name; an object alone is a plane
/// (the panel's label says what it is).
pub fn kind_of_name(r: &ElementRef) -> RefKind {
    let e = r.element.as_str();
    if e.starts_with("Face") {
        RefKind::Face
    } else if e.starts_with("Edge") || e.starts_with("Geo") {
        RefKind::Edge
    } else if e.starts_with("Vertex")
        || cad_protocol::sketch::GeoRef::of_element(&r.element).is_some()
    {
        // a vertex, or a sketch's point
        RefKind::Vertex
    } else {
        RefKind::Plane
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_edit::{FeatureTool, Target};
    use crate::feature_ops::Op;
    use crate::tool_model::OnContract;
    use cad_core::ids::ElementName;
    use cad_tools::{Element, FaceFacts, Pick};

    fn r(o: &str, e: &str) -> ElementRef {
        ElementRef {
            object: o.into(),
            element: ElementName(e.into()),
        }
    }

    /// Started on its contract with nothing.
    fn start(kind: OpKind) -> FeatureTool {
        let mut t =
            FeatureTool::start_op(kind, "Part".into(), Target::Op, 0.0, DVec3::ZERO, DVec3::Z);
        t.op = Some(Op::RefGeom(RefGeom::new(kind)));
        let tool = crate::tool_bind::contract_of(t.kind).expect("on its contract");
        t.contract = Some(OnContract::new(tool, &crate::tool_bind::options_of(&t)));
        t
    }

    /// A click, as `contract_pick` takes it: the first choosing the
    /// method, then into the box clicks go into.
    fn click(t: &mut FeatureTool, pick: Pick) {
        if crate::tool_bind::inferring(t)
            && let Some((opt, choice, input)) = t
                .contract
                .as_ref()
                .and_then(|on| on.tool.infer(&pick.element))
        {
            crate::tool_bind::infer(t, opt, choice);
            t.contract.as_mut().expect("on its contract").active = Some(input);
        }
        let o = crate::tool_bind::options_of(t);
        let on = t.contract.as_mut().expect("on its contract");
        let active = on.active_now(&o).expect("a box").id;
        let routed = on.tool.route(&o, active, &pick.element).expect("taken");
        on.toggle(&o, routed.input, pick);
        crate::tool_bind::sync(t);
    }

    fn geom(t: &FeatureTool) -> &RefGeom {
        t.op.as_ref()
            .and_then(Op::refgeom)
            .expect("an axis or a point")
    }

    fn face(flat: bool, e: &str) -> Pick {
        Pick::new(Element::Face(FaceFacts::found_flat(flat)), "Part", e)
    }

    /// The first pick chooses an axis's method, the view taking whatever
    /// it could be until then: a plane, two planes; a straight edge, a
    /// line. Chosen on the panel, the method stays and its own box takes
    /// the clicks, the other method's picks gone with its box.
    #[test]
    fn an_axis_infers_its_method_from_what_is_picked_first() {
        let mut t = start(OpKind::Axis);
        assert!(t.waiting());
        let all = t.view_takes();
        assert!(
            all.looks_for(cad_tools::Kind::Plane)
                && all.looks_for(cad_tools::Kind::Vertex)
                && all.looks_for(cad_tools::Kind::Edge)
                && all.looks_for(cad_tools::Kind::Face)
                && all.looks_for(cad_tools::Kind::Axis)
        );
        click(&mut t, Pick::whole(Element::Plane, "XY_Plane"));
        assert_eq!(geom(&t).axis_method, AxisMethod::TwoPlanes);
        assert!(t.waiting(), "two planes");
        click(&mut t, face(true, "Face3"));
        assert!(!t.waiting());
        // its call: Planes, both in its box
        let c = crate::tool_bind::call_of(&t).unwrap();
        assert_eq!(c.choice("axis_method"), Some("two_planes"));
        assert_eq!(c.input("planes").len(), 2);
        // both out: the next pick chooses again, an edge its line
        click(&mut t, Pick::whole(Element::Plane, "XY_Plane"));
        click(&mut t, face(true, "Face3"));
        click(&mut t, Pick::new(Element::Edge(None), "Part", "Edge4"));
        assert_eq!(geom(&t).axis_method, AxisMethod::Line);
        assert_eq!(geom(&t).refs, vec![(r("Part", "Edge4"), RefKind::Edge)]);
        // the panel's choice: kept; Round's box takes the clicks
        if let Some(Op::RefGeom(g)) = t.op.as_mut() {
            set_method(g, Some(AxisMethod::Cylinder), None);
        }
        let o = crate::tool_bind::options_of(&t);
        t.contract.as_mut().expect("on its contract").follow(&o);
        crate::tool_bind::sync(&mut t);
        assert!(geom(&t).refs.is_empty(), "the line's box gone");
        click(&mut t, face(false, "Face7"));
        assert_eq!(geom(&t).axis_method, AxisMethod::Cylinder);
        assert_eq!(geom(&t).refs, vec![(r("Part", "Face7"), RefKind::Face)]);
    }

    /// A point takes one reference, its method by it: an edge, an arc's
    /// centre; its call opens again as it went.
    #[test]
    fn a_point_takes_one_reference() {
        let mut t = start(OpKind::Point);
        click(&mut t, Pick::new(Element::Edge(None), "Part", "Edge2"));
        assert_eq!(geom(&t).point_method, PointMethod::ArcCentre);
        assert!(!t.waiting());
        let call = crate::tool_bind::call_of(&t).unwrap();
        assert_eq!(call.choice("point_method"), Some("arc_centre"));
        let mut e = FeatureTool::edit_call(
            crate::feature_edit::ToolKind::Op(OpKind::Point),
            "Part".into(),
            DVec3::ZERO,
            DVec3::Z,
            "Point".into(),
            "Point1".into(),
        );
        let d = crate::app_state::OpenDocument::new(
            cad_core::ids::DocId(1),
            cad_core::document::DocumentState::default(),
        );
        crate::tool_bind::open_call(&d, &mut e, &call);
        let back = geom(&e);
        assert_eq!(
            (back.point_method, back.chosen, &back.refs),
            (PointMethod::ArcCentre, true, &geom(&t).refs)
        );
    }
}
