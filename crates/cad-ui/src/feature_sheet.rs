//! Sheet metal tools while they run. GPUI-free. What
//! they pick is their contracts' (`cad_tools::BASE_FLANGE`); here, the
//! values they hold and the specs those make.
//!
//! The K-factor starts unset and the tool waits for it: it sets every length
//! in the flat and shows nowhere on the folded model, so a default would go
//! unnoticed until a part came back wrong.

use crate::feature_edit::FeatureTool;
use crate::feature_ops::Field;
use crate::tool_words::{
    CornerKind, CornerMeet, FlangeFrom, FlangePosition, HemKind, LinePosition, ReliefKind,
    ReliefShape, SheetSide,
};
use cad_core::sheet_metal::BendRule;
use cad_protocol::methods::feature::{ElementRef, FeatureResult, PlacedRef};
use cad_sketch::tools::FieldKind;
use cad_words::ui::feature_sheet as words;

pub const RADIUS: cad_words::Msg = words::BEND_RADIUS;
pub const K_FACTOR: cad_words::Msg = words::K_FACTOR;
pub const DEPTH: cad_words::Msg = words::DEPTH;
pub const THICKNESS: cad_words::Msg = words::THICKNESS;

/// A Base Flange running. Its thickness is the tool's main value.
#[derive(Clone, Debug, PartialEq)]
pub struct BaseFlangeOp {
    /// Mm: the inner radius of its sharp corners' bends.
    pub radius: f64,
    /// None until one is typed.
    pub rule: Option<BendRule>,
    /// Mm, signed along the sketch's normal: an open profile's.
    pub depth: f64,
    pub side: SheetSide,
    pub mid_depth: bool,
    /// Its sketch closes, so it is a plate: its outline sets its size, and
    /// Depth has nothing to do (`tool_bind::place`).
    pub closed: bool,
    /// A rule given otherwise (the sheet's Bend Rule: a table, an allowance)
    /// kept through an edit, its call's K 0.
    pub kept: bool,
}

impl Default for BaseFlangeOp {
    fn default() -> Self {
        Self {
            radius: 2.0,
            rule: None,
            depth: 50.0,
            side: SheetSide::One,
            mid_depth: false,
            closed: false,
            kept: false,
        }
    }
}

/// Whether a sketch's curves all close: every end of a line or an arc meets
/// another's. What decides a plate from a bent section, as the engine's own
/// chain does.
pub fn closes(state: &cad_protocol::sketch::SketchState) -> bool {
    use cad_protocol::sketch::Geometry;
    let mut ends: Vec<([f64; 2], u32)> = vec![];
    let mut note = |p: [f64; 2]| match ends
        .iter_mut()
        .find(|(q, _)| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-6)
    {
        Some((_, n)) => *n += 1,
        None => ends.push((p, 1)),
    };
    // (an offset's round absorbed into a corner has no ends of its own)
    let curves = state.geometry.iter().filter(|g| !g.construction);
    for g in curves.filter(|g| !g.geometry.is_dot()) {
        match &g.geometry {
            Geometry::Line { start, end } => {
                note(*start);
                note(*end);
            }
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
                ..
            } => {
                let at = |a: f64| [center[0] + radius * a.cos(), center[1] + radius * a.sin()];
                note(at(*start_angle));
                note(at(*end_angle));
            }
            _ => {}
        }
    }
    ends.iter().all(|(_, n)| *n != 1)
}

impl BaseFlangeOp {
    /// The K in the panel: 0 stands for none yet, or a rule given otherwise.
    pub fn k(&self) -> f64 {
        match self.rule {
            Some(BendRule::K(k)) => k,
            _ => 0.0,
        }
    }

    fn has_rule(&self) -> bool {
        match &self.rule {
            Some(BendRule::K(k)) => *k > 0.0,
            Some(_) => true,
            None => self.kept,
        }
    }

    /// Its K as its call carries it: one typed; 0 for a rule given
    /// otherwise, kept; `PREVIEW_K` while it has none.
    pub fn call_k(&self) -> Option<f64> {
        match &self.rule {
            Some(BendRule::K(k)) if *k > 0.0 => Some(*k),
            Some(BendRule::K(_)) | None if !self.kept => Some(PREVIEW_K),
            _ => Some(0.0),
        }
    }
}

pub fn fields(tool: &FeatureTool, b: &BaseFlangeOp) -> Vec<Field> {
    let mut out = vec![
        Field {
            label: THICKNESS.text(),
            value: tool.value,
            kind: FieldKind::Length,
            whole: false,
            path: Some("sheet_thickness"),
        },
        Field {
            label: RADIUS.text(),
            value: b.radius,
            kind: FieldKind::Length,
            whole: false,
            path: Some("radius"),
        },
        Field {
            label: K_FACTOR.text(),
            value: b.k(),
            kind: FieldKind::Factor,
            whole: false,
            path: Some("k"),
        },
    ];
    if !b.closed {
        out.push(Field {
            label: DEPTH.text(),
            value: b.depth,
            kind: FieldKind::Length,
            whole: false,
            path: Some("depth"),
        });
    }
    out
}

/// A typed value for field `index` > 0.
pub fn set_field(b: &mut BaseFlangeOp, index: usize, value: f64) -> Result<(), cad_words::Text> {
    match index {
        1 if value > 0.0 => b.radius = value,
        1 => return Err(words::A_BEND_RADIUS_MUST_BE_MORE.into()),
        2 if (0.0..=1.0).contains(&value) => b.rule = Some(BendRule::K(value)),
        2 => return Err(words::A_K_FACTOR_IS_FROM_0.into()),
        3 => b.depth = value,
        _ => return Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into()),
    }
    Ok(())
}

/// The K a Base Flange is previewed with until one is typed. Folded, a sheet is the
/// same whatever its K, so what is seen is what it will be; OK never keeps it
/// (`FeatureTool::wants_value`).
const PREVIEW_K: f64 = 0.44;

/// Whether it still needs something typed before OK keeps it, its picks aside.
pub fn wants_k(b: &BaseFlangeOp) -> bool {
    !b.has_rule()
}

/// What to do next where that is what it waits for.
pub const WANTS_K: cad_words::Msg = words::TYPE_THE_K_FACTOR_IT_SETS;

/// An Edge Flange running. Its length is the tool's main value. A size at 0 is
/// the sheet's own, said in its field (`empty_word`).
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeFlangeOp {
    pub edges: Vec<ElementRef>,
    /// Degrees from flat.
    pub angle: f64,
    pub from: FlangeFrom,
    pub position: FlangePosition,
    pub flip: bool,
    pub radius: f64,
    pub start_offset: f64,
    pub end_offset: f64,
    pub relief: ReliefKind,
    pub relief_width: f64,
    pub relief_depth: f64,
    pub gap: f64,
    /// Whether the engine has said where its arrow goes.
    pub arrow: bool,
}

impl Default for EdgeFlangeOp {
    fn default() -> Self {
        Self {
            edges: vec![],
            angle: 90.0,
            from: FlangeFrom::OuterSharp,
            position: FlangePosition::MaterialInside,
            flip: false,
            radius: 0.0,
            start_offset: 0.0,
            end_offset: 0.0,
            relief: ReliefKind::Rectangular,
            relief_width: 0.0,
            relief_depth: 0.0,
            gap: 1.0,
            arrow: false,
        }
    }
}

const ANGLE_FIELD: usize = 1;
const RADIUS_FIELD: usize = 2;
const START_FIELD: usize = 3;
const END_FIELD: usize = 4;
const WIDTH_FIELD: usize = 5;
const DEPTH_FIELD: usize = 6;
const GAP_FIELD: usize = 7;

pub fn edge_fields(tool: &FeatureTool, e: &EdgeFlangeOp) -> Vec<Field> {
    let length = |label, value, path| Field {
        label,
        value,
        kind: FieldKind::Length,
        whole: false,
        path: Some(path),
    };
    vec![
        length(words::LENGTH.text(), tool.value, "length"),
        Field {
            label: words::ANGLE.text(),
            value: e.angle,
            kind: FieldKind::Angle,
            whole: false,
            path: Some("angle"),
        },
        length(RADIUS.text(), e.radius, "radius"),
        length(words::START_OFFSET.text(), e.start_offset, "start_offset"),
        length(words::END_OFFSET.text(), e.end_offset, "end_offset"),
        length(words::RELIEF_WIDTH.text(), e.relief_width, "relief_width"),
        length(words::RELIEF_DEPTH.text(), e.relief_depth, "relief_depth"),
        length(words::CORNER_GAP.text(), e.gap, "gap"),
    ]
}

/// A typed value for field `index` > 0.
pub fn set_edge_field(
    e: &mut EdgeFlangeOp,
    index: usize,
    value: f64,
) -> Result<(), cad_words::Text> {
    let at_least_nothing = |v: f64, why: cad_words::Msg| {
        if v < 0.0 {
            Err(cad_words::Text::from(why))
        } else {
            Ok(v)
        }
    };
    match index {
        ANGLE_FIELD if value > 0.0 && value <= 179.0 => e.angle = value,
        ANGLE_FIELD => return Err(words::A_FLANGES_ANGLE_IS_MORE_THAN.into()),
        RADIUS_FIELD => {
            e.radius = at_least_nothing(value, words::A_BEND_RADIUS_CANNOT_BE_NEGATIVE)?
        }
        START_FIELD => {
            e.start_offset = at_least_nothing(value, words::AN_OFFSET_CANNOT_BE_NEGATIVE)?
        }
        END_FIELD => e.end_offset = at_least_nothing(value, words::AN_OFFSET_CANNOT_BE_NEGATIVE)?,
        WIDTH_FIELD => {
            e.relief_width = at_least_nothing(value, words::A_RELIEFS_WIDTH_CANNOT_BE_NEGATIVE)?
        }
        DEPTH_FIELD => {
            e.relief_depth = at_least_nothing(value, words::A_RELIEFS_DEPTH_CANNOT_BE_NEGATIVE)?
        }
        GAP_FIELD if value > 0.0 => e.gap = value,
        GAP_FIELD => {
            return Err(words::WALLS_AT_A_CORNER_NEED_A.into());
        }
        _ => return Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into()),
    }
    Ok(())
}

/// What a size at 0 stands for, said in its field rather than a zero that reads
/// as an answer.
pub fn empty_word(index: usize) -> Option<&'static str> {
    match index {
        RADIUS_FIELD => Some(words::SHEETS.text()),
        WIDTH_FIELD | DEPTH_FIELD => Some(words::THICKNESS.text()),
        _ => None,
    }
}

/// A build came back: its edges as the engine names them, on the part before it,
/// and where its arrow goes. `still`: no other build is on its way.
pub fn edge_built(
    e: &mut EdgeFlangeOp,
    placed: &mut Vec<PlacedRef>,
    still: bool,
    result: &FeatureResult,
) -> Option<([f64; 3], [f64; 3])> {
    if still && !result.refs.is_empty() {
        e.edges = result.refs.iter().map(|r| r.element.clone()).collect();
        *placed = result.refs.clone();
    }
    let arrow = result.anchor.zip(result.axis);
    if arrow.is_some() {
        e.arrow = true;
    }
    arrow
}

/// A Hem running: how far it reaches back is the tool's main value. A size at 0 is its
/// kind's own, said in its field (`hem_empty_word`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HemOp {
    pub edges: Vec<ElementRef>,
    pub kind: HemKind,
    pub gap: f64,
    pub radius: f64,
    pub angle: f64,
    pub outside: bool,
    pub flip: bool,
    pub start_offset: f64,
    pub end_offset: f64,
    pub relief: ReliefKind,
}

const HEM_GAP: usize = 1;
const HEM_RADIUS: usize = 2;
const HEM_ANGLE: usize = 3;
const HEM_START: usize = 4;
const HEM_END: usize = 5;

pub fn hem_fields(tool: &FeatureTool, h: &HemOp) -> Vec<Field> {
    let length = |label, value, path| Field {
        label,
        value,
        kind: FieldKind::Length,
        whole: false,
        path: Some(path),
    };
    vec![
        length(words::LENGTH.text(), tool.value, "length"),
        length(words::GAP.text(), h.gap, "hem_gap"),
        length(words::RADIUS.text(), h.radius, "hem_radius"),
        Field {
            label: words::ANGLE.text(),
            value: h.angle,
            kind: FieldKind::Angle,
            whole: false,
            path: Some("hem_angle"),
        },
        length(words::START_OFFSET.text(), h.start_offset, "start_offset"),
        length(words::END_OFFSET.text(), h.end_offset, "end_offset"),
    ]
}

/// What a size at 0 stands for, by its kind: the value in use is always said.
pub fn hem_empty_word(kind: HemKind, index: usize) -> Option<&'static str> {
    match (index, kind) {
        (HEM_GAP, _) => Some(words::THICKNESS.text()),
        (HEM_RADIUS, HemKind::Closed) => Some(words::THICKNESS_20.text()),
        (HEM_RADIUS, _) => Some(words::THICKNESS.text()),
        (HEM_ANGLE, HemKind::Teardrop) => Some("200\u{b0}"),
        (HEM_ANGLE, HemKind::Rolled) => Some("270\u{b0}"),
        _ => None,
    }
}

/// A typed value for field `index` > 0.
pub fn set_hem_field(h: &mut HemOp, index: usize, value: f64) -> Result<(), cad_words::Text> {
    let at_least_nothing = |v: f64, why: cad_words::Msg| {
        if v < 0.0 {
            Err(cad_words::Text::from(why))
        } else {
            Ok(v)
        }
    };
    match index {
        HEM_GAP => h.gap = at_least_nothing(value, words::A_HEMS_GAP_CANNOT_BE_NEGATIVE)?,
        HEM_RADIUS => h.radius = at_least_nothing(value, words::A_HEMS_RADIUS_CANNOT_BE_NEGATIVE)?,
        HEM_ANGLE => h.angle = at_least_nothing(value, words::A_HEMS_ANGLE_CANNOT_BE_NEGATIVE)?,
        HEM_START => h.start_offset = at_least_nothing(value, words::AN_OFFSET_CANNOT_BE_NEGATIVE)?,
        HEM_END => h.end_offset = at_least_nothing(value, words::AN_OFFSET_CANNOT_BE_NEGATIVE)?,
        _ => return Err(words::WHICH_OF_A_HEMS_VALUES.into()),
    }
    Ok(())
}

/// A Break Corner running: its size is the tool's main value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BreakCornerOp {
    pub edges: Vec<ElementRef>,
    pub kind: CornerKind,
}

pub fn break_fields(tool: &FeatureTool) -> Vec<Field> {
    vec![Field {
        label: words::SIZE.text(),
        value: tool.value,
        kind: FieldKind::Length,
        whole: false,
        path: Some("size"),
    }]
}

/// A Corner Relief running. Its size at 0 is enough to take the sharp corner off,
/// and says so (`RELIEF_WORD`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CornerReliefOp {
    pub corners: Vec<ElementRef>,
    pub shape: ReliefShape,
    pub size: f64,
}

/// What a relief's size at 0 stands for.
pub const RELIEF_WORD: cad_words::Msg = words::AT_CORNER;

pub fn relief_fields(r: &CornerReliefOp) -> Vec<Field> {
    vec![Field {
        label: words::SIZE.text(),
        value: r.size,
        kind: FieldKind::Length,
        whole: false,
        path: Some("relief_size"),
    }]
}

pub fn set_relief_field(
    r: &mut CornerReliefOp,
    index: usize,
    value: f64,
) -> Result<(), cad_words::Text> {
    match index {
        0 if value >= 0.0 => r.size = value,
        0 => return Err(words::A_RELIEFS_SIZE_CANNOT_BE_NEGATIVE.into()),
        _ => return Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into()),
    }
    Ok(())
}

/// A notch's depth unless typed, mm (`cad_features::NOTCH_DEPTH`).
pub const NOTCH_DEPTH: f64 = 1.0;

/// A Bend Notch running: the bends picked, or every bend of the
/// sheet a face is picked on.
#[derive(Clone, Debug, PartialEq)]
pub struct BendNotchOp {
    pub bends: Vec<ElementRef>,
    pub all: bool,
    pub shape: crate::tool_words::NotchShape,
    pub depth: f64,
}

impl Default for BendNotchOp {
    fn default() -> Self {
        BendNotchOp {
            bends: vec![],
            all: false,
            shape: Default::default(),
            depth: NOTCH_DEPTH,
        }
    }
}

pub fn notch_fields(n: &BendNotchOp) -> Vec<Field> {
    vec![Field {
        label: words::SIZE.text(),
        value: n.depth,
        kind: FieldKind::Length,
        whole: false,
        path: Some("notch_depth"),
    }]
}

pub fn set_notch_field(
    n: &mut BendNotchOp,
    index: usize,
    value: f64,
) -> Result<(), cad_words::Text> {
    match index {
        0 if value > 0.0 => n.depth = value,
        0 => return Err(words::A_NOTCHS_SIZE_MUST_BE_MORE.into()),
        _ => return Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into()),
    }
    Ok(())
}

/// A Sketched Bend or a Jog running. Its line is its target; a
/// bend's angle, a jog's offset, is the tool's main value. A radius at 0 is the
/// sheet's own, said in its field ([`bend_empty_word`]).
#[derive(Clone, Debug, PartialEq)]
pub struct LineBendOp {
    /// Degrees from flat: a Jog's (a Sketched Bend's is the main value).
    pub angle: f64,
    pub radius: f64,
    pub position: LinePosition,
    pub flip: bool,
    pub other_side: bool,
}

impl Default for LineBendOp {
    fn default() -> Self {
        LineBendOp {
            angle: 90.0,
            radius: 0.0,
            position: LinePosition::Centred,
            flip: false,
            other_side: false,
        }
    }
}

fn angle_field(value: f64) -> Field {
    Field {
        label: words::ANGLE.text(),
        value,
        kind: FieldKind::Angle,
        whole: false,
        path: Some("angle"),
    }
}

fn length_field(label: &'static str, value: f64, path: &'static str) -> Field {
    Field {
        label,
        value,
        kind: FieldKind::Length,
        whole: false,
        path: Some(path),
    }
}

pub fn bend_fields(tool: &FeatureTool, b: &LineBendOp) -> Vec<Field> {
    vec![
        angle_field(tool.value),
        length_field(RADIUS.text(), b.radius, "radius"),
    ]
}

pub fn jog_fields(tool: &FeatureTool, b: &LineBendOp) -> Vec<Field> {
    vec![
        length_field(words::OFFSET.text(), tool.value, "jog_offset"),
        angle_field(b.angle),
        length_field(RADIUS.text(), b.radius, "radius"),
    ]
}

/// Whether field `label` at 0 follows the sheet, and what it says then.
pub fn bend_empty_word(label: &str) -> Option<&'static str> {
    (label == RADIUS.text()).then(|| words::SHEETS.text())
}

fn set_radius(b: &mut LineBendOp, value: f64) -> Result<(), cad_words::Text> {
    if value < 0.0 {
        return Err(words::A_BEND_RADIUS_CANNOT_BE_NEGATIVE.into());
    }
    b.radius = value;
    Ok(())
}

pub fn set_bend_field(b: &mut LineBendOp, index: usize, value: f64) -> Result<(), cad_words::Text> {
    match index {
        1 => set_radius(b, value),
        _ => Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into()),
    }
}

pub fn set_jog_field(b: &mut LineBendOp, index: usize, value: f64) -> Result<(), cad_words::Text> {
    match index {
        1 if value > 0.0 && value <= 179.0 => b.angle = value,
        1 => return Err(words::A_BENDS_ANGLE_IS_MORE_THAN.into()),
        2 => return set_radius(b, value),
        _ => return Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into()),
    }
    Ok(())
}

/// A Closed Corner running: its gap is the tool's main value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClosedCornerOp {
    pub faces: Vec<ElementRef>,
    pub meet: CornerMeet,
}

pub fn closed_fields(tool: &FeatureTool) -> Vec<Field> {
    vec![length_field(words::GAP.text(), tool.value, "gap")]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_edit::Target;
    use crate::feature_ops::{Op, OpKind};
    use cad_core::ids::ObjectName;
    use cad_protocol::methods::feature::{PickRef, ToolCall};
    use glam::DVec3;

    /// An edit of `kind` opened on `call`, as the app opens one
    /// (`tool_bind::open_call`).
    fn reopened(kind: OpKind, call: &ToolCall) -> FeatureTool {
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

    /// `t` on its contract, `edges` in its box, as the app runs it.
    fn edges_on(t: &mut FeatureTool, edges: &[ElementRef]) {
        let tool = crate::tool_bind::contract_of(t.kind).unwrap();
        let o = crate::tool_bind::options_of(t);
        let mut on = crate::tool_model::OnContract::new(tool, &o);
        for e in edges {
            on.inputs.put(
                "edges",
                cad_tools::Pick::new(
                    cad_tools::Element::Edge(None),
                    e.object.clone(),
                    e.element.as_str(),
                ),
            );
        }
        t.contract = Some(on);
        crate::tool_bind::sync(t);
    }

    /// Its thickness is the tool's main value, which opens by another way
    /// than its other fields: nothing clicked there took until the kind was
    /// on `OpKind::has_value`.
    #[test]
    fn its_thickness_takes_what_is_typed() {
        let mut t = FeatureTool::start_op(
            OpKind::BaseFlange,
            ObjectName::from("Part"),
            Target::Pending,
            2.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        t.focus_field(0);
        assert!(t.entry.is_some(), "Click to open");
        for c in "3.5".chars() {
            assert!(t.type_char(c), "{c} types");
        }
        assert!(t.tab());
        assert_eq!(t.value, 3.5);

        t.focus_field(0);
        for c in "-1".chars() {
            assert!(t.type_char(c), "{c} types");
        }
        assert!(!t.tab(), "a thickness has no way round");
        assert_eq!(t.value, 3.5);
    }

    #[test]
    fn it_waits_for_a_k_it_was_told() {
        let mut b = BaseFlangeOp::default();
        assert!(wants_k(&b), "no K to start with");
        set_field(&mut b, 2, 0.0).unwrap();
        assert!(wants_k(&b), "none is not an answer");
        set_field(&mut b, 2, 0.4).unwrap();
        assert!(!wants_k(&b));
        assert_eq!(b.k(), 0.4);
    }

    #[test]
    fn a_closed_sketch_is_a_plate_and_an_open_one_has_a_depth() {
        use cad_protocol::sketch::{Geometry, GeometryItem, SketchState};
        let of = |pts: &[[f64; 2]]| SketchState {
            geometry: pts
                .windows(2)
                .enumerate()
                .map(|(i, w)| GeometryItem {
                    id: cad_sketch::GeoId(i as i32),
                    geometry: Geometry::Line {
                        start: w[0],
                        end: w[1],
                    },
                    construction: false,
                })
                .collect(),
            ..Default::default()
        };
        let open = of(&[[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]]);
        let shut = of(&[[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [0.0, 0.0]]);
        assert!(!closes(&open));
        assert!(closes(&shut));
        let t = FeatureTool::start_op(
            OpKind::BaseFlange,
            ObjectName::from("Part"),
            Target::Pending,
            2.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        let plate = BaseFlangeOp {
            closed: true,
            ..Default::default()
        };
        assert!(fields(&t, &plate).iter().all(|f| f.label != DEPTH));
        assert!(
            fields(&t, &BaseFlangeOp::default())
                .iter()
                .any(|f| f.label == DEPTH)
        );
    }

    #[test]
    fn it_refuses_what_makes_no_bend() {
        let mut b = BaseFlangeOp::default();
        assert!(set_field(&mut b, 1, 0.0).is_err());
        assert!(set_field(&mut b, 2, 1.5).is_err());
        assert!(set_field(&mut b, 2, -0.1).is_err());
    }

    #[test]
    fn a_rule_given_otherwise_is_kept_through_an_edit() {
        // its call's K 0: the sheet's Bend Rule (an allowance, a table) kept
        let call = ToolCall::of(&cad_tools::BASE_FLANGE)
            .with_picks("profile", [PickRef::whole("Sketch")])
            .with_param("sheet_thickness", 2.0)
            .with_param("radius", 3.0)
            .with_param("k", 0.0)
            .with_param("depth", 30.0)
            .with_choice("sheet_side", "two")
            .with_switch("mid_depth", true);
        let mut t = reopened(OpKind::BaseFlange, &call);
        assert_eq!(t.value, 2.0);
        let Some(Op::BaseFlange(b)) = t.op.clone() else {
            panic!("a Base Flange")
        };
        assert!(b.kept && !wants_k(&b));
        assert_eq!((b.side, b.mid_depth, b.radius), (SheetSide::Two, true, 3.0));
        // and its call says so again
        let again = crate::tool_bind::call_of(&t).unwrap();
        assert_eq!(again.param("k"), Some(0.0));
        // a K typed is its rule from there
        if let Some(Op::BaseFlange(b)) = t.op.as_mut() {
            set_field(b, 2, 0.4).unwrap();
        }
        assert_eq!(
            crate::tool_bind::call_of(&t).and_then(|c| c.param("k")),
            Some(0.4)
        );
    }

    #[test]
    fn a_flange_says_what_a_size_at_zero_follows() {
        let mut e = EdgeFlangeOp::default();
        assert_eq!(empty_word(RADIUS_FIELD), Some("Sheet's"));
        assert_eq!(empty_word(WIDTH_FIELD), Some("Thickness"));
        assert_eq!(
            empty_word(GAP_FIELD),
            None,
            "a corner's gap is always typed"
        );
        assert!(set_edge_field(&mut e, GAP_FIELD, 0.0).is_err());
        assert!(set_edge_field(&mut e, ANGLE_FIELD, 180.0).is_err());
        assert!(set_edge_field(&mut e, START_FIELD, -1.0).is_err());
        set_edge_field(&mut e, ANGLE_FIELD, 45.0).unwrap();
        assert_eq!(e.angle, 45.0);
    }

    #[test]
    fn a_flange_with_no_edge_builds_nothing_and_comes_back_as_it_was() {
        let mut t = FeatureTool::start_op(
            OpKind::EdgeFlange,
            ObjectName::from("Part"),
            Target::Op,
            25.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        let e = EdgeFlangeOp::default();
        edges_on(&mut t, &[]);
        assert!(t.waiting() && t.build().is_none());
        let edge = ElementRef {
            object: "Part".into(),
            element: cad_core::ids::ElementName("Edge3".into()),
        };
        let with = EdgeFlangeOp {
            edges: vec![edge.clone()],
            radius: 1.5,
            gap: 0.5,
            ..e
        };
        t.op = Some(Op::EdgeFlange(with.clone()));
        edges_on(&mut t, &[edge]);
        t.value = 30.0;
        let call = crate::tool_bind::call_of(&t).expect("a call");
        let back = reopened(OpKind::EdgeFlange, &call);
        assert_eq!(back.value, 30.0);
        assert_eq!(back.op, Some(Op::EdgeFlange(with)));
    }

    #[test]
    fn a_hem_round_trips_through_its_spec() {
        let mut tool = FeatureTool::start_op(
            OpKind::Hem,
            "Part".into(),
            crate::feature_edit::Target::Op,
            12.0,
            glam::DVec3::ZERO,
            glam::DVec3::Z,
        );
        tool.value = 12.0;
        let h = HemOp {
            edges: vec![ElementRef {
                object: "Part".into(),
                element: cad_core::ids::ElementName("Edge1".into()),
            }],
            kind: HemKind::Teardrop,
            radius: 3.0,
            angle: 200.0,
            flip: true,
            ..Default::default()
        };
        edges_on(&mut tool, &[]);
        assert!(tool.build().is_none(), "no edge yet");
        tool.op = Some(Op::Hem(h.clone()));
        edges_on(&mut tool, &h.edges);
        let call = crate::tool_bind::call_of(&tool).expect("it has an edge");
        let back = reopened(OpKind::Hem, &call);
        assert_eq!(back.op, Some(Op::Hem(h.clone())));
        assert_eq!(back.value, 12.0);
        // what it leaves at 0 goes to the engine as 0: its kind's own
        tool.op = Some(Op::Hem(HemOp {
            edges: h.edges.clone(),
            ..Default::default()
        }));
        let c = crate::tool_bind::call_of(&tool).unwrap();
        assert_eq!(
            (c.param("hem_gap"), c.param("hem_radius")),
            (Some(0.0), Some(0.0))
        );
        assert_eq!(hem_empty_word(HemKind::Open, HEM_GAP), Some("Thickness"));
        assert_eq!(
            hem_empty_word(HemKind::Rolled, HEM_ANGLE),
            Some("270\u{b0}")
        );
    }
}
