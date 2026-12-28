//! Combine, Move/Copy Bodies and Delete Body while they run. GPUI-free. All three are on their
//! contracts: their boxes, clicks, Tab and panel are the
//! frame's (`tool_model`, `tool_panel`, `tool_bind`), these fields what
//! their specs are built from. (Split was here; Cut replaced it,
//! `feature_cut`.)
//!
//! - Combine: the bodies in the order picked, the first the main body
//!   (the one Subtract keeps and takes the others from); Add, Subtract or
//!   Common.
//! - Move/Copy Bodies: the bodies, and how they move (`feature_move`): Translate, Along, Point to point or Rotate, each
//!   reference in a box of its own, and Copy with how many.
//! - Scale: the bodies, what they
//!   scale about (each its centroid, the origin, or a point picked) and by
//!   what: one factor (the tool's value) or X (the value), Y and Z apart.
//! - Delete Body (Delete/Keep Body): the bodies
//!   it takes out. Made at once from bodies selected in the Outliner (X);
//!   run as a tool when nothing is selected, and when it is edited (its
//!   bodies faint, to click back: `Shows::Faint`).

use crate::feature_edit::FeatureTool;
use crate::feature_move::{self, Moving};
use crate::feature_ops::{Field, Op, OpKind};
use crate::tool_words::{BodyMove, CombineOperation};
use cad_core::ids::ObjectName;
use cad_protocol::methods::feature::ElementRef;
use cad_render::gizmo::{Gizmo, Motion, snap};
use cad_words::ui::feature_bodyops as words;
use glam::DVec3;

/// What a Scale scales its bodies about (Scale about, and
/// Pivot first).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScaleAbout {
    /// The middle of the box round every body.
    #[default]
    Bbox,
    /// The average of each body's middle.
    Median,
    /// The middle of the body picked last.
    Active,
    /// Each body about its own centre of volume.
    Centroid,
    Origin,
    /// A point picked (`Scaling::point`).
    Point,
    /// The first of two points clicked, X along the line to the second
    /// (`Scaling::line`; Freestyle Scale's).
    Line,
}

impl ScaleAbout {
    pub const ALL: [ScaleAbout; 7] = [
        ScaleAbout::Bbox,
        ScaleAbout::Median,
        ScaleAbout::Active,
        ScaleAbout::Centroid,
        ScaleAbout::Origin,
        ScaleAbout::Point,
        ScaleAbout::Line,
    ];

    /// As its contract's choice.
    pub fn word(self) -> &'static str {
        match self {
            ScaleAbout::Bbox => "bbox",
            ScaleAbout::Median => "median",
            ScaleAbout::Active => "active",
            ScaleAbout::Centroid => "centroid",
            ScaleAbout::Origin => "origin",
            ScaleAbout::Point => "point",
            ScaleAbout::Line => "line",
        }
    }

    pub fn parse(w: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.word() == w)
    }

    /// The one `w` names, else the default (Bbox).
    pub fn of_word(w: Option<&str>) -> Self {
        w.and_then(Self::parse).unwrap_or_default()
    }
}

/// Scale's settings beyond its bodies: X's factor, or
/// the one factor while uniform, is the tool's value.
#[derive(Clone, Debug, PartialEq)]
pub struct Scaling {
    pub about: ScaleAbout,
    /// The point it scales about, while `about` is a point.
    pub point: Option<ElementRef>,
    pub uniform: bool,
    /// Y's and Z's factors, while not uniform.
    pub y: f64,
    pub z: f64,
    /// Orientation Plane: X, Y and Z go along the plane `frame`'s (none:
    /// the Top Plane's), while not uniform.
    pub on_plane: bool,
    pub frame: Option<ElementRef>,
    /// The axes X, Y and Z go along and where it scales about, as the view
    /// has the part (`move_preview::sync`), for its gizmo;
    /// no pivot while the bodies are not in the view yet.
    pub axes: [DVec3; 3],
    pub pivot_at: Option<DVec3>,
    /// About the first point, X along the line to the second, while
    /// `about` is Line (Freestyle Scale's clicks).
    pub line: Option<[DVec3; 2]>,
}

/// Axes with X along `d`: the engine's own (`cad_core::frame`), Y
/// square to it and to the part's Z (its X where `d` runs nearly along Z).
pub fn axes_along(d: DVec3) -> [DVec3; 3] {
    cad_core::frame::axes_along(d.to_array()).map(DVec3::from_array)
}

impl Default for Scaling {
    fn default() -> Self {
        Self {
            about: ScaleAbout::Bbox,
            point: None,
            uniform: true,
            y: 1.0,
            z: 1.0,
            on_plane: false,
            frame: None,
            axes: Gizmo::WORLD,
            pivot_at: None,
            line: None,
        }
    }
}

/// Scale's gizmo: the scale circle at its pivot (the
/// bodies' middle while it is each body's own centroid, or the point is
/// not placed yet), along its axes.
pub fn gizmo(tool: &FeatureTool, middle: DVec3) -> Option<Gizmo> {
    let b = tool.op.as_ref()?.bodies()?;
    if b.kind != OpKind::Scale {
        return None;
    }
    let s = &b.scaling;
    Some(Gizmo::scaling(s.pivot_at.unwrap_or(middle), s.axes))
}

/// A drag of Scale's gizmo, or the pointer driving it:
/// the factors `start` (X's or the one, Y's, Z's) moved by `motion`,
/// rounded to hundredths unless `free`; never flat or inside out.
pub fn drag(tool: &mut FeatureTool, start: [f64; 3], motion: Motion, free: bool) {
    let Some(Op::Bodies(b)) = tool.op.as_mut() else {
        return;
    };
    let round = |k: f64| {
        let k = if free { k } else { snap(k, 0.01) };
        k.max(0.001)
    };
    let s = &mut b.scaling;
    let unbound: &[&str] = match motion {
        Motion::Scale(k) if s.uniform => {
            tool.value = round(start[0] * k);
            &["factor"]
        }
        Motion::Scale(k) => {
            tool.value = round(start[0] * k);
            s.y = round(start[1] * k);
            s.z = round(start[2] * k);
            &["x", "y", "z"]
        }
        Motion::Stretch(k) if !s.uniform => {
            tool.value = round(start[0] * k[0]);
            s.y = round(start[1] * k[1]);
            s.z = round(start[2] * k[2]);
            &["x", "y", "z"]
        }
        _ => return,
    };
    // what the drag sets is a value again, bound to nothing
    for path in unbound {
        tool.expressions.remove(*path);
    }
    tool.rebuild();
}

/// Scale's factors now: X's (or the one), Y's and Z's.
pub fn factors(tool: &FeatureTool) -> Option<[f64; 3]> {
    let s = &tool.op.as_ref()?.bodies()?.scaling;
    Some([tool.value, s.y, s.z])
}

/// Scale's factors put back to `start`.
pub fn restore(tool: &mut FeatureTool, start: [f64; 3]) {
    let Some(Op::Bodies(b)) = tool.op.as_mut() else {
        return;
    };
    tool.value = start[0];
    b.scaling.y = start[1];
    b.scaling.z = start[2];
    tool.rebuild();
}

/// A body operation running.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyOp {
    pub kind: OpKind,
    /// Picked, in order: Combine's first is its main body.
    pub bodies: Vec<ObjectName>,
    pub operation: CombineOperation,
    /// Move/Copy: how it moves, and its copies.
    pub moving: Moving,
    /// Scale: what about and by what.
    pub scaling: Scaling,
    /// Move/Copy and Scale on faces and edges of one body, the faces round
    /// them following (face modelling; the
    /// contract's Faces switch): `faces` in place of `bodies`.
    pub on_faces: bool,
    pub faces: Vec<ElementRef>,
}

impl BodyOp {
    pub fn new(kind: OpKind) -> Self {
        Self {
            kind,
            bodies: vec![],
            operation: CombineOperation::Add,
            moving: Moving::default(),
            scaling: Scaling::default(),
            on_faces: false,
            faces: vec![],
        }
    }

    /// Whether it has what it moves or scales: its bodies, or its faces.
    pub fn picked(&self) -> bool {
        if self.on_faces {
            !self.faces.is_empty()
        } else {
            !self.bodies.is_empty()
        }
    }
}

pub fn waiting(b: &BodyOp) -> bool {
    match b.kind {
        OpKind::Combine => b.bodies.len() < 2,
        OpKind::MoveBodies => !b.picked() || feature_move::waiting(&b.moving),
        OpKind::Scale => {
            !b.picked() || (b.scaling.about == ScaleAbout::Point && b.scaling.point.is_none())
        }
        _ => b.bodies.is_empty(),
    }
}

/// Move/Copy: another way of moving (`feature.option {"how": ...}`,
/// `tool_bind::option`): the tool's value is that way's first one, the
/// way before keeping its own.
pub fn set_how(tool: &mut FeatureTool, how: BodyMove) {
    let mut value = tool.value;
    if let Some(Op::Bodies(b)) = tool.op.as_mut() {
        feature_move::set_how(&mut value, &mut b.moving, how);
    }
    tool.value = value;
}

pub fn fields(tool: &FeatureTool, b: &BodyOp) -> Vec<Field> {
    use cad_sketch::tools::FieldKind;
    let factor = |label, value, path| Field {
        label,
        value,
        kind: FieldKind::Factor,
        whole: false,
        path: Some(path),
    };
    match b.kind {
        OpKind::MoveBodies => feature_move::fields(tool, &b.moving),
        // one factor every way, or X (the tool's value), Y and Z
        OpKind::Scale => {
            let mut v = if b.scaling.uniform {
                vec![factor(words::SCALE.text(), tool.value, "factor")]
            } else {
                vec![
                    factor("X", tool.value, "x"),
                    factor("Y", b.scaling.y, "y"),
                    factor("Z", b.scaling.z, "z"),
                ]
            };
            // the line it scales along (Freestyle Scale's)
            if let (ScaleAbout::Line, Some(line)) = (b.scaling.about, b.scaling.line) {
                v.extend(feature_move::line_fields(line));
            }
            v
        }
        _ => vec![],
    }
}

/// A typed value for field `index` > 0, by what that field is.
pub fn set_field(tool: &mut FeatureTool, index: usize, value: f64) -> Result<(), cad_words::Text> {
    // by its param's id, the same in every language
    let label = crate::feature_ops::fields(tool)
        .get(index)
        .map(|f| f.path.unwrap_or(f.label))
        .ok_or(cad_words::Text::from(words::THAT_VALUE_IS_NOT_THE_TOOLS))?;
    match tool.op.as_mut() {
        Some(Op::Bodies(b)) if b.kind == OpKind::MoveBodies => {
            feature_move::set_field(&mut b.moving, label, value)
        }
        Some(Op::Bodies(b)) if b.kind == OpKind::Scale => {
            if let Some(line) = b.scaling.line.as_mut()
                && feature_move::set_line(line, label, value)
            {
                return Ok(());
            }
            // a face scaled to 0 one way goes flat
            let least_ok = if b.on_faces {
                value >= 0.0
            } else {
                value > 0.0
            };
            if !(value.is_finite() && least_ok) {
                return Err(words::A_SCALE_IS_MORE_THAN_0.into());
            }
            match label {
                "y" => b.scaling.y = value,
                "z" => b.scaling.z = value,
                _ => return Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into()),
            }
            Ok(())
        }
        _ => Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into()),
    }
}

pub fn result_name(b: &BodyOp) -> &'static str {
    match b.kind {
        OpKind::Combine => words::COMBINE.text(),
        OpKind::DeleteBody => words::DELETE_BODY.text(),
        OpKind::Scale if b.on_faces => words::SCALE_FACE.text(),
        OpKind::Scale => words::SCALE.text(),
        _ if b.on_faces => words::MOVE_FACE.text(),
        _ => words::BODY_MOVE_COPY.text(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_edit::{Request, Target};
    use crate::feature_ops::Op;
    use cad_core::ids::ElementName;
    use cad_protocol::methods::feature::ElementRef;
    use glam::DVec3;

    fn r(o: &str, e: &str) -> ElementRef {
        ElementRef {
            object: o.into(),
            element: ElementName(e.into()),
        }
    }

    fn start(kind: OpKind, value: f64) -> FeatureTool {
        FeatureTool::start_op(
            kind,
            ObjectName::from("Part"),
            Target::Op,
            value,
            DVec3::ZERO,
            DVec3::Z,
        )
    }

    fn op(t: &mut FeatureTool) -> &mut BodyOp {
        match t.op.as_mut() {
            Some(Op::Bodies(b)) => b,
            _ => panic!("not a body op"),
        }
    }

    fn last_call(t: &mut FeatureTool) -> Option<cad_protocol::methods::feature::ToolCall> {
        t.take_requests().into_iter().rev().find_map(|q| match q {
            Request::Call { call, .. } => Some(call),
            _ => None,
        })
    }

    /// The objects input `id` of a call names.
    fn objects<'a>(call: &'a cad_protocol::methods::feature::ToolCall, id: &str) -> Vec<&'a str> {
        call.input(id).iter().map(|p| p.object.as_str()).collect()
    }

    /// Combine on its contract, clicks routed as the
    /// app routes them (`AppState::contract_pick`).
    fn combine() -> FeatureTool {
        let mut t = start(OpKind::Combine, 0.0);
        let o = crate::tool_bind::options_of(&t);
        t.contract = Some(crate::tool_model::OnContract::new(&cad_tools::COMBINE, &o));
        t
    }

    fn click_body(t: &mut FeatureTool, name: &str) -> crate::tool_model::Toggled {
        let o = crate::tool_bind::options_of(t);
        let on = t.contract.as_mut().unwrap();
        let pick = cad_tools::Pick::whole(cad_tools::Element::Body, name);
        let r = on
            .tool
            .route(&o, on.active_now(&o).unwrap().id, &pick.element)
            .unwrap();
        let done = on.toggle(&o, r.input, pick);
        crate::tool_bind::sync(t);
        done
    }

    /// Its main body first, then the bodies it combines with; Subtract
    /// takes them from it; its spec read back the same way.
    #[test]
    fn combine_takes_its_main_body_first() {
        let mut t = combine();
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select the main body. Select a face of it, or its row in the Outliner.")
        );
        click_body(&mut t, "A");
        assert!(t.waiting());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select the bodies to combine with the main body")
        );
        let set = crate::tool_bind::option(&mut t, &serde_json::json!({ "combine": "subtract" }));
        assert_eq!(set, Some(Ok(())));
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select the bodies to subtract from the main body")
        );
        click_body(&mut t, "B");
        t.rebuild();
        // its call
        let c = last_call(&mut t).unwrap();
        assert_eq!(c.choice("combine"), Some("subtract"));
        assert_eq!(
            (objects(&c, "main"), objects(&c, "bodies")),
            (vec!["A"], vec!["B"])
        );
    }

    /// Its two boxes: the main body's first; once it
    /// has one, clicks go on to the others'; the main body clicked there
    /// is in the other box already; Tab back to the main body's, a click
    /// there replaces it, the ring going on again.
    #[test]
    fn combine_picks_into_its_main_body_box_then_the_others() {
        use crate::tool_model::Toggled;
        let mut t = combine();
        let active = |t: &FeatureTool| t.contract.as_ref().unwrap().active;
        assert_eq!(active(&t), Some("main"));
        click_body(&mut t, "A");
        assert_eq!(active(&t), Some("bodies"));
        assert_eq!(click_body(&mut t, "A"), Toggled::Elsewhere("Main body"));
        click_body(&mut t, "B");
        click_body(&mut t, "C");
        assert!(t.tab());
        assert_eq!(active(&t), Some("main"));
        assert_eq!(t.waiting_for(), None, "it has all it needs");
        click_body(&mut t, "D");
        assert_eq!(
            op(&mut t).bodies,
            vec![ObjectName::from("D"), "B".into(), "C".into()],
            "D the main body in A's place"
        );
        assert_eq!(active(&t), Some("main"), "it has its main body");
    }

    /// Delete Body: started with nothing, it waits; each
    /// body clicked goes in, clicked again comes out; built, its list is
    /// the kernel's, with their names and which are gone.
    #[test]
    fn delete_body_takes_bodies_in_and_out() {
        let mut t = start(OpKind::DeleteBody, 0.0);
        let o = crate::tool_bind::options_of(&t);
        t.contract = Some(crate::tool_model::OnContract::new(
            &cad_tools::DELETE_BODY,
            &o,
        ));
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some(
                "Select the bodies to delete. Select a face of each, or their rows in the Outliner."
            )
        );
        assert_eq!(t.result_name(), "Delete Body");
        for b in ["FlapL", "FlapR", "Rudder", "FlapR"] {
            click_body(&mut t, b);
        }
        // what it takes away is faint, not lit; the entry selected is
        let on = t.contract.as_mut().unwrap();
        assert_eq!(on.lit(&o).count(), 0);
        on.select(&o, "bodies", 1);
        assert_eq!(on.lit(&o).count(), 1);
        assert!(on.shows_faint(&o));
        assert!(
            t.view_takes().looks_for(cad_tools::Kind::Body)
                && !t.view_takes().looks_for(cad_tools::Kind::Edge)
        );
        t.rebuild();
        // its call, the bodies by name
        let call = last_call(&mut t).expect("it builds");
        assert_eq!(call.tool, "feature.delete_body");
        let named: Vec<&str> = call
            .input("bodies")
            .iter()
            .map(|p| p.object.as_str())
            .collect();
        assert_eq!(named, ["FlapL", "Rudder"]);
        use cad_protocol::methods::feature::{FeatureResult, PlacedRef};
        let placed = |o: &str, label: &str, problem: Option<&str>| PlacedRef {
            element: r(o, ""),
            points: vec![],
            problem: problem.map(|p| cad_words::Text::verbatim(p.to_owned())),
            label: Some(label.into()),
            body: None,
            met: None,
            joined: false,
            section: None,
            tension: None,
        };
        t.built(&FeatureResult {
            feature: "DeleteBody".into(),
            recompute: cad_protocol::methods::doc::RecomputeResult {
                ok: true,
                failures: vec![],
                changed: vec![],
                tree: Default::default(),
            },
            operation: None,
            follows: vec![],
            refs: vec![
                placed("Imported001", "Flap L", None),
                placed("Rudder", "Rudder", Some("gone")),
            ],
            anchor: None,
            axis: None,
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
        assert_eq!(
            op(&mut t).bodies,
            vec![ObjectName::from("Imported001"), "Rudder".into()]
        );
        assert_eq!(
            t.contract.as_ref().unwrap().inputs.of("bodies")[0]
                .at
                .object,
            ObjectName::from("Imported001"),
            "its pick by the kernel's name"
        );
        assert_eq!(t.placed[1].problem.as_ref().unwrap(), "gone");
        let b = op(&mut t).clone();
        assert!(fields(&t, &b).is_empty());
    }

    /// A Combine whose bodies the part before it no longer has: the build leaves them out, as their rows' × would;
    /// a subtract whose main body went takes the next as its main one,
    /// and a body clicked then goes in after it.
    #[test]
    fn a_combine_drops_its_lost_bodies_on_a_build() {
        use cad_protocol::methods::feature::{LOST_MISSING, PlacedRef};
        let gone = |o: &str| PlacedRef {
            element: r(o, ""),
            points: vec![],
            problem: Some(cad_words::Text::verbatim(LOST_MISSING)),
            label: None,
            body: None,
            met: None,
            joined: false,
            section: None,
            tension: None,
        };
        let mut t = combine();
        for b in ["A", "B", "C"] {
            click_body(&mut t, b);
        }
        t.gone = vec![gone("C")];
        t.rebuild();
        let c = last_call(&mut t).unwrap();
        assert_eq!(c.choice("combine"), Some("add"));
        assert_eq!(
            (objects(&c, "main"), objects(&c, "bodies")),
            (vec!["A"], vec!["B"])
        );
        let mut t = combine();
        let set = crate::tool_bind::option(&mut t, &serde_json::json!({ "combine": "subtract" }));
        assert_eq!(set, Some(Ok(())));
        for b in ["A", "B", "C"] {
            click_body(&mut t, b);
        }
        t.take_requests();
        t.gone = vec![gone("A")];
        click_body(&mut t, "D");
        t.rebuild();
        let c = last_call(&mut t).unwrap();
        assert_eq!(c.choice("combine"), Some("subtract"));
        assert_eq!(
            (objects(&c, "main"), objects(&c, "bodies")),
            (vec!["B"], vec!["C", "D"])
        );
    }
}
