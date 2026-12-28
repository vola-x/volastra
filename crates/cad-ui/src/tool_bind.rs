//! Where a tool on its contract meets what is not on contracts yet,
//! in one place: what an element
//! of the part open is as a [`Pick`] (the view's click, a selection made
//! first, an edit's references), the tool's options as the contract names
//! them, and its inputs carried into the per-feature fields its spec is
//! built from (and back, opening an edit), until the protocol takes the
//! contract's shape (`{tool, inputs, params, options}`). Nothing here draws,
//! lights or picks: that is the frame's,
//! the same for every tool. GPUI-free.

use crate::app_state::{OpenDocument, region_element, region_index};
use crate::feature_edit::{FeatureTool, PlaneRef, Target, ToolKind};
use crate::feature_ops::{Op, OpKind, TurnEnd};
use crate::tool_model::OnContract;
use crate::tool_words::{BodyMove, CombineOperation, PlaneMethod, Profile, ThinSide, WorldAxis};
use cad_core::ids::{ElementName, ObjectName};
use cad_protocol::methods::feature::{ElementRef, Operation, OptValue, PickRef, ToolCall};
use cad_tools::{Element, FaceFacts, Input, Options, Pick, Tool, Value};
use cad_words::Shown;
use cad_words::ui::tool_bind as words;
use glam::DVec3;

/// A pick's reference as the protocol says it.
pub fn wire(r: &cad_core::ids::ElementRef) -> ElementRef {
    ElementRef {
        object: r.object.clone(),
        element: r.element.clone(),
    }
}

/// A protocol reference as a pick's.
pub fn core(r: &ElementRef) -> cad_core::ids::ElementRef {
    cad_core::ids::ElementRef {
        object: r.object.clone(),
        element: r.element.clone(),
    }
}

/// The contract a tool kind is drawn from, once it is on the one panel
/// (`cad_tools::ON_PANEL`).
pub fn contract_of(kind: ToolKind) -> Option<&'static Tool> {
    match kind {
        ToolKind::Loft => Some(&cad_tools::LOFT),
        ToolKind::Extrude => Some(&cad_tools::EXTRUDE),
        ToolKind::Fillet => Some(&cad_tools::FILLET),
        ToolKind::Op(OpKind::Revolve) => Some(&cad_tools::REVOLVE),
        ToolKind::Op(OpKind::Sweep) => Some(&cad_tools::SWEEP),
        ToolKind::Op(OpKind::Draft) => Some(&cad_tools::DRAFT),
        ToolKind::Op(OpKind::Shell) => Some(&cad_tools::SHELL),
        ToolKind::Op(OpKind::Mirror) => Some(&cad_tools::MIRROR),
        ToolKind::Op(OpKind::Combine) => Some(&cad_tools::COMBINE),
        ToolKind::Op(OpKind::DeleteBody) => Some(&cad_tools::DELETE_BODY),
        ToolKind::Op(OpKind::Hole) => Some(&cad_tools::HOLE),
        ToolKind::Op(OpKind::LinearPattern) => Some(&cad_tools::LINEAR_PATTERN),
        ToolKind::Op(OpKind::CircularPattern) => Some(&cad_tools::CIRCULAR_PATTERN),
        ToolKind::Op(OpKind::MoveBodies) => Some(&cad_tools::MOVE_BODIES),
        ToolKind::Op(OpKind::Scale) => Some(&cad_tools::SCALE),
        ToolKind::Boundary => Some(&cad_tools::BOUNDARY),
        ToolKind::Velar => Some(&cad_tools::VELAR),
        ToolKind::Knit => Some(&cad_tools::KNIT),
        ToolKind::Op(OpKind::ProjectedCurve) => Some(&cad_tools::PROJECTED_CURVE),
        ToolKind::Op(OpKind::BridgeCurve) => Some(&cad_tools::BRIDGE_CURVE),
        ToolKind::Op(OpKind::BaseFlange) => Some(&cad_tools::BASE_FLANGE),
        ToolKind::Op(OpKind::EdgeFlange) => Some(&cad_tools::EDGE_FLANGE),
        ToolKind::Op(OpKind::Hem) => Some(&cad_tools::HEM),
        ToolKind::Op(OpKind::NormalCut) => Some(&cad_tools::NORMAL_CUT),
        ToolKind::Op(OpKind::BreakCorner) => Some(&cad_tools::BREAK_CORNER),
        ToolKind::Op(OpKind::CornerRelief) => Some(&cad_tools::CORNER_RELIEF),
        ToolKind::Op(OpKind::BendNotch) => Some(&cad_tools::BEND_NOTCH),
        ToolKind::Op(OpKind::SketchedBend) => Some(&cad_tools::SKETCHED_BEND),
        ToolKind::Op(OpKind::Jog) => Some(&cad_tools::JOG),
        ToolKind::Op(OpKind::Tab) => Some(&cad_tools::TAB),
        ToolKind::Op(OpKind::ClosedCorner) => Some(&cad_tools::CLOSED_CORNER),
        ToolKind::Op(OpKind::Cut) => Some(&cad_tools::CUT),
        ToolKind::Op(OpKind::Thicken) => Some(&cad_tools::THICKEN),
        ToolKind::Op(OpKind::OffsetSurface) => Some(&cad_tools::OFFSET_SURFACE),
        ToolKind::Op(OpKind::ExtendSurface) => Some(&cad_tools::EXTEND_SURFACE),
        ToolKind::Op(OpKind::DeleteFace) => Some(&cad_tools::DELETE_FACE),
        ToolKind::Op(OpKind::RepairSurface) => Some(&cad_tools::REPAIR_SURFACE),
        ToolKind::Op(OpKind::SplitSurface) => Some(&cad_tools::SPLIT_SURFACE),
        ToolKind::Op(OpKind::Axis) => Some(&cad_tools::REF_AXIS),
        ToolKind::Op(OpKind::Point) => Some(&cad_tools::REF_POINT),
        ToolKind::Plane => Some(&cad_tools::REF_PLANE),
        ToolKind::Op(OpKind::Import) => Some(&cad_tools::IMPORT),
    }
}

/// The tool a call is of; none for one the app has no tool for.
pub fn kind_of_call(call: &ToolCall) -> Option<ToolKind> {
    Some(match call.tool.as_str() {
        "feature.fillet" => ToolKind::Fillet,
        "feature.knit" => ToolKind::Knit,
        "feature.extrude" => ToolKind::Extrude,
        "feature.loft" => ToolKind::Loft,
        "feature.boundary" => ToolKind::Boundary,
        "feature.velar" => ToolKind::Velar,
        "feature.import" => ToolKind::Op(OpKind::Import),
        "feature.delete_body" => ToolKind::Op(OpKind::DeleteBody),
        "feature.shell" => ToolKind::Op(OpKind::Shell),
        "feature.draft" => ToolKind::Op(OpKind::Draft),
        "feature.combine" => ToolKind::Op(OpKind::Combine),
        "feature.mirror" => ToolKind::Op(OpKind::Mirror),
        "feature.linear_pattern" => ToolKind::Op(OpKind::LinearPattern),
        "feature.circular_pattern" => ToolKind::Op(OpKind::CircularPattern),
        "feature.move_bodies" => ToolKind::Op(OpKind::MoveBodies),
        "feature.scale" => ToolKind::Op(OpKind::Scale),
        "feature.hole" => ToolKind::Op(OpKind::Hole),
        "feature.cut_bodies" => ToolKind::Op(OpKind::Cut),
        "feature.thicken" => ToolKind::Op(OpKind::Thicken),
        "feature.offset_surface" => ToolKind::Op(OpKind::OffsetSurface),
        "feature.extend_surface" => ToolKind::Op(OpKind::ExtendSurface),
        "feature.delete_face" => ToolKind::Op(OpKind::DeleteFace),
        "feature.repair_surface" => ToolKind::Op(OpKind::RepairSurface),
        "feature.split_surface" => ToolKind::Op(OpKind::SplitSurface),
        "feature.base_flange" => ToolKind::Op(OpKind::BaseFlange),
        "feature.edge_flange" => ToolKind::Op(OpKind::EdgeFlange),
        "feature.hem" => ToolKind::Op(OpKind::Hem),
        "feature.normal_cut" => ToolKind::Op(OpKind::NormalCut),
        "feature.break_corner" => ToolKind::Op(OpKind::BreakCorner),
        "feature.corner_relief" => ToolKind::Op(OpKind::CornerRelief),
        "feature.bend_notch" => ToolKind::Op(OpKind::BendNotch),
        "feature.sketched_bend" => ToolKind::Op(OpKind::SketchedBend),
        "feature.jog" => ToolKind::Op(OpKind::Jog),
        "feature.tab" => ToolKind::Op(OpKind::Tab),
        "feature.closed_corner" => ToolKind::Op(OpKind::ClosedCorner),
        "feature.plane" => ToolKind::Plane,
        "feature.axis" => ToolKind::Op(OpKind::Axis),
        "feature.point" => ToolKind::Op(OpKind::Point),
        "feature.projected_curve" => ToolKind::Op(OpKind::ProjectedCurve),
        "feature.bridge_curve" => ToolKind::Op(OpKind::BridgeCurve),
        "feature.revolve" => ToolKind::Op(OpKind::Revolve),
        "feature.sweep" => ToolKind::Op(OpKind::Sweep),
        _ => return None,
    })
}

/// The tool's call, as its contract has it now: each input that exists under its options,
/// its picks in order with their own say (a curve's way of meeting,
/// whether a chain runs on, a Tangent edge's other face), those lost
/// left out; each option that exists, as chosen; each param that exists,
/// its value (`param_of`). None off its contract.
pub fn call_of(t: &FeatureTool) -> Option<ToolCall> {
    // an Import's is its own: its file, its ticks (`ImportOp::call`)
    if let Some(Op::Import(i)) = &t.op {
        return Some(i.call());
    }
    let on = t.contract.as_ref()?;
    let o = options_of(t);
    let mut call = ToolCall::of(on.tool);
    let live = on.live();
    for input in on.tool.inputs_now(&o) {
        let picks: Vec<PickRef> = live
            .of(input.id)
            .iter()
            .map(|p| {
                let (object, element) = named(input, p);
                let mut r = PickRef {
                    object,
                    element,
                    inside: p.inside,
                    at: p.point,
                    // none for a pick its input gives no choice (a fill's
                    // sketch curve), whatever was kept for it before
                    choice: input
                        .each
                        .filter(|each| each.on.check(&p.element).is_ok())
                        .and(on.each_of(input.id, &p.at))
                        .map(str::to_owned),
                    joined: on.joined_of(input.id, &p.at),
                    other_face: on.other_face_of(input.id, &p.at),
                };
                // a place on a face (a hole's): the face, and where on it
                if p.element == Element::Place {
                    r.element = face_of_place(&p.at).element;
                    r.at = place_point(p).map(|q| q.to_array());
                }
                r
            })
            .collect();
        if !picks.is_empty() {
            call.inputs.insert(input.id.to_owned(), picks);
        }
    }
    for opt in on.tool.options_now(&o) {
        // what it does as the user forced it (Auto: the build decides, as the
        // way it is dragged or what it turns into says), not as last built
        if opt.id == "operation" {
            match t.operation {
                Operation::Add => call
                    .options
                    .insert(opt.id.into(), OptValue::Choice("add".into())),
                Operation::Cut => call
                    .options
                    .insert(opt.id.into(), OptValue::Choice("cut".into())),
                Operation::Auto => None,
            };
            continue;
        }
        let value = match opt.kind {
            cad_tools::OptKind::Switch { .. } => OptValue::Switch(on.tool.is_on(&o, opt.id)),
            cad_tools::OptKind::OneOf { .. } => match on.tool.chosen(&o, opt.id) {
                Some(c) => OptValue::Choice(c.to_owned()),
                None => continue,
            },
            // words of the user's, from the tool's own fields (an Import's
            // call is its own: `import_call`)
            cad_tools::OptKind::Text => continue,
        };
        call.options.insert(opt.id.to_owned(), value);
    }
    for p in on.tool.params_now(&o) {
        if let Some(v) = param_of(t, p.id) {
            call.params.insert(p.id.to_owned(), v);
        }
    }
    // the way the view looked as Cut began
    if let Some(Op::Cut(c)) = &t.op {
        call.view = c.view;
    }
    Some(call)
}

/// What a pick names to the engine, as its input's set takes it: a face
/// standing for its body or its feature is that body or feature, whole (a
/// call names one by its object).
fn named(input: &Input, p: &Pick) -> (ObjectName, ElementName) {
    let whole = |o: &Option<ObjectName>| o.clone().map(|o| (o, ElementName(String::new())));
    match input.set.check(&p.element) {
        Ok(cad_tools::Taken::Body) => whole(&p.owner),
        Ok(cad_tools::Taken::Feature) => whole(&p.made_by),
        Ok(cad_tools::Taken::Sketch) => whole(&Some(p.at.object.clone())),
        _ => None,
    }
    .unwrap_or_else(|| (p.at.object.clone(), p.at.element.clone()))
}

/// A call's options into the tool's fields, as `options_of` reads them
/// (those its params do not already say: a fillet's type is its size's
/// sign).
fn take_options(t: &mut FeatureTool, call: &ToolCall) {
    use crate::tool_words::{
        CornerKind, CutMode, DeleteFaceOption, FlangeFrom, FlangePosition, HemKind, HoleFit,
        HoleType, NotchShape, ReliefKind, ReliefShape, SheetSide, SurfaceExtension, ThickenResult,
    };
    let relief_kind = |c: Option<&str>| match c {
        Some("obround") => ReliefKind::Obround,
        Some("tear") => ReliefKind::Tear,
        _ => ReliefKind::Rectangular,
    };
    let word = |c: &str| serde_json::Value::String(c.to_owned());
    // a pattern's merge is its own (of bodies), read below
    let pattern = matches!(t.op, Some(Op::Pattern(_)));
    for (id, v) in options_in_order(t.kind, call) {
        let (choice, on) = match v {
            OptValue::Choice(c) => (Some(c.as_str()), false),
            OptValue::Switch(on) => (None, *on),
        };
        // an extrude's ends, Direction 2, drafts
        if t.kind == ToolKind::Extrude && extrude_option(t, id, choice, on) {
            continue;
        }
        match (&mut t.op, id.as_str()) {
            (None, "knit_result") if t.kind == ToolKind::Knit => t.solid = choice == Some("solid"),
            // what a solid tool makes: a solid, a thin wall or a surface; what it
            // does, as built (forced, as an edit's is); whether it merges
            (_, "result") => match choice {
                Some("surface") => t.surface = true,
                Some("thin") => {
                    t.surface = false;
                    if t.thin.is_none() {
                        t.thin = Some((1.0, ThinSide::Outside));
                    }
                }
                _ => {
                    t.surface = false;
                    t.thin = None;
                }
            },
            (_, "thin_side") => {
                if let (Some((_, side)), Some(Ok(s))) = (
                    t.thin.as_mut(),
                    choice.map(|c| serde_json::from_value::<ThinSide>(word(c))),
                ) {
                    *side = s;
                }
            }
            (_, "operation") => {
                let op = match choice {
                    Some("add") => Operation::Add,
                    Some("cut") => Operation::Cut,
                    _ => Operation::Auto,
                };
                t.operation = op;
                if t.kind.adds_or_cuts() {
                    t.applied = Some(op);
                }
            }
            (_, "merge") if !pattern => t.merge = on,
            // a loft's: straight between, back to the first
            // a fill's edges all meeting alike (each edge's own its pick's)
            (None, "contact") if t.kind.fills() => {
                t.contact = match choice {
                    Some("tangent") => crate::tool_words::Contact::Tangent,
                    Some("curvature") => crate::tool_words::Contact::Curvature,
                    _ => crate::tool_words::Contact::Contact,
                }
            }
            (None, "ruled") => t.ruled = on,
            (None, "closed") => t.closed = on,
            (None, "relax") if t.kind == ToolKind::Velar => t.relax = on,
            (Some(Op::Revolve(r)), "end") => {
                r.end = match choice {
                    Some("mid_plane") => TurnEnd::MidPlane,
                    Some("two_directions") => TurnEnd::TwoWays,
                    _ => TurnEnd::OneWay,
                }
            }
            (Some(Op::Sweep(w)), "twist") => {
                w.twist = if choice == Some("natural") {
                    crate::tool_words::SweepTwist::Natural
                } else {
                    crate::tool_words::SweepTwist::None
                }
            }
            // how a plane, an axis or a point is placed: as it was made, kept
            (None, "plane_method") if t.kind == ToolKind::Plane => {
                if let Some(m) = choice.and_then(plane_method_of) {
                    t.plane_method = m;
                    t.plane_chosen = true;
                }
            }
            (Some(Op::RefGeom(g)), "axis_method") => {
                if let Some(Ok(m)) = choice.map(|c| serde_json::from_value(word(c))) {
                    g.axis_method = m;
                    g.chosen = true;
                }
            }
            (Some(Op::RefGeom(g)), "point_method") => {
                if let Some(Ok(m)) = choice.map(|c| serde_json::from_value(word(c))) {
                    g.point_method = m;
                    g.chosen = true;
                }
            }
            // its thickness below none is outward
            (Some(Op::Shell(_)), "walls") if choice == Some("outward") => t.value = -t.value.abs(),
            (Some(Op::Bodies(b)), "combine") => {
                b.operation = match choice {
                    Some("subtract") => CombineOperation::Subtract,
                    Some("common") => CombineOperation::Common,
                    _ => CombineOperation::Add,
                }
            }
            (Some(Op::Pattern(p)), "of") => p.copies.bodies = choice == Some("bodies"),
            (Some(Op::Pattern(_)), "merge") => t.merge = on,
            (Some(Op::Pattern(p)), "second") => p.second_on = on,
            (Some(Op::Pattern(p)), "equal") => p.equal = on,
            (Some(Op::Hole(h)), "hole") => {
                if let Some(Ok(k)) = choice.map(|c| serde_json::from_value::<HoleType>(word(c))) {
                    h.hole = k;
                }
            }
            (Some(Op::Hole(h)), "fit") => {
                if let Some(Ok(f)) = choice.map(|c| serde_json::from_value::<HoleFit>(word(c))) {
                    h.fit = f;
                }
            }
            (Some(Op::Hole(h)), "size") => {
                if let Some(c) = choice {
                    h.size = c.to_owned();
                }
            }
            (Some(Op::Hole(h)), "end") => h.through = choice == Some("through_all"),
            (Some(Op::Bodies(b)), "how") => {
                if let Some(how) = choice.and_then(crate::feature_move::parse_how) {
                    b.moving.how = how;
                }
            }
            (Some(Op::Bodies(b)), "about") => {
                let m = &mut b.moving;
                m.about = match choice {
                    Some("x") => Some(WorldAxis::X),
                    Some("y") => Some(WorldAxis::Y),
                    Some("axis" | "line") => None,
                    _ => Some(WorldAxis::Z),
                };
                // the line through two points (Freestyle Rotate's)
                m.line = match choice {
                    Some("line") => m.line.or(Some([glam::DVec3::ZERO, glam::DVec3::Z])),
                    _ => None,
                };
            }
            (Some(Op::Bodies(b)), "copy") => b.moving.copy = on,
            // faces and edges moved on their body
            (Some(Op::Bodies(b)), "move_faces") => b.on_faces = on,
            // Orientation and Pivot
            (Some(Op::Bodies(b)), "orientation") => {
                let plane = choice == Some("plane");
                if b.kind == OpKind::Scale {
                    b.scaling.on_plane = plane;
                } else {
                    b.moving.on_plane = plane;
                }
            }
            (Some(Op::Bodies(b)), "pivot") => {
                b.moving.pivot = choice
                    .and_then(crate::feature_move::BodyPivot::parse)
                    .unwrap_or_default()
            }
            (Some(Op::Bodies(b)), "scale_about") => {
                let s = &mut b.scaling;
                s.about = crate::feature_bodyops::ScaleAbout::of_word(choice);
                // the line through two points (Freestyle Scale's)
                if s.about == crate::feature_bodyops::ScaleAbout::Line && s.line.is_none() {
                    s.line = Some([glam::DVec3::ZERO, glam::DVec3::X]);
                }
            }
            (Some(Op::Bodies(b)), "uniform") => b.scaling.uniform = on,
            (Some(Op::Bodies(b)), "turn_after") => b.moving.turn_after = on,
            // Thicken's side: Mid Plane, or its thickness's sign
            (Some(Op::Surface(sf)), "side") => {
                sf.both = choice == Some("both");
                if choice == Some("side2") {
                    t.value = -t.value.abs();
                }
            }
            (Some(Op::Surface(sf)), "thicken_op") if choice == Some("cut") => {
                sf.result = ThickenResult::Cut
            }
            (Some(Op::Surface(sf)), "thicken_merge") if on && sf.result != ThickenResult::Cut => {
                sf.result = ThickenResult::Add
            }
            (Some(Op::Surface(sf)), "delete_option") => {
                sf.option = match choice {
                    Some("patch") => DeleteFaceOption::Patch,
                    Some("fill") => DeleteFaceOption::Fill,
                    _ => DeleteFaceOption::Delete,
                }
            }
            (Some(Op::Surface(sf)), "tangent") => sf.tangent = on,
            (Some(Op::Surface(sf)), "extension") => {
                sf.extension = match choice {
                    Some("linear") => SurfaceExtension::Linear,
                    _ => SurfaceExtension::SameSurface,
                }
            }
            (Some(Op::Surface(sf)), "extend") => sf.extend = on,
            (Some(Op::Cut(c)), "mode") => {
                c.mode = if choice == Some("mutual") {
                    CutMode::Mutual
                } else {
                    CutMode::Standard
                }
            }
            (Some(Op::BaseFlange(b)), "sheet_side") => {
                b.side = match choice {
                    Some("two") => SheetSide::Two,
                    Some("mid") => SheetSide::Mid,
                    _ => SheetSide::One,
                }
            }
            (Some(Op::BaseFlange(b)), "mid_depth") => b.mid_depth = on,
            (Some(Op::EdgeFlange(e)), "flange_from") => {
                e.from = match choice {
                    Some("inner") => FlangeFrom::InnerSharp,
                    Some("tangent") => FlangeFrom::Tangent,
                    _ => FlangeFrom::OuterSharp,
                }
            }
            (Some(Op::EdgeFlange(e)), "flange_position") => {
                e.position = match choice {
                    Some("outside") => FlangePosition::MaterialOutside,
                    Some("bend") => FlangePosition::BendOutside,
                    _ => FlangePosition::MaterialInside,
                }
            }
            (Some(Op::EdgeFlange(e)), "flip") => e.flip = on,
            (Some(Op::EdgeFlange(e)), "relief") => e.relief = relief_kind(choice),
            (Some(Op::Hem(h)), "hem_kind") => {
                h.kind = match choice {
                    Some("open") => HemKind::Open,
                    Some("teardrop") => HemKind::Teardrop,
                    Some("rolled") => HemKind::Rolled,
                    _ => HemKind::Closed,
                }
            }
            (Some(Op::Hem(h)), "hem_position") => h.outside = choice == Some("outside"),
            (Some(Op::Hem(h)), "flip") => h.flip = on,
            (Some(Op::Hem(h)), "relief") => h.relief = relief_kind(choice),
            (Some(Op::BreakCorner(b)), "corner_kind") => {
                b.kind = match choice {
                    Some("round") => CornerKind::Round,
                    Some("notch") => CornerKind::Notch,
                    _ => CornerKind::Chamfer,
                }
            }
            (Some(Op::CornerRelief(c)), "relief_shape") => {
                c.shape = match choice {
                    Some("square") => ReliefShape::Square,
                    Some("obround") => ReliefShape::Obround,
                    _ => ReliefShape::Circular,
                }
            }
            (Some(Op::SketchedBend(b) | Op::Jog(b)), "line_position") => {
                b.position = line_position(choice)
            }
            (Some(Op::SketchedBend(b) | Op::Jog(b)), "flip") => b.flip = on,
            (Some(Op::SketchedBend(b) | Op::Jog(b)), "other_side") => b.other_side = on,
            (Some(Op::ClosedCorner(c)), "corner_meet") => c.meet = corner_meet(choice),
            (Some(Op::BendNotch(n)), "all_bends") => n.all = on,
            (Some(Op::BendNotch(n)), "notch_shape") => {
                n.shape = match choice {
                    Some("square") => NotchShape::Square,
                    Some("round") => NotchShape::Round,
                    _ => NotchShape::V,
                }
            }
            _ => {}
        }
    }
    // a Cut's pieces deleted where they were clicked
    if let Some(Op::Cut(c)) = t.op.as_mut() {
        c.delete = call.input("pieces").iter().filter_map(|p| p.at).collect();
    }
    // a move's main value: its way's first (`feature_move::kept`)
    if let Some(Op::Bodies(b)) = &t.op
        && b.kind == OpKind::MoveBodies
    {
        t.value = crate::feature_move::kept(&b.moving, b.moving.how);
    }
}

/// Param `id`'s value in the tool's fields, as its call carries it.
pub(crate) fn param_of(t: &FeatureTool, id: &str) -> Option<f64> {
    Some(match (&t.op, id) {
        // how far a surface or a curve runs on from its ends
        (_, "start_tension" | "end_tension") => t.tension[tension_end(id)],
        // a fillet's size below none is a chamfer's (`options_of`)
        (None, "radius") if t.kind == ToolKind::Fillet => t.value,
        (None, "size") if t.kind == ToolKind::Fillet => -t.value,
        // a plane's offset or angle, as its method has it
        (None, "offset" | "angle") if t.kind == ToolKind::Plane => t.value,
        // an extrude's distance or offset signed the way Direction 1 goes
        // (the ends past a distance read its sign only); Direction 2's, its
        // drafts
        (None, "distance" | "offset") if t.kind == ToolKind::Extrude => t.value,
        (None, "draft") if t.kind == ToolKind::Extrude => return t.extrude.draft,
        // where it starts, either side of its profile's plane
        (None, "start_offset") if t.kind == ToolKind::Extrude => t.extrude.start_offset,
        (None, "second" | "second_offset" | "draft2") if t.kind == ToolKind::Extrude => {
            let s = t.extrude.second.as_ref()?;
            match id {
                "second" => s.distance.abs(),
                "second_offset" => s.offset.abs(),
                _ => return s.draft,
            }
        }
        // Velar's Relax distance
        (None, "relax_within") if t.kind == ToolKind::Velar => t.value.abs(),
        // a shell's walls their thickness's sign (`walls`)
        (Some(Op::Shell(_)), "thickness") => t.value.abs(),
        // a draft reversed: its angle's sign (the contract's way for it)
        (Some(Op::Draft(d)), "angle") if d.reversed => -t.value,
        (Some(Op::Draft(_)), "angle") => t.value,
        (Some(Op::Hole(_)), "depth") => t.value.abs(),
        // Thicken's side its thickness's sign (`side`); an offset's or an
        // extension's distance signed the way it goes
        (Some(Op::Surface(_)), "thickness") => t.value.abs(),
        (Some(Op::Surface(_)), "distance") => t.value,
        // a thin wall's thickness (a sweep's or a loft's its value)
        (_, "thickness") if t.thin.is_some() => return t.thin_wall().map(|w| w.thickness.0),
        (Some(Op::Revolve(_)), "angle") => t.value,
        (Some(Op::Revolve(r)), "second") => r.second,
        // sheet metal: a value of none (0) is the sheet's own
        (Some(Op::BaseFlange(_)), "sheet_thickness") => t.value,
        (Some(Op::BaseFlange(b)), "radius") => b.radius,
        // its K typed, or 0 for a rule given otherwise (the sheet's Bend Rule's)
        (Some(Op::BaseFlange(b)), "k") => return b.call_k(),
        (Some(Op::BaseFlange(b)), "depth") => b.depth,
        (Some(Op::EdgeFlange(_) | Op::Hem(_)), "length") => t.value,
        (Some(Op::EdgeFlange(e)), _) => match id {
            "angle" => e.angle,
            "radius" => e.radius,
            "start_offset" => e.start_offset,
            "end_offset" => e.end_offset,
            "relief_width" => e.relief_width,
            "relief_depth" => e.relief_depth,
            "gap" => e.gap,
            _ => return None,
        },
        (Some(Op::Hem(h)), _) => match id {
            "hem_gap" => h.gap,
            "hem_radius" => h.radius,
            "hem_angle" => h.angle,
            "start_offset" => h.start_offset,
            "end_offset" => h.end_offset,
            _ => return None,
        },
        (Some(Op::BreakCorner(_)), "size") => t.value,
        (Some(Op::CornerRelief(c)), "relief_size") => c.size,
        (Some(Op::BendNotch(n)), "notch_depth") => n.depth,
        (Some(Op::SketchedBend(_)), "angle") | (Some(Op::Jog(_)), "jog_offset") => t.value,
        (Some(Op::Jog(b)), "angle") => b.angle,
        (Some(Op::SketchedBend(b) | Op::Jog(b)), "radius") => b.radius,
        (Some(Op::ClosedCorner(_)), "gap") => t.value,
        (Some(Op::Pattern(p)), _) => match (p.kind, id) {
            // a linear pattern's spacings signed the way they go
            (OpKind::LinearPattern, "spacing") => t.value,
            (OpKind::LinearPattern, "count") => f64::from(p.count.max(1)),
            (OpKind::LinearPattern, "spacing2") => p.spacing2,
            (OpKind::LinearPattern, "count2") => f64::from(p.count2.max(1)),
            (OpKind::CircularPattern, "count") => t.value.round().max(2.0),
            // a circular pattern reversed: its angle's sign
            (OpKind::CircularPattern, "angle") if p.reversed => -p.angle,
            (OpKind::CircularPattern, "angle") => p.angle,
            _ => return None,
        },
        (Some(Op::Bodies(b)), _) if b.kind == OpKind::Scale => match id {
            "factor" | "x" => t.value,
            "y" => b.scaling.y,
            "z" => b.scaling.z,
            _ => crate::feature_move::line_value(b.scaling.line.as_ref()?, id)?,
        },
        (Some(Op::Bodies(b)), _) if b.kind == OpKind::MoveBodies => {
            let m = &b.moving;
            match id {
                // the way's first is the tool's own value
                "dx" | "distance" | "angle" => t.value,
                "dy" => m.delta[1],
                "dz" => m.delta[2],
                "turn" => m.angle,
                "count" => f64::from(m.count.max(1)),
                _ => crate::feature_move::line_value(m.line.as_ref()?, id)?,
            }
        }
        _ => return None,
    })
}

fn line_position(word: Option<&str>) -> crate::tool_words::LinePosition {
    use crate::tool_words::LinePosition;
    match word {
        Some("inside") => LinePosition::MaterialInside,
        Some("outside") => LinePosition::MaterialOutside,
        _ => LinePosition::Centred,
    }
}

fn corner_meet(word: Option<&str>) -> crate::tool_words::CornerMeet {
    use crate::tool_words::CornerMeet;
    match word {
        Some("butt") => CornerMeet::Butt,
        Some("underlap") => CornerMeet::Underlap,
        _ => CornerMeet::Overlap,
    }
}

/// A call's options in the order they are read, each after every option its
/// conditions read (`Tool::options_read_order`), any its contract does not
/// have last. The call's own order is its map's, alphabetical: an Extrude's
/// `end2` came before `second`, was read while Direction 2 was still off and
/// dropped, and Direction 2 then turned on as Blind, written back by the first
/// change made in the reopened panel.
fn options_in_order(kind: ToolKind, call: &ToolCall) -> Vec<(&String, &OptValue)> {
    let mut out: Vec<(&String, &OptValue)> = call.options.iter().collect();
    if let Some(tool) = contract_of(kind) {
        let order = tool.options_read_order();
        let rank = |id: &str| order.iter().position(|o| o.id == id);
        out.sort_by_key(|(id, _)| rank(id).unwrap_or(usize::MAX));
    }
    out
}

/// An extrude's option of a call into its fields: its ends, what they stop
/// short of or past, Direction 2 and the drafts. False for one not its.
fn extrude_option(t: &mut FeatureTool, id: &str, choice: Option<&str>, on: bool) -> bool {
    use crate::feature_edit::End;
    use crate::feature_extrude::{DRAFT, Second};
    let end = || choice.and_then(End::parse).unwrap_or(End::Blind);
    let e = &mut t.extrude;
    match id {
        "start" => {
            e.start = choice
                .and_then(crate::feature_extrude::Start::parse)
                .unwrap_or_default()
        }
        "end" => t.end = end(),
        "offset_past" => e.past = on,
        "flip" => e.flip = on,
        "draft" if !on => e.draft = None,
        "draft" => e.draft = Some(e.draft.unwrap_or(DRAFT)),
        "draft_outward" => e.draft_outward = on,
        "second" if !on => e.second = None,
        "second" => {
            e.second.get_or_insert_with(Second::blind);
        }
        "end2" | "offset_past2" | "draft2" | "draft2_outward" => {
            let Some(s) = e.second.as_mut() else {
                return true;
            };
            match id {
                "end2" => s.end = end(),
                "offset_past2" => s.past = on,
                "draft2" if !on => s.draft = None,
                "draft2" => s.draft = Some(s.draft.unwrap_or(DRAFT)),
                _ => s.draft_outward = on,
            }
        }
        _ => return false,
    }
    true
}

/// A call's params into the tool's fields, as `param_of` reads them.
fn take_params(t: &mut FeatureTool, call: &ToolCall) {
    let whole = |v: f64| v.round().max(1.0) as u32;
    let thin_walled = matches!(t.kind, ToolKind::Loft | ToolKind::Extrude)
        || matches!(t.op, Some(Op::Revolve(_) | Op::Sweep(_)));
    for (id, &v) in &call.params {
        match (&mut t.op, id.as_str()) {
            // (a bridge's ends keep theirs too)
            (op, "start_tension" | "end_tension") => {
                let at = tension_end(id);
                t.tension[at] = v;
                if let Some(Op::Bridging(b)) = op {
                    b.ends[at].tension = v;
                }
            }
            (None, "radius") if t.kind == ToolKind::Fillet => t.value = v,
            (None, "size") if t.kind == ToolKind::Fillet => t.value = -v,
            (None, "offset" | "angle") if t.kind == ToolKind::Plane => t.value = v,
            (None, "distance" | "offset") if t.kind == ToolKind::Extrude => t.value = v,
            (None, "start_offset") if t.kind == ToolKind::Extrude => t.extrude.start_offset = v,
            (None, "draft") if t.kind == ToolKind::Extrude => t.extrude.draft = Some(v.abs()),
            (None, "second" | "second_offset" | "draft2") if t.kind == ToolKind::Extrude => {
                let s = t
                    .extrude
                    .second
                    .get_or_insert_with(crate::feature_extrude::Second::blind);
                match id.as_str() {
                    "second" => s.distance = v.abs(),
                    "second_offset" => s.offset = v.abs(),
                    _ => s.draft = Some(v.abs()),
                }
            }
            // a shell's and Thicken's thickness its size, as the engine
            // builds it (`shell.rs`, `surfaceops.rs`): their way is Walls'
            // and Side's, read after
            (Some(Op::Shell(_)), "thickness") => t.value = v.abs(),
            (None, "relax_within") if t.kind == ToolKind::Velar => t.value = v.abs(),
            (Some(Op::Hole(_)), "depth") => t.value = v,
            (Some(Op::Surface(_)), "thickness") => t.value = v.abs(),
            (Some(Op::Surface(_)), "distance") => t.value = v,
            // a thin wall's thickness (a sweep's or a loft's its value)
            (_, "thickness") if thin_walled => {
                let side = t.thin.map_or(ThinSide::Outside, |(_, side)| side);
                t.thin = Some((v, side));
                if t.value_is_thickness() {
                    t.value = v;
                }
            }
            (Some(Op::Revolve(_)), "angle") => t.value = v,
            (Some(Op::Revolve(r)), "second") => r.second = v,
            (Some(Op::BaseFlange(_)), "sheet_thickness")
            | (Some(Op::EdgeFlange(_) | Op::Hem(_)), "length")
            | (Some(Op::BreakCorner(_)), "size") => t.value = v,
            (Some(Op::BaseFlange(b)), "radius") => b.radius = v,
            (Some(Op::BaseFlange(b)), "k") if v > 0.0 => {
                b.rule = Some(cad_core::sheet_metal::BendRule::K(v))
            }
            (Some(Op::BaseFlange(b)), "k") => b.kept = true,
            (Some(Op::BaseFlange(b)), "depth") => b.depth = v,
            (Some(Op::EdgeFlange(e)), "angle") => e.angle = v,
            (Some(Op::EdgeFlange(e)), "radius") => e.radius = v,
            (Some(Op::EdgeFlange(e)), "start_offset") => e.start_offset = v,
            (Some(Op::EdgeFlange(e)), "end_offset") => e.end_offset = v,
            (Some(Op::EdgeFlange(e)), "relief_width") => e.relief_width = v,
            (Some(Op::EdgeFlange(e)), "relief_depth") => e.relief_depth = v,
            (Some(Op::EdgeFlange(e)), "gap") => e.gap = v,
            (Some(Op::Hem(h)), "hem_gap") => h.gap = v,
            (Some(Op::Hem(h)), "hem_radius") => h.radius = v,
            (Some(Op::Hem(h)), "hem_angle") => h.angle = v,
            (Some(Op::Hem(h)), "start_offset") => h.start_offset = v,
            (Some(Op::Hem(h)), "end_offset") => h.end_offset = v,
            (Some(Op::CornerRelief(c)), "relief_size") => c.size = v,
            (Some(Op::BendNotch(n)), "notch_depth") => n.depth = v,
            (Some(Op::SketchedBend(_)), "angle")
            | (Some(Op::Jog(_)), "jog_offset")
            | (Some(Op::ClosedCorner(_)), "gap") => t.value = v,
            (Some(Op::Jog(b)), "angle") => b.angle = v,
            (Some(Op::SketchedBend(b) | Op::Jog(b)), "radius") => b.radius = v,
            (Some(Op::Draft(d)), "angle") => {
                d.reversed = v < 0.0;
                t.value = v.abs();
            }
            (Some(Op::Pattern(p)), _) => match (p.kind, id.as_str()) {
                (OpKind::LinearPattern, "spacing") | (OpKind::CircularPattern, "count") => {
                    t.value = v
                }
                (OpKind::LinearPattern, "count") => p.count = whole(v),
                (OpKind::LinearPattern, "spacing2") => p.spacing2 = v,
                (OpKind::LinearPattern, "count2") => p.count2 = whole(v),
                (OpKind::CircularPattern, "angle") => {
                    p.reversed = v < 0.0;
                    p.angle = v.abs();
                }
                _ => {}
            },
            // Scale's factor, or X's (the tool's value), Y's and Z's
            (Some(Op::Bodies(b)), _) if b.kind == OpKind::Scale => match id.as_str() {
                "factor" | "x" => t.value = v,
                "y" => b.scaling.y = v,
                "z" => b.scaling.z = v,
                other => {
                    let line = b
                        .scaling
                        .line
                        .get_or_insert([glam::DVec3::ZERO, glam::DVec3::X]);
                    crate::feature_move::set_line(line, other, v);
                }
            },
            (Some(Op::Bodies(b)), _) => {
                let m = &mut b.moving;
                match id.as_str() {
                    "dx" => m.delta[0] = v,
                    "dy" => m.delta[1] = v,
                    "dz" => m.delta[2] = v,
                    "distance" => m.distance = v,
                    "angle" | "turn" => m.angle = v,
                    "count" => m.count = whole(v),
                    other if other.starts_with("from_") || other.starts_with("to_") => {
                        let line = m.line.get_or_insert([glam::DVec3::ZERO, glam::DVec3::Z]);
                        crate::feature_move::set_line(line, other, v);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// The tool's expressions (by the paths its fields keep them at), as its
/// call binds them: by param id, for the params it carries.
pub fn call_expressions(
    call: &ToolCall,
    expressions: cad_protocol::methods::feature::Expressions,
) -> cad_protocol::methods::feature::Expressions {
    expressions
        .into_iter()
        .filter(|(path, _)| call.params.contains_key(path))
        .collect()
}

/// An edit opened from its tool's call: its params
/// and options into its fields, its picks into its contract as picks of
/// the part open now (those the part no longer has named as they were),
/// each with its own say, then its fields from its contract (`sync`).
pub fn open_call(d: &OpenDocument, t: &mut FeatureTool, call: &ToolCall) {
    take_params(t, call);
    take_options(t, call);
    put_on_from(d, t, Some(call));
}

/// The regions a call's profile names, by the point inside each, as a
/// target (`Target::Sketch`): what an edit's regions are mended from
/// before its call opens. None for a profile of no regions.
pub fn regions_of_call(call: &ToolCall) -> Option<Target> {
    let picks = call.input("profile");
    let first = picks.first().filter(|p| p.inside.is_some())?;
    Some(Target::Sketch(
        first.object.clone(),
        picks.iter().filter_map(|p| p.inside).collect(),
    ))
}

/// A call's picks as picks of the part open now, for the inputs that exist
/// under `o` (an id declared under several options is one input).
fn inputs_of_call(
    d: &OpenDocument,
    tool: &Tool,
    o: &Options,
    call: &ToolCall,
) -> cad_tools::Inputs {
    let mut inputs = cad_tools::Inputs::new();
    // a region by the point inside it, found again in its sketch now
    let call = &regions_numbered(d, call);
    for input in tool.inputs_now(o) {
        for p in call.input(input.id) {
            let r = ElementRef {
                object: p.object.clone(),
                element: p.element.clone(),
            };
            use cad_tools::Kind;
            let set = input.set;
            // what the part no longer has at the bar (a body a Delete Body
            // takes out, a feature gone): named as it was, as what its input
            // takes
            let named = |r: &ElementRef| {
                pick_of(d, r).unwrap_or_else(|| {
                    let element = if set.looks_for(Kind::Instance) {
                        Element::Instance
                    } else if p.inside.is_some() && set.looks_for(Kind::Region) {
                        // a region its sketch does not have now, or not yet
                        // read: by its point, as sent, and of its sketch,
                        // whose dimensions may bring it back
                        return Pick::new(Element::Region, r.object.clone(), r.element.as_str())
                            .on(r.object.clone());
                    } else if !r.element.as_str().is_empty() {
                        Element::Face(FaceFacts::UNKNOWN)
                    } else if set.looks_for(Kind::Body) {
                        Element::Body
                    } else if set.looks_for(Kind::Feature) {
                        Element::Feature
                    } else if set.looks_for(Kind::Plane) {
                        Element::Plane
                    } else if set.looks_for(Kind::Axis) {
                        Element::Axis
                    } else if set.looks_for(Kind::Point) {
                        Element::Point
                    } else {
                        Element::Sketch
                    };
                    Pick::new(element, r.object.clone(), r.element.as_str())
                })
            };
            let mut pick = match p.at {
                // a place on a face (a hole's), in its plane as the part has
                // it now
                Some(at) if set.looks_for(Kind::Place) && !r.element.as_str().is_empty() => {
                    let face = named(&r);
                    let at = DVec3::from_array(at);
                    // a face the part shown does not have (an edit names a
                    // hole's face on the part before it): where the engine
                    // says, or the hole had no place and waited
                    place_on(&face, at).unwrap_or_else(|| {
                        let mut place = Pick::new(
                            Element::Place,
                            face.at.object.clone(),
                            place_name(&face.at.element, at),
                        );
                        place.point = Some(at.to_array());
                        place
                    })
                }
                _ => {
                    let mut pick = named(&r);
                    if p.at.is_some() {
                        pick.point = p.at;
                    }
                    // a pattern in a box of bodies: every body it made, as
                    // its row went in (`row_as_feature`);
                    // and a body's lasting id that a feature's name is too
                    // (the first body a feature makes keeps its name), in a
                    // box of bodies alone, is the body
                    let a_body = || {
                        d.state
                            .part
                            .as_ref()
                            .is_some_and(|p| p.bodies.iter().any(|b| b.id == r.object))
                    };
                    if pick.element == Element::Feature
                        && set.looks_for(Kind::Body)
                        && !set.looks_for(Kind::Feature)
                        && (takes_patterns(tool, Some(input.id)) || a_body())
                    {
                        pick.element = Element::Body;
                    }
                    pick
                }
            };
            if p.inside.is_some() {
                pick.inside = p.inside;
            }
            inputs.put(input.id, pick);
        }
    }
    inputs
}

/// What `r` is in the part open now, as a pick: its kind (and its shape
/// where the app knows it: a sketch's curve a line or not, construction
/// or not; a face flat or not), whose it is, the feature that made a
/// face, and where it lies (a sketch's plane, a flat face's) for a gizmo
/// placed on it. `None` for what is not there.
pub fn pick_of(d: &OpenDocument, r: &ElementRef) -> Option<Pick> {
    pick_with(d, r, None)
}

/// A body shows by the name of the feature that last changed it, so that
/// feature's row in the tree names both, and reads as the body (`pick_of`).
/// Where the box it goes into takes features and no bodies it is the feature
/// (the row of a Cut or a Combine is what a pattern takes).
/// The box it goes into: the one taking clicks, else the first that takes
/// features or bodies; not every box, since a pattern's and a Mirror's
/// Bodies to change take bodies beside their Features.
pub fn row_as_feature(
    d: &OpenDocument,
    on: &crate::tool_model::OnContract,
    o: &cad_tools::Options,
    mut pick: Pick,
) -> Pick {
    use cad_tools::Kind;
    let named = |f: &cad_core::document::Feature| f.name == pick.at.object;
    let either =
        |i: &&cad_tools::Input| i.set.looks_for(Kind::Feature) || i.set.looks_for(Kind::Body);
    let into = on
        .active_now(o)
        .filter(either)
        .or_else(|| on.tool.inputs_now(o).find(either));
    let takes = |kind: Kind| into.is_some_and(|i| i.set.looks_for(kind));
    if pick.element == Element::Body
        && d.state
            .part
            .as_ref()
            .is_some_and(|p| p.features.iter().any(named))
        && takes(Kind::Feature)
        && !takes(Kind::Body)
    {
        pick.element = Element::Feature;
    }
    // a pattern's row where bodies are taken and features are not: every
    // body it made, one entry, followed as its count changes, in the tools that read it so; its made bodies' ids are
    // its name and a number
    let made = format!("{}#", pick.at.object);
    if pick.element == Element::Feature
        && takes_patterns(on.tool, on.active_now(o).map(|i| i.id))
        && takes(Kind::Body)
        && !takes(Kind::Feature)
        && d.state
            .part
            .as_ref()
            .is_some_and(|p| p.bodies.iter().any(|b| b.id.as_str().starts_with(&made)))
    {
        pick.element = Element::Body;
    }
    pick
}

/// Whether input `input` of `tool` takes a pattern as every body it made: the boxes of bodies whose features read it so
/// (`cad_features::resolve::bodies_each`); a Delete Body's, a Knit's
/// and a box limiting what a feature reaches (`only`) do not.
pub fn takes_patterns(tool: &Tool, input: Option<&str>) -> bool {
    const READ: &[&str] = &[
        "feature.mirror",
        "feature.combine",
        "feature.linear_pattern",
        "feature.circular_pattern",
        "feature.move_bodies",
        "feature.scale",
        "feature.cut_bodies",
        "feature.thicken",
    ];
    READ.contains(&tool.id) && input != Some("only")
}

/// Each of `refs`' picks (`pick_of`), the faces' frames worked out together
/// (`OpenDocument::flat_frames`): a face at a time read the part's whole
/// mesh once a face, and Move on 300 bodies held the window.
pub fn picks_of(d: &OpenDocument, refs: &[ElementRef]) -> Vec<Pick> {
    let faces: Vec<(&ObjectName, &ElementName)> = refs
        .iter()
        .filter(|r| r.element.as_str().starts_with("Face"))
        .filter(|r| !d.is_sketch(&r.object) && !d.is_curve(&r.object))
        .map(|r| (&r.object, &r.element))
        .collect();
    let frames = d.flat_frames(&faces);
    refs.iter()
        .filter_map(|r| {
            let known = frames.get(&(r.object.clone(), r.element.clone())).copied();
            pick_with(d, r, known)
        })
        .collect()
}

/// `pick_of`, a face's flat frame given where it is `known` already.
fn pick_with(
    d: &OpenDocument,
    r: &ElementRef,
    known: Option<Option<(DVec3, DVec3)>>,
) -> Option<Pick> {
    let (object, e) = (&r.object, &r.element);
    if d.is_sketch(object) {
        let (state, frame) = d.sketches.get(object)?;
        let plane = |p: DVec3| [p.to_array(), frame[3].to_array()];
        if e.as_str().is_empty() {
            let centre = sketch_middle(state, frame);
            return Some(
                Pick::whole(Element::Sketch, object.clone())
                    .in_plane(plane(centre)[0], plane(centre)[1]),
            );
        }
        if let Some(i) = region_index(e) {
            let regions = d.regions.get(object)?;
            if i >= regions.len() {
                return None;
            }
            let c = regions.centre(i);
            let frame = d.region_frame(object)?;
            let at = frame[0] + frame[1] * c[0] + frame[2] * c[1];
            return Some(
                Pick::new(Element::Region, object.clone(), e.as_str())
                    .on(object.clone())
                    .inside(regions.inside(i))
                    .in_plane(at.to_array(), frame[3].to_array()),
            );
        }
        if cad_protocol::sketch::GeoRef::of_element(e).is_some() {
            let construction = geo(state, e.as_str()).is_some_and(|g| g.construction);
            return Some(
                Pick::new(
                    Element::SketchPoint {
                        construction,
                        own: None,
                    },
                    object.clone(),
                    e.as_str(),
                )
                .on(object.clone()),
            );
        }
        let g = geo(state, e.as_str())?;
        // its shape, which the sketch knows: a line straight, a circle or an
        // arc of one round (an arc in a 3D sketch is a true circle too)
        use cad_protocol::sketch::Geometry as G;
        let shape = match g.geometry {
            G::Line { .. } => cad_tools::EdgeKind::Straight,
            G::Circle { .. } | G::Arc { .. } => cad_tools::EdgeKind::Circular,
            _ => cad_tools::EdgeKind::Other,
        };
        // a curve of the Curves joined to others is one curve: straight only where they all lie on one line
        let shape = match d.joined_straight(object, e) {
            Some(true) => cad_tools::EdgeKind::Straight,
            Some(false) => cad_tools::EdgeKind::Other,
            None => shape,
        };
        // a 3D sketch's curve is an edge: on no plane, the sketch whole is no
        // section, and each takes a row of its own
        if state.space.is_some() && !g.construction {
            return Some(
                Pick::new(Element::Edge(Some(shape)), object.clone(), e.as_str())
                    .on(object.clone()),
            );
        }
        let curve = Element::Curve {
            straight: Some(shape == cad_tools::EdgeKind::Straight),
            round: Some(shape == cad_tools::EdgeKind::Circular),
            construction: g.construction,
            own: None,
        };
        return Some(Pick::new(curve, object.clone(), e.as_str()).on(object.clone()));
    }
    if d.is_curve(object) {
        let curve = Element::Curve {
            straight: None,
            round: None,
            construction: false,
            own: None,
        };
        return Some(match e.as_str() {
            "" => Pick::whole(curve, object.clone()),
            name => Pick::new(curve, object.clone(), name).on(object.clone()),
        });
    }
    if e.as_str().is_empty() {
        let part = d.state.part.as_ref();
        let element = if d.plane_of(object).is_some() {
            Element::Plane
        } else if part.is_some_and(|p| p.axes.iter().any(|a| &a.name == object)) {
            Element::Axis
        } else if part.is_some_and(|p| p.points.iter().any(|a| &a.name == object)) {
            Element::Point
        } else if part.and_then(|p| p.body(object)).is_some() {
            Element::Body
        } else if part.is_some_and(|p| p.features.iter().any(|f| &f.name == object)) {
            Element::Feature
        } else {
            return None;
        };
        let mut pick = Pick::whole(element, object.clone());
        if let Some(plane) = d.plane_of(object) {
            pick = pick.in_plane(plane.frame[0], plane.frame[3]);
        }
        return Some(pick);
    }
    let (kind, _) = e.parse()?;
    let owner = d.body_of_face(object, e).cloned();
    let mut pick = match kind {
        cad_core::ids::ElementKind::Face => {
            let frame = known.unwrap_or_else(|| d.face_frame(object, e).ok());
            // the engine's kind with the mesh, and the mesh's flatness
            // (2.3): FreeCAD's engine sends no kind
            let facts = FaceFacts {
                kind: d.face_kind(object, e),
                flat: Some(frame.is_some()),
            };
            let mut p = Pick::new(Element::Face(facts), object.clone(), e.as_str());
            if let Some((centre, normal)) = frame {
                p = p.in_plane(centre.to_array(), normal.to_array());
            }
            if let Some(f) = d.feature_made(object, e) {
                p = p.made_by(f.clone());
            }
            p
        }
        cad_core::ids::ElementKind::Edge => Pick::new(
            Element::Edge(d.edge_kind(object, e)),
            object.clone(),
            e.as_str(),
        ),
        cad_core::ids::ElementKind::Vertex => {
            Pick::new(Element::Vertex, object.clone(), e.as_str())
        }
    };
    if let Some(owner) = owner {
        pick = pick.on(owner);
    }
    Some(pick)
}

/// A sketch's geometry by its element name ("Geo3").
fn geo<'a>(
    state: &'a cad_protocol::sketch::SketchState,
    element: &str,
) -> Option<&'a cad_sketch::GeometryItem> {
    let n: i32 = element.strip_prefix("Geo")?.parse().ok()?;
    state.geometry.iter().find(|g| g.id.0 == n)
}

/// The middle of a sketch's geometry, where an arrow on it starts.
fn sketch_middle(state: &cad_protocol::sketch::SketchState, frame: &[DVec3; 4]) -> DVec3 {
    crate::app_state::sketch_centre(state, frame)
}

/// The tool's options as its contract names them, from the tool's own
/// fields: what decides which inputs, params and sections exist.
pub fn options_of(t: &FeatureTool) -> Options {
    let mut o = Options::new();
    let made = if t.surface {
        "surface"
    } else if t.thin.is_some() {
        "thin"
    } else {
        "solid"
    };
    o.set("result", Value::Choice(made.into()));
    if let Some((_, side)) = t.thin {
        let side = match side {
            ThinSide::Outside => "outside",
            ThinSide::Inside => "inside",
            ThinSide::MidPlane => "mid_plane",
        };
        o.set("thin_side", Value::Choice(side.into()));
    }
    // what it does as the build has it: undecided until forced or built
    match t.effective_operation() {
        Operation::Add => o.set("operation", Value::Choice("add".into())),
        Operation::Cut => o.set("operation", Value::Choice("cut".into())),
        Operation::Auto => {}
    }
    o.set("merge", Value::Switch(t.merge));
    o.set("ruled", Value::Switch(t.ruled));
    o.set("relax", Value::Switch(t.relax));
    let knit = if t.solid { "solid" } else { "surface" };
    o.set("knit_result", Value::Choice(knit.into()));
    // a fill's edges all meeting alike: that, the panel's one choice
    if t.kind.fills()
        && let Some(c) = t.common_contact()
    {
        o.set("contact", Value::Choice(contact_word(c).into()));
    }
    o.set("closed", Value::Switch(t.closed));
    if let Some(Op::Draft(_)) = &t.op {
        o.set("type", Value::Choice("neutral_plane".into()));
    }
    if let Some(Op::Shell(_)) = &t.op {
        // its thickness below none is outward (a drag out, a minus)
        let walls = if t.value < 0.0 { "outward" } else { "inward" };
        o.set("walls", Value::Choice(walls.into()));
        o.set("hollow", Value::Switch(false));
    }
    // what a mirror or a pattern copies: features, or bodies
    if let Some(Op::Pattern(p)) = &t.op {
        let of = if p.copies.bodies {
            "bodies"
        } else {
            "features"
        };
        o.set("of", Value::Choice(of.into()));
        // a linear pattern's Direction 2; a circular one's angle shared
        o.set("second", Value::Switch(p.second_on));
        o.set("equal", Value::Switch(p.equal));
    }
    // a hole's type, size, fit and end
    if let Some(Op::Hole(h)) = &t.op {
        let word = |v: serde_json::Value| v.as_str().unwrap_or_default().to_owned();
        o.set(
            "hole",
            Value::Choice(word(serde_json::to_value(h.hole).unwrap_or_default())),
        );
        o.set("size", Value::Choice(h.size.clone()));
        o.set(
            "fit",
            Value::Choice(word(serde_json::to_value(h.fit).unwrap_or_default())),
        );
        let end = if h.through { "through_all" } else { "blind" };
        o.set("end", Value::Choice(end.into()));
        o.set("custom", Value::Switch(false));
    }
    // a combine's operation
    if let Some(Op::Bodies(b)) = &t.op
        && b.kind == OpKind::Combine
    {
        let op = match b.operation {
            CombineOperation::Add => "add",
            CombineOperation::Subtract => "subtract",
            CombineOperation::Common => "common",
        };
        o.set("combine", Value::Choice(op.into()));
    }
    // a move's way, what Rotate turns about, Copy, an older part's turn
    if let Some(Op::Bodies(b)) = &t.op
        && b.kind == OpKind::MoveBodies
    {
        let m = &b.moving;
        o.set(
            "how",
            Value::Choice(crate::feature_move::word(m.how).into()),
        );
        let about = match m.about {
            _ if m.line.is_some() => "line",
            Some(WorldAxis::X) => "x",
            Some(WorldAxis::Y) => "y",
            Some(WorldAxis::Z) => "z",
            None => "axis",
        };
        o.set("about", Value::Choice(about.into()));
        o.set("copy", Value::Switch(m.copy));
        o.set("turn_after", Value::Switch(m.turn_after));
        o.set("orientation", Value::Choice(orientation(m.on_plane).into()));
        o.set("pivot", Value::Choice(m.pivot.word().into()));
        o.set("move_faces", Value::Switch(b.on_faces));
    }
    // what a scale scales about, one factor or three
    if let Some(Op::Bodies(b)) = &t.op
        && b.kind == OpKind::Scale
    {
        o.set("scale_about", Value::Choice(b.scaling.about.word().into()));
        o.set("uniform", Value::Switch(b.scaling.uniform));
        o.set(
            "orientation",
            Value::Choice(orientation(b.scaling.on_plane).into()),
        );
        o.set("move_faces", Value::Switch(b.on_faces));
    }
    if let Some(Op::Sweep(w)) = &t.op {
        let twist = match w.twist {
            crate::tool_words::SweepTwist::None => "none",
            crate::tool_words::SweepTwist::Natural => "natural",
        };
        o.set("twist", Value::Choice(twist.into()));
    }
    if let Some(Op::Revolve(r)) = &t.op {
        let end = match r.end {
            TurnEnd::OneWay => "one_way",
            TurnEnd::MidPlane => "mid_plane",
            TurnEnd::TwoWays => "two_directions",
        };
        o.set("end", Value::Choice(end.into()));
    }
    // how an axis or a point is placed
    if let Some(Op::RefGeom(g)) = &t.op {
        o.set(
            "axis_method",
            Value::Choice(axis_word(g.axis_method).into()),
        );
        o.set(
            "point_method",
            Value::Choice(point_word(g.point_method).into()),
        );
    }
    // a Cut's mode: one tool, or the bodies each other
    if let Some(Op::Cut(c)) = &t.op {
        let mode = match c.mode {
            crate::tool_words::CutMode::Standard => "standard",
            crate::tool_words::CutMode::Mutual => "mutual",
        };
        o.set("mode", Value::Choice(mode.into()));
    }
    // the surface tools': Thicken's side (its thickness's sign, or Mid
    // Plane), whether it adds, cuts or makes a new body; Extend Surface's
    // extension; Delete Face's option and Tangent; Split Surface's Extend
    if let Some(Op::Surface(sf)) = &t.op {
        use crate::tool_words::{DeleteFaceOption, SurfaceExtension, ThickenResult};
        let side = match () {
            _ if sf.both => "both",
            _ if t.value < 0.0 => "side2",
            _ => "side1",
        };
        o.set("side", Value::Choice(side.into()));
        let cut = sf.result == ThickenResult::Cut;
        o.set(
            "thicken_op",
            Value::Choice(if cut { "cut" } else { "add" }.into()),
        );
        o.set(
            "thicken_merge",
            Value::Switch(sf.result == ThickenResult::Add),
        );
        let extension = match sf.extension {
            SurfaceExtension::SameSurface => "same_surface",
            SurfaceExtension::Linear => "linear",
        };
        o.set("extension", Value::Choice(extension.into()));
        let option = match sf.option {
            DeleteFaceOption::Delete => "delete",
            DeleteFaceOption::Patch => "patch",
            DeleteFaceOption::Fill => "fill",
        };
        o.set("delete_option", Value::Choice(option.into()));
        o.set("tangent", Value::Switch(sf.tangent));
        o.set("extend", Value::Switch(sf.extend));
    }
    // a Base Flange's way for its thickness, and its depth both ways
    if let Some(Op::BaseFlange(b)) = &t.op {
        use crate::tool_words::SheetSide;
        let side = match b.side {
            SheetSide::One => "one",
            SheetSide::Two => "two",
            SheetSide::Mid => "mid",
        };
        o.set("sheet_side", Value::Choice(side.into()));
        o.set("mid_depth", Value::Switch(b.mid_depth));
    }
    // a Hem's choices
    if let Some(Op::Hem(h)) = &t.op {
        use crate::tool_words::{HemKind, ReliefKind};
        let kind = match h.kind {
            HemKind::Closed => "closed",
            HemKind::Open => "open",
            HemKind::Teardrop => "teardrop",
            HemKind::Rolled => "rolled",
        };
        let relief = match h.relief {
            ReliefKind::Rectangular => "rectangular",
            ReliefKind::Obround => "obround",
            ReliefKind::Tear => "tear",
        };
        o.set("hem_kind", Value::Choice(kind.into()));
        o.set(
            "hem_position",
            Value::Choice(if h.outside { "outside" } else { "inside" }.into()),
        );
        o.set("relief", Value::Choice(relief.into()));
        o.set("flip", Value::Switch(h.flip));
    }
    // an Edge Flange's choices
    if let Some(Op::EdgeFlange(e)) = &t.op {
        use crate::tool_words::{FlangeFrom, FlangePosition, ReliefKind};
        let from = match e.from {
            FlangeFrom::OuterSharp => "outer",
            FlangeFrom::InnerSharp => "inner",
            FlangeFrom::Tangent => "tangent",
        };
        let position = match e.position {
            FlangePosition::MaterialInside => "inside",
            FlangePosition::MaterialOutside => "outside",
            FlangePosition::BendOutside => "bend",
        };
        let relief = match e.relief {
            ReliefKind::Rectangular => "rectangular",
            ReliefKind::Obround => "obround",
            ReliefKind::Tear => "tear",
        };
        o.set("flange_from", Value::Choice(from.into()));
        o.set("flange_position", Value::Choice(position.into()));
        o.set("relief", Value::Choice(relief.into()));
        o.set("flip", Value::Switch(e.flip));
    }
    // how a corner is taken off, what a relief cuts
    if let Some(Op::BreakCorner(b)) = &t.op {
        use crate::tool_words::CornerKind;
        let word = match b.kind {
            CornerKind::Chamfer => "chamfer",
            CornerKind::Round => "round",
            CornerKind::Notch => "notch",
        };
        o.set("corner_kind", Value::Choice(word.into()));
    }
    if let Some(Op::CornerRelief(c)) = &t.op {
        use crate::tool_words::ReliefShape;
        let word = match c.shape {
            ReliefShape::Circular => "circular",
            ReliefShape::Square => "square",
            ReliefShape::Obround => "obround",
        };
        o.set("relief_shape", Value::Choice(word.into()));
    }
    if let Some(Op::SketchedBend(b) | Op::Jog(b)) = &t.op {
        use crate::tool_words::LinePosition;
        let word = match b.position {
            LinePosition::Centred => "centred",
            LinePosition::MaterialInside => "inside",
            LinePosition::MaterialOutside => "outside",
        };
        o.set("line_position", Value::Choice(word.into()));
        o.set("flip", Value::Switch(b.flip));
        o.set("other_side", Value::Switch(b.other_side));
    }
    if let Some(Op::ClosedCorner(c)) = &t.op {
        use crate::tool_words::CornerMeet;
        let word = match c.meet {
            CornerMeet::Butt => "butt",
            CornerMeet::Overlap => "overlap",
            CornerMeet::Underlap => "underlap",
        };
        o.set("corner_meet", Value::Choice(word.into()));
    }
    if let Some(Op::BendNotch(n)) = &t.op {
        use crate::tool_words::NotchShape;
        o.set("all_bends", Value::Switch(n.all));
        let word = match n.shape {
            NotchShape::V => "v",
            NotchShape::Square => "square",
            NotchShape::Round => "round",
        };
        o.set("notch_shape", Value::Choice(word.into()));
    }
    // how a plane is placed: its references' say until the panel's
    if t.kind == ToolKind::Plane {
        o.set("plane_method", Value::Choice(plane_word(t.plane_method)));
    }
    if t.kind == ToolKind::Fillet {
        // a fillet's size below none is a chamfer's (a drag in, a minus)
        let ty = if t.value < 0.0 { "chamfer" } else { "fillet" };
        o.set("type", Value::Choice(ty.into()));
        o.set("chamfer_type", Value::Choice("equal".into()));
        o.set("multiple_radii", Value::Switch(false));
    }
    if t.kind == ToolKind::Extrude {
        let e = &t.extrude;
        o.set("start", Value::Choice(e.start.word().into()));
        o.set("end", Value::Choice(t.end.word().into()));
        o.set("offset_past", Value::Switch(e.past));
        o.set("flip", Value::Switch(e.flip));
        o.set("draft", Value::Switch(e.draft.is_some()));
        o.set("draft_outward", Value::Switch(e.draft_outward));
        o.set("second", Value::Switch(e.second.is_some()));
        if let Some(s) = &e.second {
            o.set("end2", Value::Choice(s.end.word().into()));
            o.set("offset_past2", Value::Switch(s.past));
            o.set("draft2", Value::Switch(s.draft.is_some()));
            o.set("draft2_outward", Value::Switch(s.draft_outward));
        }
    }
    o
}

/// What the profile's picks place an arrow at: the centre of the regions
/// picked (by their areas, on the material), a whole sketch's middle, a
/// flat face's centre; along its normal.
pub fn profile_frame(d: &OpenDocument, picks: &[Pick]) -> Option<(DVec3, DVec3)> {
    let first = picks.first()?;
    let regions: Vec<usize> = picks
        .iter()
        .filter(|p| p.element == Element::Region)
        .filter_map(|p| region_index(&p.at.element))
        .collect();
    if !regions.is_empty()
        && let Some(r) = d.regions.get(&first.at.object)
        && let Some(frame) = d.region_frame(&first.at.object)
    {
        let (mut sum, mut c) = (0.0, [0.0, 0.0]);
        for &i in &regions {
            let (a, rc) = (r.area(i), r.centre(i));
            sum += a;
            c = [c[0] + a * rc[0], c[1] + a * rc[1]];
        }
        let c = [c[0] / sum.max(1e-12), c[1] / sum.max(1e-12)];
        let c = if regions.iter().any(|&i| r.at(c) == Some(i)) {
            c
        } else {
            let biggest = regions
                .iter()
                .copied()
                .max_by(|a, b| r.area(*a).total_cmp(&r.area(*b)))
                .unwrap_or(regions[0]);
            r.inside(biggest)
        };
        return Some((frame[0] + frame[1] * c[0] + frame[2] * c[1], frame[3]));
    }
    // curves (the Curves', a 3D sketch's, a sketch's, a body's edges): as
    // they lie, by the engine's own maths, until it has built and said
    // (`feature_extrude::built`)
    if is_curve(first) {
        let points: Vec<[f64; 3]> = picks
            .iter()
            .filter_map(|p| d.curve_points(&wire(&p.at)))
            .flatten()
            .map(|p| p.to_array())
            .collect();
        if points.is_empty() {
            return None;
        }
        let drawn =
            cad_core::frame::drawn_together(picks.iter().map(|p| d.curve_drawn(&wire(&p.at))));
        let lie = cad_core::frame::curves_lie_drawn(&points, drawn);
        return Some((DVec3::from_array(lie.centre), DVec3::from_array(lie.way)));
    }
    let [p, n] = first.plane?;
    Some((DVec3::from_array(p), DVec3::from_array(n)))
}

/// Whether a profile's pick is a curve (a sketch's, a 3D sketch's, a body's
/// edge) rather than a sketch whole, a region or a face.
fn is_curve(p: &Pick) -> bool {
    matches!(p.element, Element::Edge(_) | Element::Curve { .. })
}

/// Whether a running tool's way can be picked: its contract has a Direction
/// box now (Extrude's, Freeform's X, Y and Z).
pub fn takes_direction(t: &FeatureTool) -> bool {
    let o = options_of(t);
    t.contract
        .as_ref()
        .is_some_and(|on| on.tool.input(&o, "direction").is_some())
}

/// Whether a tool's profile is curves picked.
pub fn profile_of_curves(t: &FeatureTool) -> bool {
    t.contract
        .as_ref()
        .and_then(|on| on.inputs.of("profile").first())
        .is_some_and(is_curve)
}

/// The way a direction pick goes, where the view knows it: a plane's or a
/// flat face's normal, a line's or a straight edge's run (the engine's
/// sign may differ: its build says, `feature_extrude::built`).
fn direction_way(d: &OpenDocument, p: &Pick) -> Option<DVec3> {
    if let Some([_, n]) = p.plane {
        let n = DVec3::from_array(n).normalize_or_zero();
        return (n != DVec3::ZERO).then_some(n);
    }
    let [a, b] = axis_line(d, &wire(&p.at))?;
    let w = (b - a).normalize_or_zero();
    (w != DVec3::ZERO).then_some(w)
}

/// The other letters of the text a region clicked is one of
/// (Extrude takes a text whole, and nothing else of its
/// sketch); none for a region of no text.
pub fn text_letters(d: &OpenDocument, pick: &Pick) -> Vec<Pick> {
    if pick.element != Element::Region {
        return vec![];
    }
    let sketch = &pick.at.object;
    let (Some((state, _)), Some(regions)) = (d.sketches.get(sketch), d.regions.get(sketch)) else {
        return vec![];
    };
    let Some(i) = region_index(&pick.at.element).filter(|i| *i < regions.len()) else {
        return vec![];
    };
    let Some(n) = regions.text_of(state, i) else {
        return vec![];
    };
    letters(
        d,
        sketch,
        regions.of_text(state, n).into_iter().filter(|j| *j != i),
    )
}

/// A sketch selected whole that holds nothing but text whose letters touch
/// or cross: its letters, every text whole, so Extrude takes them at once
/// rather than waiting for them to be clicked. Anything
/// else as it was: letters apart are the sketch whole (`busy_sketch`), one
/// row for a label of thirty letters, which follows the words as they change.
pub fn only_text(d: &OpenDocument, picks: Vec<Pick>) -> Vec<Pick> {
    let [p] = picks.as_slice() else {
        return picks;
    };
    let sketch = p.at.object.clone();
    let (Some((state, _)), Some(regions)) = (d.sketches.get(&sketch), d.regions.get(&sketch))
    else {
        return picks;
    };
    if p.element != Element::Sketch || !ambiguous(regions) {
        return picks;
    }
    // every curve that is profile a text's
    let mut texts = vec![];
    for g in state.geometry.iter().filter(|g| !g.construction) {
        match state.entities.iter().find(|e| e.curves.contains(&g.id)) {
            Some(e) if matches!(e.source, cad_protocol::sketch::EntitySource::Text { .. }) => {
                texts.push(e.id)
            }
            _ => return picks,
        }
    }
    texts.sort_unstable();
    texts.dedup();
    let mut each: Vec<usize> = texts
        .into_iter()
        .flat_map(|n| regions.of_text(state, n))
        .collect();
    each.sort_unstable();
    each.dedup();
    let held = letters(d, &sketch, each.into_iter());
    if held.is_empty() { picks } else { held }
}

/// Regions of `sketch` as picks, as a click on each gives them.
fn letters(d: &OpenDocument, sketch: &ObjectName, each: impl Iterator<Item = usize>) -> Vec<Pick> {
    each.filter_map(|j| {
        pick_of(
            d,
            &ElementRef {
                object: sketch.clone(),
                element: region_element(j),
            },
        )
    })
    .collect()
}

/// Whether a sketch picked whole is several regions that are not one reading of it, which a solid
/// extrude, revolve or sweep takes only by the regions picked: curves that cross, touch, share a
/// side or are left open (`Regions::apart`). A sketch whose loops are apart (holes in a plate,
/// separate outlines) is used whole, every region, unasked; regions are picked only to use some of
/// them (till then every sketch of more than one region waited).
pub fn busy_sketch(d: &OpenDocument, picks: &[Pick]) -> bool {
    matches!(picks, [p] if p.element == Element::Sketch
        && d.regions.get(&p.at.object).is_some_and(ambiguous))
}

/// Whether a sketch's regions need picking to be read: several, and its
/// curves not loops apart (`busy_sketch`).
pub fn ambiguous(r: &cad_sketch::regions::Regions) -> bool {
    r.len() > 1 && !r.apart
}

/// The tool's inputs carried into the fields its per-feature spec is
/// built from (`FeatureTool::spec`): a loft's profiles (a sketch's
/// regions one profile, where its first is) and guides; an extrude's
/// profile and what its ends stop at, which box clicks go into. The one
/// translation, after every change to the inputs.
pub fn sync(t: &mut FeatureTool) {
    let Some(on) = t.contract.clone() else { return };
    let o = options_of(t);
    // the inputs that exist now: a pick of one gone is not built
    let of = |id: &str| match on.tool.input(&o, id) {
        Some(_) => on.inputs.of(id),
        None => &[],
    };
    match t.kind {
        ToolKind::Loft => {
            let mut profiles: Vec<Profile> = vec![];
            // a region its sketch lost is listed, never sent
            let held = |p: &&Pick| on.lost_of(&p.at).is_none();
            for p in of("profiles").iter().filter(held) {
                match p.element {
                    Element::Sketch => profiles.push(Profile::Sketch {
                        sketch: p.at.object.clone(),
                        regions: vec![],
                    }),
                    Element::Region => {
                        let point = p.inside.unwrap_or_default();
                        let sketch = p.at.object.clone();
                        match profiles.iter_mut().find(
                            |x| matches!(x, Profile::Sketch { sketch: s, .. } if *s == sketch),
                        ) {
                            Some(Profile::Sketch { regions, .. }) => regions.push(point),
                            _ => profiles.push(Profile::Sketch {
                                sketch,
                                regions: vec![point],
                            }),
                        }
                    }
                    // an edge, or a 2D sketch's curve: one
                    // curve of a section, its rows running on from one
                    // another
                    Element::Edge(_) | Element::Curve { .. } => {
                        profiles.push(Profile::Curve(crate::tool_words::BoundaryCurve {
                            curve: wire(&p.at),
                            contact: contact(on.each_of("profiles", &p.at)),
                            joined: on.joined_of("profiles", &p.at),
                            other_face: on.other_face_of("profiles", &p.at),
                        }));
                    }
                    _ => profiles.push(Profile::Face(wire(&p.at))),
                }
            }
            // model edges make a surface: no solid to ask for first, and no
            // wall
            if profiles.iter().any(|p| matches!(p, Profile::Curve(_))) {
                t.surface = true;
                t.thin = None;
            }
            t.target = Target::Profiles(profiles);
            t.guides = of("guides").iter().map(|p| wire(&p.at)).collect();
        }
        ToolKind::Knit => {
            t.target = Target::Bodies(of("surfaces").iter().map(|p| p.at.object.clone()).collect());
        }
        // an Import's ticks: the bodies its box keeps
        ToolKind::Op(OpKind::Import) => {
            let kept: std::collections::BTreeSet<ObjectName> =
                of("bodies").iter().map(|p| p.at.object.clone()).collect();
            if let Some(Op::Import(i)) = t.op.as_mut() {
                i.keep_only(&kept);
            }
        }
        ToolKind::Velar => {
            let edges = of("edges");
            t.target = Target::Edges(edges.iter().map(|p| wire(&p.at)).collect());
            t.guides = of("guides").iter().map(|p| wire(&p.at)).collect();
            t.edge_contacts = edges
                .iter()
                .map(|p| contact(on.each_of("edges", &p.at)))
                .collect();
            t.edge_joined = edges.iter().map(|p| on.joined_of("edges", &p.at)).collect();
            t.edge_other = edges
                .iter()
                .map(|p| on.other_face_of("edges", &p.at))
                .collect();
            // which take a choice of how they meet: a model edge, not a
            // sketch's curve, which only touches
            let each = on.tool.input(&o, "edges").and_then(|i| i.each);
            t.edge_takes = edges
                .iter()
                .map(|p| each.is_some_and(|each| each.on.check(&p.element).is_ok()))
                .collect();
            if let Some(c) = t.common_contact() {
                t.contact = c;
            }
        }
        ToolKind::Boundary => {
            use crate::feature_edit::{Direction, Directions};
            use crate::tool_words::BoundaryCurve;
            let curves = |id: &'static str| {
                of(id)
                    .iter()
                    .map(|p| BoundaryCurve {
                        curve: wire(&p.at),
                        contact: contact(on.each_of(id, &p.at)),
                        joined: on.joined_of(id, &p.at),
                        other_face: on.other_face_of(id, &p.at),
                    })
                    .collect()
            };
            t.target = Target::Directions(Directions {
                first: curves("first"),
                second: curves("second"),
                active: if on.active == Some("second") {
                    Direction::Second
                } else {
                    Direction::First
                },
            });
        }
        ToolKind::Extrude => {
            let profile = of("profile");
            // a region its sketch lost is listed, never sent
            let lost = |p: &&Pick| on.lost_of(&p.at).is_some();
            t.lost = profile
                .iter()
                .filter(lost)
                .filter_map(|p| p.inside)
                .collect();
            t.target = match profile {
                [] => Target::Pending,
                [p, ..] if matches!(p.element, Element::Face(_)) => Target::Face(wire(&p.at)),
                [p, ..] => Target::Sketch(
                    p.at.object.clone(),
                    profile
                        .iter()
                        .filter(|p| !lost(p))
                        .filter_map(|p| p.inside)
                        .collect(),
                ),
            };
            let end = |ids: [&str; 3]| {
                ids.iter()
                    .find_map(|id| of(id).first())
                    .map(|p| wire(&p.at))
            };
            t.extrude.end_ref = end(["end_point", "end_face", "end_body"]);
            if let Some(s) = t.extrude.second.as_mut() {
                s.end_ref = end(["end2_point", "end2_face", "end2_body"]);
            }
            t.extrude.pick = match on.active_now(&o).map(|i| i.id) {
                Some(id) if id.starts_with("end2") => crate::feature_extrude::Pick::End2,
                Some(id) if id.starts_with("end") => crate::feature_extrude::Pick::End,
                _ => crate::feature_extrude::Pick::Profile,
            };
        }
        // a revolve's profile as an extrude's, and what it turns about
        ToolKind::Op(OpKind::Revolve) => {
            t.target = profile_target(of("profile"));
            let axis = of("axis").first().map(|p| wire(&p.at));
            if let Some(Op::Revolve(r)) = t.op.as_mut() {
                r.axis = axis;
            }
        }
        // what a mirror copies, and its plane
        ToolKind::Op(OpKind::Mirror) => {
            let (features, bodies) = (copies(of("features")), copies(of("bodies")));
            let plane = of("plane").first().map(|p| wire(&p.at));
            if let Some(Op::Pattern(p)) = t.op.as_mut() {
                if p.copies.bodies {
                    p.copies.body_names = bodies;
                } else {
                    p.copies.features = features;
                }
                p.first = plane;
            }
        }
        // what a pattern copies, its direction or axis, Direction 2, the
        // copies it leaves out
        ToolKind::Op(OpKind::LinearPattern | OpKind::CircularPattern) => {
            let (features, bodies) = (copies(of("features")), copies(of("bodies")));
            let first = of("direction")
                .first()
                .or_else(|| of("axis").first())
                .map(|p| wire(&p.at));
            let second = of("direction2").first().map(|p| wire(&p.at));
            let skip: Vec<[u32; 2]> = of("skip").iter().filter_map(instance_of).collect();
            if let Some(Op::Pattern(p)) = t.op.as_mut() {
                if p.copies.bodies {
                    p.copies.body_names = bodies;
                } else {
                    p.copies.features = features;
                }
                // a direction or axis of its own: the engine places its
                // handles again
                if p.first != first {
                    p.placed = false;
                    p.pivot = None;
                }
                p.first = first;
                p.second = second;
                p.skip = skip;
            }
        }
        // where a hole's holes go: a sketch's points, or places on one face
        ToolKind::Op(OpKind::Hole) => {
            use crate::feature_ops::HoleAt;
            let positions = of("positions");
            let at = match positions {
                [p] if p.element == Element::Sketch => HoleAt::Sketch(p.at.object.clone()),
                [first, ..] if first.element == Element::Place => HoleAt::Face {
                    face: face_of_place(&first.at),
                    points: positions
                        .iter()
                        .filter_map(place_point)
                        .map(|p| p.to_array())
                        .collect(),
                    plane: first
                        .plane
                        .map(|[o, n]| (DVec3::from_array(o), DVec3::from_array(n))),
                },
                _ => HoleAt::Nowhere,
            };
            if let Some(Op::Hole(h)) = t.op.as_mut() {
                h.at = at;
            }
        }
        // a combine's main body first, then the bodies it combines with;
        // the bodies a Delete Body takes out
        ToolKind::Op(OpKind::Combine | OpKind::DeleteBody) => {
            let bodies = copies(of("main"))
                .into_iter()
                .chain(copies(of("bodies")))
                .collect();
            if let Some(Op::Bodies(b)) = t.op.as_mut() {
                b.bodies = bodies;
            }
        }
        // what a move moves, and what its way goes by, each reference in
        // a box of its own: a direction, a point to move
        // from and one to move to, an axis or a point to turn through; an
        // older part's turn about its axis
        ToolKind::Op(OpKind::MoveBodies) => {
            let bodies = copies(of("bodies"));
            let faces: Vec<ElementRef> = of("faces").iter().map(|p| wire(&p.at)).collect();
            let first = |id: &str| of(id).first().map(|p| wire(&p.at));
            if let Some(Op::Bodies(b)) = t.op.as_mut() {
                b.bodies = bodies;
                b.faces = faces;
                let m = &mut b.moving;
                m.frame = first("frame");
                match m.how {
                    BodyMove::Along => m.along = first("along"),
                    BodyMove::PointToPoint => {
                        m.from = first("from");
                        m.to = first("to");
                    }
                    BodyMove::Rotate if m.about.is_none() => m.axis = first("axis"),
                    BodyMove::Rotate => m.centre = first("centre"),
                    BodyMove::Translate if m.turn_after => m.axis = first("turn_axis"),
                    BodyMove::Translate => {}
                }
            }
        }
        // what a scale scales, and the point it scales about
        ToolKind::Op(OpKind::Scale) => {
            let bodies = copies(of("bodies"));
            let faces: Vec<ElementRef> = of("faces").iter().map(|p| wire(&p.at)).collect();
            let point = of("point").first().map(|p| wire(&p.at));
            let frame = of("frame").first().map(|p| wire(&p.at));
            if let Some(Op::Bodies(b)) = t.op.as_mut() {
                b.bodies = bodies;
                b.faces = faces;
                b.scaling.point = point;
                b.scaling.frame = frame;
            }
        }
        // a shell's faces to open
        ToolKind::Op(OpKind::Shell) => {
            let faces: Vec<ElementRef> = of("faces").iter().map(|p| wire(&p.at)).collect();
            if let Some(Op::Shell(sh)) = t.op.as_mut() {
                sh.faces = faces;
            }
        }
        // a draft's neutral plane and faces
        ToolKind::Op(OpKind::Draft) => {
            let neutral = of("neutral").first().map(|p| wire(&p.at));
            let faces: Vec<ElementRef> = of("faces").iter().map(|p| wire(&p.at)).collect();
            if let Some(Op::Draft(d)) = t.op.as_mut() {
                d.neutral = neutral;
                d.faces = faces;
            }
        }
        // a Base Flange's profile as a revolve's
        ToolKind::Op(
            OpKind::BaseFlange
            | OpKind::NormalCut
            | OpKind::SketchedBend
            | OpKind::Jog
            | OpKind::Tab,
        ) => {
            t.target = profile_target(of("profile"));
        }
        // a corner tool's corners
        ToolKind::Op(OpKind::BreakCorner) => {
            let edges: Vec<ElementRef> = of("edges").iter().map(|p| wire(&p.at)).collect();
            if let Some(Op::BreakCorner(b)) = t.op.as_mut() {
                b.edges = edges;
            }
        }
        ToolKind::Op(OpKind::CornerRelief) => {
            let corners: Vec<ElementRef> = of("corners").iter().map(|p| wire(&p.at)).collect();
            if let Some(Op::CornerRelief(c)) = t.op.as_mut() {
                c.corners = corners;
            }
        }
        ToolKind::Op(OpKind::BendNotch) => {
            let bends: Vec<ElementRef> = of("bends").iter().map(|p| wire(&p.at)).collect();
            if let Some(Op::BendNotch(n)) = t.op.as_mut() {
                n.bends = bends;
            }
        }
        ToolKind::Op(OpKind::ClosedCorner) => {
            let faces: Vec<ElementRef> = of("faces").iter().map(|p| wire(&p.at)).collect();
            if let Some(Op::ClosedCorner(c)) = t.op.as_mut() {
                c.faces = faces;
            }
        }
        // a Hem's edges
        ToolKind::Op(OpKind::Hem) => {
            let edges: Vec<ElementRef> = of("edges").iter().map(|p| wire(&p.at)).collect();
            if let Some(Op::Hem(h)) = t.op.as_mut() {
                h.edges = edges;
            }
        }
        // an Edge Flange's edges
        ToolKind::Op(OpKind::EdgeFlange) => {
            let edges: Vec<ElementRef> = of("edges").iter().map(|p| wire(&p.at)).collect();
            if let Some(Op::EdgeFlange(e)) = t.op.as_mut() {
                e.edges = edges;
            }
        }
        // a sweep's profile as a revolve's, and its path
        ToolKind::Op(OpKind::Sweep) => {
            t.target = profile_target(of("profile"));
            let path: Vec<ElementRef> = of("path").iter().map(|p| wire(&p.at)).collect();
            if let Some(Op::Sweep(w)) = t.op.as_mut() {
                w.path = path;
            }
        }
        // a plane's references, each what its pick says it is; the method
        // follows them (`FeatureTool::set_plane_refs`)
        ToolKind::Plane => {
            let refs = of("refs");
            let known = refs.iter().map(|p| (wire(&p.at), plane_ref(p))).collect();
            t.set_plane_refs(refs.iter().map(|p| wire(&p.at)).collect(), known);
        }
        // a fillet's edges, named on the feature it builds on; those it
        // lost listed until a build drops them, all at once (one's × drops
        // them all, as the engine does)
        ToolKind::Fillet => {
            let lost = |p: &&Pick| on.lost_of(&p.at).is_some();
            let edges = of("edges");
            if edges.iter().filter(lost).count() != t.missing.len() {
                t.missing.clear();
                if let Some(on) = t.contract.as_mut() {
                    let kept: Vec<Pick> = on
                        .inputs
                        .of("edges")
                        .iter()
                        .filter(|p| on.lost_of(&p.at).is_none())
                        .cloned()
                        .collect();
                    on.inputs.set("edges", kept);
                    on.lost.clear();
                }
            }
            t.target = Target::Edges(
                edges
                    .iter()
                    .filter(|p| !lost(p))
                    .map(|p| wire(&p.at))
                    .collect(),
            );
        }
        _ => {}
    }
    // the curve and surface tools' own fields
    match t.op.as_mut() {
        // a projected curve's two sketches, whole
        Some(Op::Projected(p)) => {
            p.sketches = of("sketches").iter().map(|p| p.at.object.clone()).collect();
        }
        // a bridge's two ends, each how it meets and what beside it
        Some(Op::Bridging(b)) => {
            for (end, (at, face)) in b
                .ends
                .iter_mut()
                .zip([("start", "start_face"), ("end", "end_face")])
            {
                end.at = of(at).first().map(|p| wire(&p.at));
                end.contact = of(at)
                    .first()
                    .map_or(end.contact, |p| contact(on.each_of(at, &p.at)));
                end.face = of(face).first().map(|p| wire(&p.at));
            }
            b.ends[0].tension = t.tension[0];
            b.ends[1].tension = t.tension[1];
        }
        // a Cut's tool, its bodies by their lasting ids, its pieces by the
        // points that delete them; another tool names other pieces, and a
        // body out takes its pieces' points with it
        Some(Op::Cut(c)) => {
            let tool = of("tool").first().map(|p| wire(&p.at));
            let bodies: Vec<ObjectName> =
                of("bodies").iter().map(|p| p.at.object.clone()).collect();
            let mut pieces: Vec<Pick> = of("pieces").to_vec();
            if tool != c.tool && c.tool.is_some() {
                pieces.clear();
            }
            let out: Vec<&ObjectName> = c.bodies.iter().filter(|b| !bodies.contains(b)).collect();
            if !out.is_empty() {
                let of_out = |p: &Pick| {
                    c.pieces.iter().any(|q| {
                        q.body.as_ref().is_some_and(|b| out.contains(&b))
                            && (q.object.as_ref() == Some(&p.at.object)
                                || p.point.is_some_and(|x| crate::feature_cut::holds(q, &x)))
                    })
                };
                pieces.retain(|p| !of_out(p));
            }
            if pieces.len() != of("pieces").len()
                && let Some(live) = t.contract.as_mut()
            {
                live.inputs.set("pieces", pieces.clone());
                live.lost.retain(|(r, _)| pieces.iter().any(|p| &p.at == r));
            }
            // what cuts picked: clicks on to the bodies, or to the pieces
            // once it has them
            if tool.is_some()
                && tool != c.tool
                && let Some(live) = t.contract.as_mut()
                && live.active == Some("tool")
            {
                live.active = Some(if bodies.is_empty() {
                    "bodies"
                } else {
                    "pieces"
                });
            }
            c.tool = tool;
            c.bodies = bodies;
            c.delete = pieces.iter().filter_map(|p| p.point).collect();
        }
        // an axis's or a point's references, from its method's input
        Some(Op::RefGeom(g)) => {
            let input = refs_input(g);
            g.refs = of(input)
                .iter()
                .map(|p| (wire(&p.at), ref_kind(p.element)))
                .collect();
        }
        // a surface tool's bodies (Thicken's, by their ids), faces or
        // edges (a face: its open edges)
        Some(Op::Surface(sf)) => match sf.kind {
            OpKind::Thicken => {
                sf.bodies = of("bodies").iter().map(|p| p.at.object.clone()).collect();
            }
            OpKind::ExtendSurface | OpKind::RepairSurface => {
                sf.edges = of("edges").iter().map(|p| wire(&p.at)).collect()
            }
            // Split Surface's sketch, whole, and its faces
            OpKind::SplitSurface => {
                sf.sketch = of("sketch").first().map(|p| p.at.object.clone());
                sf.faces = of("faces").iter().map(|p| wire(&p.at)).collect();
            }
            _ => sf.faces = of("faces").iter().map(|p| wire(&p.at)).collect(),
        },
        _ => {}
    }
}

/// A place's name: its face's, and where it is on it (mm), so a place
/// clicked again is the same one.
fn place_name(face: &ElementName, at: DVec3) -> String {
    format!("{}@{:.4},{:.4},{:.4}", face.as_str(), at.x, at.y, at.z)
}

/// The place clicked at `at` on the flat face picked (a hole's centre),
/// as a pick: named by its face and where it is, in the face's plane.
/// `None` for a face not known flat.
pub fn place_on(face: &Pick, at: DVec3) -> Option<Pick> {
    let [_, n] = face.plane?;
    let mut place = Pick::new(
        Element::Place,
        face.at.object.clone(),
        place_name(&face.at.element, at),
    )
    .in_plane(at.to_array(), n);
    place.owner = face.owner.clone();
    Some(place)
}

/// `place` moved to `to` in its face's plane, named by where it is now.
pub fn place_moved(place: &Pick, to: DVec3) -> Pick {
    let mut moved = place.clone();
    moved.at.element = ElementName(place_name(&face_of_place(&place.at).element, to));
    if let Some([at, _]) = moved.plane.as_mut() {
        *at = to.to_array();
    }
    if let Some(at) = moved.point.as_mut() {
        *at = to.to_array();
    }
    moved
}

/// Where a place is: in its face's plane, or where the engine put it where
/// the part shown does not have its face.
pub fn place_point(p: &Pick) -> Option<DVec3> {
    if p.element != Element::Place {
        return None;
    }
    p.plane.map(|[q, _]| q).or(p.point).map(DVec3::from_array)
}

/// The face a place is on, as the protocol names it.
pub fn face_of_place(at: &cad_core::ids::ElementRef) -> ElementRef {
    let name = at.element.as_str();
    ElementRef {
        object: at.object.clone(),
        element: ElementName(name.split('@').next().unwrap_or(name).to_owned()),
    }
}

/// How near a click to a place it has takes that place out again, mm: a
/// hole's radius.
pub fn place_reach(t: &FeatureTool) -> f64 {
    t.op.as_ref()
        .and_then(Op::hole)
        .and_then(|h| h.size.trim_start_matches('M').parse::<f64>().ok())
        .unwrap_or(6.0)
        / 2.0
}

/// What a place is called in its box, numbered ("Hole 2").
pub fn place_word(t: &FeatureTool) -> &'static str {
    match t.kind {
        ToolKind::Op(OpKind::Hole) => words::HOLE.text(),
        _ => words::PLACE.text(),
    }
}

/// A pattern's copy by its place along each direction, as a pick.
fn instance(at: [u32; 2]) -> Pick {
    Pick::new(Element::Instance, "", format!("{},{}", at[0], at[1]))
}

/// The place along each direction of a copy picked.
pub fn instance_of(p: &Pick) -> Option<[u32; 2]> {
    if p.element != Element::Instance {
        return None;
    }
    let (i, j) = p.at.element.as_str().split_once(',')?;
    Some([i.parse().ok()?, j.parse().ok()?])
}

/// What a copy picked is called in its box: by its place, both
/// directions' where it goes two ways.
pub fn instance_label(t: &FeatureTool, p: &Pick) -> Option<String> {
    let [i, j] = instance_of(p)?;
    let two =
        t.op.as_ref()
            .and_then(Op::pattern)
            .is_some_and(|p| p.two_way());
    Some(if two {
        words::instance_i_j(&(i + 1), &(j + 1)).to_string()
    } else {
        words::instance_i(&(i + 1)).to_string()
    })
}

/// The copies a pattern makes, each by its place and where its dot is,
/// while the box clicks go into takes them (its Instances to Skip): the
/// dots the view shows and a click on one leaves out or takes back.
pub fn copies_shown(t: &FeatureTool) -> Vec<([u32; 2], DVec3)> {
    let (Some(on), Some(p)) = (&t.contract, t.op.as_ref().and_then(Op::pattern)) else {
        return vec![];
    };
    let o = options_of(t);
    if !on
        .active_now(&o)
        .is_some_and(|i| i.set.looks_for(cad_tools::Kind::Instance))
    {
        return vec![];
    }
    crate::feature_patterns::instances(t, p)
}

/// A circular pattern's centre on its axis, the axis and the way out
/// from it to its first copy, once the engine has placed it.
fn round_of(t: &FeatureTool) -> Option<(DVec3, DVec3, DVec3)> {
    let p = t.op.as_ref()?.pattern()?;
    let pivot = p.pivot?;
    let axis = t.axis.normalize_or_zero();
    let centre = pivot + axis * (t.anchor - pivot).dot(axis);
    let out = t.anchor - centre;
    (out.length() > 1e-6 && axis != DVec3::ZERO).then_some((centre, axis, out))
}

/// Where Direction 2's arrow starts and its way, once the engine has
/// said (`FeatureResult::refs`).
fn second_way(t: &FeatureTool) -> Option<(DVec3, DVec3)> {
    let second = t.placed.get(1)?;
    let [a, b] = [second.points.first()?, second.points.get(1)?].map(|q| DVec3::from_array(*q));
    let way = (b - a).normalize_or_zero();
    (way != DVec3::ZERO).then_some((a, way))
}

/// What a mirror's or a pattern's picks copy, by name: each feature or
/// body whole, a face of one standing for it.
fn copies(picks: &[Pick]) -> Vec<ObjectName> {
    picks
        .iter()
        .filter_map(|p| match p.element {
            Element::Feature | Element::Body => Some(p.at.object.clone()),
            _ => p.made_by.clone().or_else(|| p.owner.clone()),
        })
        .collect()
}

/// A profile's picks as the target its spec is built from: a sketch's
/// regions (each by a point inside it), the sketch whole, or a face.
fn profile_target(profile: &[Pick]) -> Target {
    match profile {
        [] => Target::Pending,
        [p, ..] if matches!(p.element, Element::Face(_)) => Target::Face(wire(&p.at)),
        [p, ..] => Target::Sketch(
            p.at.object.clone(),
            profile.iter().filter_map(|p| p.inside).collect(),
        ),
    }
}

/// What a tool on its contract takes from the part open beyond its
/// picks, worked out before its fields follow them (`place`): where its
/// profile is and whether it is a busy sketch's whole (an extrude's
/// arrow, a revolve's dot); where the line its axis is lies; a sketch's
/// one centreline, which a revolve turns about unasked.
pub struct Placing {
    profile: Option<(DVec3, DVec3)>,
    /// A profile of curves, or one with a direction or a start of its own:
    /// what it, the direction and the start are, by name, which the arrow
    /// is placed again from when they change.
    curves: Option<Vec<String>>,
    /// The profile's normal, which a Plane start's arrow moves along to
    /// (`feature_extrude::built`).
    normal: Option<DVec3>,
    busy: bool,
    /// Its profile's sketch closes (a Base Flange: a plate).
    closes: bool,
    axis: Option<[DVec3; 2]>,
    centreline: Option<(Pick, Option<[DVec3; 2]>)>,
    target: Target,
    turns_about: Option<ElementRef>,
}

/// `Placing`, from the part open and the tool's picks as they are.
pub fn placing(d: &OpenDocument, t: &FeatureTool) -> Option<Placing> {
    let on = t.contract.as_ref()?;
    let profile = on.inputs.of("profile");
    let axis = on.inputs.of("axis").first();
    let sketch = profile
        .first()
        .filter(|p| matches!(p.element, Element::Sketch | Element::Region))
        .map(|p| p.owner.clone().unwrap_or_else(|| p.at.object.clone()));
    let centreline = sketch
        .as_ref()
        .and_then(|s| crate::app_state::ops::centerline(d, s))
        .and_then(|(r, line)| Some((pick_of(d, &r)?, line)));
    // curves go along a direction picked; any other profile too, turned to
    // its normal's side as the build turns it
    let curves = profile.first().is_some_and(is_curve);
    let direction = on.inputs.of("direction").first();
    let mut frame = profile_frame(d, profile);
    let normal = frame.map(|(_, n)| n);
    if let (Some((anchor, normal)), Some(way)) =
        (frame, direction.and_then(|p| direction_way(d, p)))
    {
        let way = if curves || way.dot(normal) >= 0.0 {
            way
        } else {
            -way
        };
        if curves || way.dot(normal).abs() > 1e-6 {
            frame = Some((anchor, way));
        }
    }
    // from where an Offset start puts it, along the way it goes, as the
    // engine places it: an edit opened places its arrow
    // here before anything is built; a plane picked the engine's build says
    if t.kind == ToolKind::Extrude
        && t.extrude.start == crate::feature_extrude::Start::Offset
        && let (Some((anchor, way)), Some((_, normal))) = (frame, profile_frame(d, profile))
        && way.dot(normal).abs() > 1e-6
    {
        frame = Some((
            anchor + way * (t.extrude.start_offset / way.dot(normal)),
            way,
        ));
    }
    let start = (t.kind == ToolKind::Extrude
        && t.extrude.start != crate::feature_extrude::Start::Sketch)
        .then(|| {
            format!(
                "start:{}:{}",
                t.extrude.start.word(),
                t.extrude.start_offset
            )
        });
    Some(Placing {
        profile: frame,
        normal,
        curves: (curves || direction.is_some() || start.is_some()).then(|| {
            profile
                .iter()
                .chain(direction)
                .map(|p| format!("{}/{}", p.at.object.as_str(), p.at.element.as_str()))
                .chain(start)
                .collect()
        }),
        busy: busy_sketch(d, profile),
        closes: profile.first().is_some_and(|p| {
            matches!(p.element, Element::Region)
                || d.sketches
                    .get(p.owner.as_ref().unwrap_or(&p.at.object))
                    .is_some_and(|(state, _)| crate::feature_sheet::closes(state))
        }),
        axis: axis.and_then(|p| axis_line(d, &wire(&p.at))),
        centreline,
        target: t.target.clone(),
        turns_about: crate::feature_ops::axis_of(t).cloned(),
    })
}

/// Where the line an axis pick lies runs, where the view knows it (a
/// reference axis, a sketch's line, a straight edge); a round face's the
/// engine says once it has built.
fn axis_line(d: &OpenDocument, r: &ElementRef) -> Option<[DVec3; 2]> {
    if r.element.as_str().is_empty() {
        return crate::refgeom_view::axis_line(d, &r.object);
    }
    if r.element.as_str().starts_with("Face") {
        return None;
    }
    d.curve_ends(r)
}

/// After its fields followed its picks (`sync`): an extrude's arrow on
/// its profile, a revolve's dot on its profile and its axis where the
/// line picked lies; a busy sketch whole waiting for its regions; a
/// revolve of a sketch with one centreline turning about it unasked.
pub fn place(t: &mut FeatureTool, p: Placing) {
    if let Some(Op::BaseFlange(b)) = t.op.as_mut() {
        b.closed = p.closes;
    }
    let moved = t.target != p.target;
    // curves added, taken out or turned by a direction move the arrow,
    // though the profile's target (their sketch) stays; a direction picked
    // or taken out of any profile's too
    let curves_moved = p.curves != t.extrude.placed_from;
    match t.kind {
        ToolKind::Extrude if moved || curves_moved => {
            if let Some((anchor, axis)) = p.profile {
                t.anchor = anchor;
                t.axis = axis.normalize_or_zero();
            }
            t.extrude.placed_from = p.curves.clone();
            t.extrude.profile_normal = p.normal;
            t.needs_regions = p.busy && !t.surface;
        }
        // a shell's arrow on its first face, a hole's on its first place,
        // into the material, until the engine places it
        ToolKind::Op(OpKind::Shell | OpKind::Hole) if t.feature.is_none() => {
            let id = if t.kind == ToolKind::Op(OpKind::Hole) {
                "positions"
            } else {
                "faces"
            };
            let first = t
                .contract
                .as_ref()
                .and_then(|on| on.inputs.of(id).first())
                .and_then(|p| p.plane);
            if let Some([c, n]) = first {
                t.anchor = DVec3::from_array(c);
                t.axis = -DVec3::from_array(n);
            }
        }
        // a plane's arrow on what it is offset from, along its normal, once
        // its references change (an edit's where the engine put it)
        ToolKind::Plane if moved => {
            let flat = t
                .contract
                .as_ref()
                .and_then(|on| on.inputs.of("refs").iter().find_map(|p| p.plane));
            if let Some([c, n]) = flat {
                t.anchor = DVec3::from_array(c);
                t.axis = DVec3::from_array(n).normalize_or_zero();
            }
        }
        // a sweep of a busy sketch whole waits for its regions
        ToolKind::Op(OpKind::Sweep) if moved => {
            if let Some((anchor, _)) = p.profile {
                t.anchor = anchor;
            }
            t.needs_regions = p.busy && !t.surface;
        }
        ToolKind::Op(OpKind::Revolve) => {
            let mut line = p.axis;
            // its dot turns from the profile's centre (an edit's too, which
            // the engine may place nowhere); of curves, placed again only when
            // they change, else where the engine put it
            if let Some((anchor, _)) = p.profile
                && (p.curves.is_none() || curves_moved)
            {
                t.anchor = anchor;
                t.extrude.placed_from = p.curves.clone();
            }
            if moved {
                t.needs_regions = p.busy && !t.surface;
                // a sketch's one centreline is its axis, unasked
                if let (Some((c, l)), Some(on)) = (p.centreline, t.contract.as_mut())
                    && on.inputs.of("axis").is_empty()
                {
                    on.inputs.put("axis", c);
                    // clicks stay with the profile, for its regions
                    on.active = None;
                    line = l;
                    sync(t);
                }
            }
            let changed = crate::feature_ops::axis_of(t) != p.turns_about.as_ref();
            if let Some(Op::Revolve(r)) = t.op.as_mut()
                && (changed || r.pivot.is_none())
            {
                // where the line picked lies (an edit the engine placed
                // nothing for too); a round face's the engine says once it
                // has built
                match line {
                    Some([a, b]) if (b - a).length() > 1e-9 => {
                        let way = (b - a).normalize();
                        r.pivot = Some(a);
                        // the way the engine turns it, kept where it said
                        if changed || t.axis.dot(way).abs() < 0.999 {
                            t.axis = way;
                        }
                    }
                    _ if changed => r.pivot = None,
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// An edit opened (`feature.get`): the inputs its fields hold, as picks of
/// the part open now; what the part no longer has stays, named as it
/// was, for its row to say so (`gone`).
pub fn inputs_of(d: &OpenDocument, t: &FeatureTool) -> cad_tools::Inputs {
    let mut inputs = cad_tools::Inputs::new();
    // the faces a tool holds many of, their frames worked out together
    // (`picks_of`): one at a time read the part's whole mesh once a face,
    // and an edit or a start on a thousand faces held the window
    let many: Vec<&ElementRef> = match t.op.as_ref() {
        // (Extend Surface keeps a face clicked among its edges: its edges)
        Some(Op::Surface(sf)) => sf.faces.iter().chain(&sf.edges).collect(),
        Some(Op::Shell(sh)) => sh.faces.iter().collect(),
        Some(Op::Draft(dr)) => dr.faces.iter().collect(),
        _ => vec![],
    };
    let frames = d.flat_frames(
        &many
            .iter()
            .filter(|r| r.element.as_str().starts_with("Face"))
            .filter(|r| !d.is_sketch(&r.object) && !d.is_curve(&r.object))
            .map(|r| (&r.object, &r.element))
            .collect::<Vec<_>>(),
    );
    let pick = |r: &ElementRef| {
        let known = frames.get(&(r.object.clone(), r.element.clone())).copied();
        pick_with(d, r, known).unwrap_or_else(|| {
            let element = if r.element.as_str().is_empty() {
                Element::Sketch
            } else {
                Element::Face(FaceFacts::UNKNOWN)
            };
            Pick::new(element, r.object.clone(), r.element.as_str())
        })
    };
    let region = |sketch: &ObjectName, point: [f64; 2]| {
        let found = d.regions.get(sketch).and_then(|r| r.at(point));
        let element = found.map_or_else(|| ElementName("Region0".into()), region_element);
        let mut p = pick(&ElementRef {
            object: sketch.clone(),
            element,
        });
        p.element = Element::Region;
        p.owner = Some(sketch.clone());
        p.inside = Some(point);
        p
    };
    let whole = |sketch: &ObjectName| {
        pick(&ElementRef {
            object: sketch.clone(),
            element: ElementName(String::new()),
        })
    };
    match (&t.target, t.kind) {
        (Target::Profiles(profiles), ToolKind::Loft) => {
            for p in profiles {
                match p {
                    Profile::Sketch { sketch, regions } if regions.is_empty() => {
                        inputs.put("profiles", whole(sketch))
                    }
                    Profile::Sketch { sketch, regions } => {
                        for r in regions {
                            inputs.put("profiles", region(sketch, *r));
                        }
                    }
                    Profile::Face(face) => inputs.put("profiles", pick(face)),
                    Profile::Curve(c) => inputs.put("profiles", pick(&c.curve)),
                }
            }
            for g in &t.guides {
                inputs.put("guides", pick(g));
            }
        }
        (Target::Sketch(sketch, points), ToolKind::Extrude) => {
            if points.is_empty() {
                inputs.put("profile", whole(sketch));
            }
            for p in points {
                inputs.put("profile", region(sketch, *p));
            }
        }
        (Target::Face(face), ToolKind::Extrude) => inputs.put("profile", pick(face)),
        (Target::Plane(refs), ToolKind::Plane) => {
            for r in refs {
                inputs.put("refs", pick(r));
            }
        }
        (Target::Edges(edges), ToolKind::Fillet) => {
            for e in edges {
                inputs.put("edges", pick(e));
            }
        }
        (
            Target::Sketch(sketch, points),
            ToolKind::Op(
                OpKind::Revolve
                | OpKind::BaseFlange
                | OpKind::NormalCut
                | OpKind::SketchedBend
                | OpKind::Jog
                | OpKind::Tab,
            ),
        ) => {
            if points.is_empty() {
                inputs.put("profile", whole(sketch));
            }
            for p in points {
                inputs.put("profile", region(sketch, *p));
            }
        }
        (Target::Sketch(sketch, points), ToolKind::Op(OpKind::Sweep)) => {
            if points.is_empty() {
                inputs.put("profile", whole(sketch));
            }
            for p in points {
                inputs.put("profile", region(sketch, *p));
            }
        }
        (
            Target::Face(face),
            ToolKind::Op(
                OpKind::Revolve
                | OpKind::Sweep
                | OpKind::BaseFlange
                | OpKind::NormalCut
                | OpKind::Tab,
            ),
        ) => inputs.put("profile", pick(face)),
        (Target::Bodies(bodies), ToolKind::Knit) => {
            for b in bodies {
                inputs.put(
                    "surfaces",
                    pick(&ElementRef {
                        object: b.clone(),
                        element: ElementName(String::new()),
                    }),
                );
            }
        }
        (Target::Edges(edges), kind) if kind.fills() => {
            for e in edges {
                inputs.put("edges", pick(e));
            }
            for g in &t.guides {
                inputs.put("guides", pick(g));
            }
        }
        (Target::Directions(d), ToolKind::Boundary) => {
            for c in &d.first {
                inputs.put("first", pick(&c.curve));
            }
            for c in &d.second {
                inputs.put("second", pick(&c.curve));
            }
        }
        _ => {}
    }
    if let Some(axis) = crate::feature_ops::axis_of(t) {
        inputs.put("axis", pick(axis));
    }
    // each op's own fields
    match t.op.as_ref() {
        Some(Op::Projected(p)) => {
            for s in &p.sketches {
                inputs.put("sketches", whole(s));
            }
        }
        Some(Op::Bridging(b)) => {
            for (end, (at, face)) in b
                .ends
                .iter()
                .zip([("start", "start_face"), ("end", "end_face")])
            {
                if let Some(r) = &end.at {
                    inputs.put(at, pick(r));
                }
                if let Some(r) = &end.face {
                    inputs.put(face, pick(r));
                }
            }
        }
        // a Cut's bodies by their ids, which the part may show by other
        // names; each piece deleted by its point, named as the kernel last
        // said (`cut_pieces`)
        Some(Op::Cut(c)) => {
            if let Some(r) = &c.tool {
                inputs.put("tool", pick(r));
            }
            for b in &c.bodies {
                inputs.put("bodies", Pick::whole(Element::Body, b.clone()));
            }
            for p in cut_pieces(c) {
                inputs.put("pieces", p);
            }
        }
        Some(Op::RefGeom(g)) => {
            for (r, _) in &g.refs {
                inputs.put(refs_input(g), pick(r));
            }
        }
        Some(Op::BreakCorner(b)) => {
            for r in &b.edges {
                let mut p = pick(r);
                if r.element.as_str().starts_with("Edge") {
                    p.element = Element::Edge(None);
                }
                inputs.put("edges", p);
            }
        }
        Some(Op::CornerRelief(c)) => {
            for r in &c.corners {
                let mut p = pick(r);
                if r.element.as_str().starts_with("Edge") {
                    p.element = Element::Edge(None);
                }
                inputs.put("corners", p);
            }
        }
        Some(Op::ClosedCorner(c)) => {
            for r in &c.faces {
                inputs.put("faces", pick(r));
            }
        }
        Some(Op::BendNotch(n)) => {
            for r in &n.bends {
                inputs.put("bends", pick(r));
            }
        }
        Some(Op::Hem(h)) => {
            for r in &h.edges {
                let mut p = pick(r);
                if r.element.as_str().starts_with("Edge") {
                    p.element = Element::Edge(None);
                }
                inputs.put("edges", p);
            }
        }
        Some(Op::EdgeFlange(e)) => {
            for r in &e.edges {
                let mut p = pick(r);
                // an edge its body no longer has is still an edge
                if r.element.as_str().starts_with("Edge") {
                    p.element = Element::Edge(None);
                }
                inputs.put("edges", p);
            }
        }
        Some(Op::Surface(sf)) => match sf.kind {
            OpKind::Thicken => {
                for b in &sf.bodies {
                    inputs.put("bodies", Pick::whole(Element::Body, b.clone()));
                }
            }
            OpKind::ExtendSurface | OpKind::RepairSurface => {
                for e in &sf.edges {
                    let mut p = pick(e);
                    // an edge its body no longer has is still an edge
                    if e.element.as_str().starts_with("Edge") {
                        p.element = Element::Edge(None);
                    }
                    inputs.put("edges", p);
                }
            }
            _ => {
                if let Some(sketch) = &sf.sketch {
                    inputs.put("sketch", whole(sketch));
                }
                for f in &sf.faces {
                    inputs.put("faces", pick(f));
                }
            }
        },
        Some(Op::Sweep(w)) => {
            for p in &w.path {
                inputs.put("path", pick(p));
            }
        }
        Some(Op::Shell(sh)) => {
            for f in &sh.faces {
                inputs.put("faces", pick(f));
            }
        }
        Some(Op::Draft(d)) => {
            if let Some(n) = &d.neutral {
                inputs.put("neutral", pick(n));
            }
            for f in &d.faces {
                inputs.put("faces", pick(f));
            }
        }
        // where a hole's holes go: a sketch of points, or places on a face,
        // in its plane as the part has it now
        Some(Op::Hole(h)) => {
            use crate::feature_ops::HoleAt;
            match &h.at {
                HoleAt::Sketch(sketch) => {
                    inputs.put("positions", Pick::whole(Element::Sketch, sketch.clone()))
                }
                HoleAt::Face { face, points, .. } => {
                    let face = pick(face);
                    for p in points {
                        let place = place_on(&face, DVec3::from_array(*p)).unwrap_or_else(|| {
                            let mut place = Pick::new(
                                Element::Place,
                                face.at.object.clone(),
                                place_name(&face.at.element, DVec3::from_array(*p)),
                            );
                            place.point = Some(*p);
                            place
                        });
                        inputs.put("positions", place);
                    }
                }
                HoleAt::Nowhere => {}
            }
        }
        // an Import's bodies its file holds that it keeps (ticked)
        Some(Op::Import(i)) => {
            for b in i.found.iter().filter(|b| b.ticked) {
                inputs.put("bodies", Pick::whole(Element::Body, b.object.clone()));
            }
        }
        // a combine's bodies, its main body first; a Delete Body's
        Some(Op::Bodies(b)) if matches!(b.kind, OpKind::Combine | OpKind::DeleteBody) => {
            for (i, name) in b.bodies.iter().enumerate() {
                let id = if i == 0 && b.kind == OpKind::Combine {
                    "main"
                } else {
                    "bodies"
                };
                inputs.put(id, Pick::whole(Element::Body, name.clone()));
            }
        }
        // what a scale scales, and the point it scales about
        Some(Op::Bodies(b)) if b.kind == OpKind::Scale => {
            for name in &b.bodies {
                inputs.put("bodies", Pick::whole(Element::Body, name.clone()));
            }
            for r in &b.faces {
                inputs.put("faces", face_or_edge(d, r));
            }
            if let Some(r) = &b.scaling.point {
                let p = pick_of(d, r).unwrap_or_else(|| match r.element.as_str() {
                    "" => Pick::whole(Element::Point, r.object.clone()),
                    e => Pick::new(Element::Vertex, r.object.clone(), e),
                });
                inputs.put("point", p);
            }
            if let Some(r) = &b.scaling.frame {
                inputs.put("frame", plane_pick(d, r));
            }
        }
        // what a move moves, and the references its way goes by (gone from
        // the part before it too, their rows saying so)
        Some(Op::Bodies(b)) if b.kind == OpKind::MoveBodies => {
            for name in &b.bodies {
                inputs.put("bodies", Pick::whole(Element::Body, name.clone()));
            }
            for r in &b.faces {
                inputs.put("faces", face_or_edge(d, r));
            }
            let m = &b.moving;
            if let Some(r) = &m.frame {
                inputs.put("frame", plane_pick(d, r));
            }
            let mut put = |id: &'static str, r: &Option<ElementRef>, whole: Element| {
                if let Some(r) = r {
                    let p = pick_of(d, r).unwrap_or_else(|| match r.element.as_str() {
                        "" => Pick::whole(whole, r.object.clone()),
                        e if e.starts_with("Edge") => {
                            Pick::new(Element::Edge(None), r.object.clone(), e)
                        }
                        e if e.starts_with("Vertex") => {
                            Pick::new(Element::Vertex, r.object.clone(), e)
                        }
                        e => Pick::new(Element::Face(FaceFacts::UNKNOWN), r.object.clone(), e),
                    });
                    inputs.put(id, p);
                }
            };
            match m.how {
                BodyMove::Along => put("along", &m.along, Element::Axis),
                BodyMove::PointToPoint => {
                    put("from", &m.from, Element::Point);
                    put("to", &m.to, Element::Point);
                }
                BodyMove::Rotate if m.about.is_none() => put("axis", &m.axis, Element::Axis),
                BodyMove::Rotate => put("centre", &m.centre, Element::Point),
                BodyMove::Translate if m.turn_after => put("turn_axis", &m.axis, Element::Axis),
                BodyMove::Translate => {}
            }
        }
        // what a mirror or a pattern copies, each whole (gone from the part
        // before it too, its row saying so), and its plane, direction or axis
        Some(Op::Pattern(p)) => {
            for f in &p.copies.features {
                inputs.put("features", Pick::whole(Element::Feature, f.clone()));
            }
            for b in &p.copies.body_names {
                inputs.put("bodies", Pick::whole(Element::Body, b.clone()));
            }
            let line = |r: &ElementRef| {
                pick_of(d, r).unwrap_or_else(|| match r.element.as_str() {
                    "" if p.kind == OpKind::Mirror => Pick::whole(Element::Plane, r.object.clone()),
                    "" => Pick::whole(Element::Axis, r.object.clone()),
                    e if e.starts_with("Edge") => {
                        Pick::new(Element::Edge(None), r.object.clone(), e)
                    }
                    e => Pick::new(Element::Face(FaceFacts::UNKNOWN), r.object.clone(), e),
                })
            };
            let first = match p.kind {
                OpKind::Mirror => "plane",
                OpKind::LinearPattern => "direction",
                _ => "axis",
            };
            if let Some(r) = &p.first {
                inputs.put(first, line(r));
            }
            if let Some(r) = &p.second {
                inputs.put("direction2", line(r));
            }
            for at in &p.skip {
                inputs.put("skip", instance(*at));
            }
        }
        _ => {}
    }
    if t.kind == ToolKind::Extrude {
        let o = options_of(t);
        let tool = &cad_tools::EXTRUDE;
        let into = |ids: [&'static str; 3]| ids.into_iter().find(|id| tool.input(&o, id).is_some());
        if let Some(r) = &t.extrude.end_ref
            && let Some(id) = into(["end_point", "end_face", "end_body"])
        {
            inputs.put(id, pick(r));
        }
        if let Some(r) = t.extrude.second.as_ref().and_then(|s| s.end_ref.as_ref())
            && let Some(id) = into(["end2_point", "end2_face", "end2_body"])
        {
            inputs.put(id, pick(r));
        }
    }
    inputs
}

/// Puts a tool on its contract, from the fields it was started or opened
/// with: its inputs as they hold them, clicks into the first input still
/// wanting picks.
/// An Import's box anew from its ticks: after its read answered, its panel
/// ticked or unticked a body, or an edit opened (its bodies come with
/// `feature.get`). On its contract its box holds the bodies it keeps.
pub fn import_ticked(t: &mut FeatureTool) {
    let Some(Op::Import(i)) = t.op.as_mut() else {
        return;
    };
    let kept: Vec<Pick> = i
        .found
        .iter()
        .filter(|b| b.ticked)
        .map(|b| Pick::whole(Element::Body, b.object.clone()))
        .collect();
    i.set_boxed(kept.iter().map(|p| p.at.object.clone()).collect());
    let o = options_of(t);
    let on = t
        .contract
        .get_or_insert_with(|| OnContract::new(&cad_tools::IMPORT, &o));
    on.inputs = cad_tools::Inputs::default();
    for p in kept {
        on.inputs.put("bodies", p);
    }
}

pub fn put_on(d: &OpenDocument, t: &mut FeatureTool) {
    put_on_from(d, t, None);
}

/// Each box's curves of the Curves joined to others once, by the first of
/// them, however they came in (a selection made first holds every one, a
/// call): one curve, as a click takes it.
fn joined_once(d: &OpenDocument, inputs: &mut cad_tools::Inputs) {
    let ids: Vec<String> = inputs.ids().map(str::to_owned).collect();
    for id in ids {
        let mut once: Vec<Pick> = vec![];
        for mut p in inputs.of(&id).iter().cloned() {
            p.at.element = d.joined_as_one(&p.at.object, &p.at.element);
            if !once.iter().any(|q| q.at == p.at) {
                once.push(p);
            }
        }
        if once.len() != inputs.of(&id).len()
            || once.iter().zip(inputs.of(&id)).any(|(a, b)| a.at != b.at)
        {
            inputs.set(&id, once);
        }
    }
}

/// The region of `sketch` at `point`, which the sketch no longer has, as a
/// pick of a box: named apart from every region and from the others lost, so
/// its row is its own, and noted lost, its row saying why.
fn lose_region(on: &mut OnContract, sketch: &ObjectName, point: [f64; 2]) -> Pick {
    let pick = Pick::new(
        Element::Region,
        sketch.clone(),
        format!("LostRegion{}", on.lost.len() + 1),
    )
    .on(sketch.clone())
    .inside(point);
    on.lost.push((
        pick.at.clone(),
        crate::picks::lost_because(words::THE_SKETCH_CHANGED_AND_THIS_REGION),
    ));
    pick
}

/// The regions held that their sketches no longer have: each lost in its row,
/// where it stands (a loft's order is its shape), and never sent, until its ×
/// takes it out or a dimension typed in the panel brings it back. A sketch not read yet says nothing of its regions.
fn regions_gone(d: &OpenDocument, on: &mut OnContract) {
    let ids: Vec<String> = on.inputs.ids().map(str::to_owned).collect();
    for id in ids {
        let mut picks = on.inputs.of(&id).to_vec();
        let mut any = false;
        for p in picks.iter_mut().filter(|p| p.element == Element::Region) {
            let there = p
                .inside
                .and_then(|at| Some((at, d.regions.get(&p.at.object)?.at(at))));
            if let Some((at, None)) = there {
                let sketch = p.at.object.clone();
                *p = lose_region(on, &sketch, at);
                any = true;
            }
        }
        if any {
            on.inputs.set(&id, picks);
        }
    }
}

/// A loft's faces and edges the part before it no longer has
/// (`FeatureTool::gone`): lost in their rows, where they stand, and never
/// dropped by a build as another tool's are, since through the other profiles it
/// is another shape. Named as the engine names them: what they
/// were is not there to be read. Its guides are dropped as before.
fn faces_gone(t: &FeatureTool, on: &mut OnContract) {
    if t.kind != ToolKind::Loft {
        return;
    }
    let gone = |p: &&Pick| t.gone(&wire(&p.at)).is_some();
    let picks = on.inputs.of("profiles").iter().filter(gone);
    let lost: Vec<_> = picks.map(|p| p.at.clone()).collect();
    for at in lost {
        on.lost.push((
            at,
            crate::picks::lost_because(words::AN_EARLIER_FEATURE_CHANGED_AND_THE),
        ));
    }
}

/// What a loft opened on a sketch that changed under it says, its row marked
/// besides: whose regions are gone and what brings them back.
pub fn says_regions_gone(d: &OpenDocument, t: &FeatureTool) -> Option<cad_words::Text> {
    let on = t.contract.as_ref().filter(|_| t.kind == ToolKind::Loft)?;
    let gone: Vec<&Pick> = on.lost_regions("profiles").collect();
    let mut sketches: Vec<String> = vec![];
    for p in &gone {
        let name = d.label_of(&p.at.object);
        if !sketches.contains(&name) {
            sketches.push(name);
        }
    }
    let several = sketches.len();
    let sketches = cad_words::and_list_text(&sketches);
    Some(match gone.len() {
        0 => return None,
        1 => words::sketches_changed_and_one_of_its(several, sketches),
        n => words::sketches_changed_and_n_of_whose(n, several, sketches),
    })
}

/// A call's regions as their sketches number them now, each by the point inside
/// it: what the engine says of a pick is said of the row that holds it. A call names them by their place among the regions picked.
pub fn regions_numbered(d: &OpenDocument, call: &ToolCall) -> ToolCall {
    let mut call = call.clone();
    for p in call.inputs.values_mut().flatten() {
        if let (Some(at), Some(regions)) = (p.inside, d.regions.get(&p.object)) {
            p.element = crate::app_state::region_named(regions.at(at));
        }
    }
    call
}

/// [`put_on`], its inputs from its fields, or from `call` (an edit opened
/// from its call, [`open_call`]).
fn put_on_from(d: &OpenDocument, t: &mut FeatureTool, call: Option<&ToolCall>) {
    let Some(tool) = contract_of(t.kind) else {
        return;
    };
    // an edit sweeps a Cut's curve the way it was made, else the way the view
    // looks as it opens
    if let (Some(call), Some(Op::Cut(c))) = (call, t.op.as_mut()) {
        c.view = call
            .view
            .or_else(|| Some((-d.camera.direction()).to_array()));
    }
    let o = options_of(t);
    let mut on = OnContract::new(tool, &o);
    on.inputs = match call {
        Some(call) => inputs_of_call(d, tool, &o, call),
        None => inputs_of(d, t),
    };
    regions_gone(d, &mut on);
    faces_gone(t, &mut on);
    joined_once(d, &mut on.inputs);
    // a Cut's pieces, each by its point, named as the kernel last said
    if let (Some(_), Some(Op::Cut(c))) = (call, &t.op) {
        on.inputs.set("pieces", cut_pieces(c));
    }
    // each pick's own say, as its call carries it; a pick with none has the
    // call's choice for them all where the tool has one by that id (Velar's
    // Meets the surfaces), as the engine reads it
    for input in tool.inputs_now(&o) {
        let all = call
            .zip(input.each)
            .filter(|(_, each)| tool.options.iter().any(|o| o.id == each.id))
            .and_then(|(c, each)| c.choice(each.id));
        for p in call.map_or(&[][..], |c| c.input(input.id)) {
            let at = cad_core::ids::ElementRef {
                object: p.object.clone(),
                element: p.element.clone(),
            };
            let said = p.choice.as_deref().or(all);
            if let Some(word) = said.and_then(|w| each_word(input, w)) {
                on.each.push((input.id, at.clone(), word));
            }
            if let Some(j) = p.joined {
                on.joined.push((input.id, at.clone(), j));
            }
            if p.other_face {
                on.other_face.push((input.id, at));
            }
        }
    }
    // an extrude's regions its sketch lost since: listed in its box as lost,
    // with why, never sent, until their × or OK drops them or a
    // dimension typed in its panel brings them back
    if let Target::Sketch(sketch, _) = &t.target {
        for point in &t.lost {
            let pick = lose_region(&mut on, sketch, *point);
            on.inputs.put("profile", pick);
        }
    }
    // a fillet's edges the part before it no longer has: rows of its box,
    // lost with why, where they were drawn dashed (`missing`), until a
    // build drops them
    if t.kind == ToolKind::Fillet {
        let on_what = t.base.clone().unwrap_or_else(|| t.body.clone());
        for i in 0..t.missing.len() {
            let pick = Pick::new(
                Element::Edge(None),
                on_what.clone(),
                format!("LostEdge{}", i + 1),
            );
            on.lost.push((
                pick.at.clone(),
                crate::picks::lost_because(words::THE_MODEL_BEFORE_THIS_FEATURE_CHANGED),
            ));
            on.inputs.put("edges", pick);
        }
    }
    // a fill's edges each meet as they were asked to
    if let Target::Edges(edges) = &t.target
        && t.kind.fills()
    {
        for (i, e) in edges.iter().enumerate() {
            let word = contact_word(t.edge_contact(i));
            if word != "contact" {
                on.each.push(("edges", core(e), word));
            }
            if let Some(Some(j)) = t.edge_joined.get(i) {
                on.joined.push(("edges", core(e), *j));
            }
            if t.edge_other.get(i).copied().unwrap_or(false) {
                on.other_face.push(("edges", core(e)));
            }
        }
    }
    // a boundary's curves each meet as they were asked to
    if let Target::Directions(d) = &t.target {
        for (id, list) in [("first", &d.first), ("second", &d.second)] {
            for c in list {
                let word = contact_word(c.contact);
                if word != "contact" {
                    on.each.push((id, core(&c.curve), word));
                }
                if let Some(j) = c.joined {
                    on.joined.push((id, core(&c.curve), j));
                }
                if c.other_face {
                    on.other_face.push((id, core(&c.curve)));
                }
            }
        }
    }
    // a bridge's ends each meet as they were asked to, as far as they asked
    if let Some(Op::Bridging(b)) = &t.op {
        for (end, at) in b.ends.iter().zip(["start", "end"]) {
            if let Some(r) = &end.at {
                on.each.push((at, core(r), contact_word(end.contact)));
            }
        }
        let tensions = [b.ends[0].tension, b.ends[1].tension];
        t.tension = tensions;
    }
    // a loft's curves, likewise
    if let Target::Profiles(profiles) = &t.target {
        for p in profiles {
            if let Profile::Curve(c) = p {
                let word = contact_word(c.contact);
                if word != "contact" {
                    on.each.push(("profiles", core(&c.curve), word));
                }
                if let Some(j) = c.joined {
                    on.joined.push(("profiles", core(&c.curve), j));
                }
                if c.other_face {
                    on.other_face.push(("profiles", core(&c.curve)));
                }
            }
        }
    }
    on.active_as_picked(&o);
    // the sketches it was made from: drawn and clickable while it runs,
    // one taken out too
    on.keep_sketches(&o);
    // a Cut with what it needs: clicks then go to the pieces
    if let Some(Op::Cut(c)) = &t.op {
        on.lost = cut_lost(c, on.inputs.of("pieces"));
        if on.active.is_none() || !on.waiting(&o) {
            on.active = Some("pieces");
        }
    }
    t.contract = Some(on);
    sync(t);
    // reopened, its rows are the curves it was built with from the start
    read_curves(t);
}

/// A pick's own choice `word` as its input's `each` has it (its static
/// id); none the input does not have.
fn each_word(input: &Input, word: &str) -> Option<&'static str> {
    input
        .each
        .as_ref()
        .and_then(|e| e.choices.iter().find(|c| c.id == word))
        .map(|c| c.id)
}

/// A Combine whose main body went before a build (`FeatureTool::gone`)
/// takes the next of its bodies as its main one, as its fields do
/// (`feature_ops::forget`), so its call has one.
pub fn main_gone(t: &mut FeatureTool) {
    if t.kind != ToolKind::Op(OpKind::Combine) {
        return;
    }
    let Some(on) = t.contract.as_mut() else {
        return;
    };
    if on.inputs.of("main").is_empty()
        && let Some((first, rest)) = on.inputs.of("bodies").split_first()
    {
        let (first, rest) = (first.clone(), rest.to_vec());
        on.inputs.set("main", vec![first]);
        on.inputs.set("bodies", rest);
    }
}

/// An axis's method as its contract's choice says it.
fn axis_word(m: crate::tool_words::AxisMethod) -> &'static str {
    use crate::tool_words::AxisMethod as M;
    match m {
        M::Line => "line",
        M::TwoPlanes => "two_planes",
        M::Cylinder => "cylinder",
        M::TwoPoints => "two_points",
    }
}

/// A point's method as its contract's choice says it.
fn point_word(m: crate::tool_words::PointMethod) -> &'static str {
    use crate::tool_words::PointMethod as M;
    match m {
        M::Vertex => "vertex",
        M::ArcCentre => "arc_centre",
        M::FaceCentre => "face_centre",
    }
}

/// The input an axis's or a point's references go into, by its method.
fn refs_input(g: &crate::feature_refgeom::RefGeom) -> &'static str {
    use crate::tool_words::{AxisMethod, PointMethod};
    match (g.kind, g.axis_method, g.point_method) {
        (OpKind::Point, _, PointMethod::Vertex) => "vertex",
        (OpKind::Point, _, PointMethod::ArcCentre) => "arc",
        (OpKind::Point, _, PointMethod::FaceCentre) => "face",
        (_, AxisMethod::Line, _) => "line",
        (_, AxisMethod::TwoPlanes, _) => "planes",
        (_, AxisMethod::Cylinder, _) => "round",
        (_, AxisMethod::TwoPoints, _) => "points",
    }
}

/// What a reference is to an axis or a point, by what was picked.
fn ref_kind(e: Element) -> crate::feature_refgeom::RefKind {
    use crate::feature_refgeom::RefKind;
    match e {
        Element::Plane => RefKind::Plane,
        Element::Face(_) => RefKind::Face,
        Element::Vertex | Element::SketchPoint { .. } => RefKind::Vertex,
        Element::Axis => RefKind::Axis,
        Element::Point => RefKind::Point,
        _ => RefKind::Edge,
    }
}

/// Whether the first pick chooses how it is placed (`Opt::inferred`): an
/// axis or a point whose method the panel has not chosen, nothing picked.
pub fn inferring(t: &FeatureTool) -> bool {
    matches!(&t.op, Some(Op::RefGeom(g)) if !g.chosen && g.refs.is_empty())
        && t.contract
            .as_ref()
            .is_some_and(|on| on.tool.options.iter().any(|o| o.inferred))
}

/// The first pick chose `choice` of option `opt` (`Tool::infer`): the
/// tool's field follows, still not chosen on the panel.
pub fn infer(t: &mut FeatureTool, opt: &str, choice: &str) {
    if let Some(Op::RefGeom(g)) = t.op.as_mut() {
        let value = serde_json::Value::String(choice.to_owned());
        match opt {
            "axis_method" => {
                if let Ok(m) = serde_json::from_value(value) {
                    g.axis_method = m;
                }
            }
            "point_method" => {
                if let Ok(m) = serde_json::from_value(value) {
                    g.point_method = m;
                }
            }
            _ => {}
        }
    }
    let o = options_of(t);
    if let Some(on) = t.contract.as_mut() {
        on.follow(&o);
    }
}

/// What a Cut's piece is named by among its pieces: the piece (its
/// object, which may be its body's name), not a face of it, so a click on
/// any face of it, faint or not, is the same pick; never a body's whole.
const PIECE: cad_words::Msg = words::PIECE;

/// A Cut's pieces as picks, one per point that deletes one, named by the
/// piece the kernel last said holds it (`CutPiece::object`), else by its
/// place among them.
fn cut_pieces(c: &crate::feature_cut::Cut) -> Vec<Pick> {
    c.delete
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let named = c
                .pieces
                .iter()
                .find(|q| crate::feature_cut::holds(q, x))
                .and_then(|q| q.object.clone());
            let object =
                named.unwrap_or_else(|| ObjectName::from(format!("Piece{}", i + 1).as_str()));
            Pick::new(
                Element::Face(FaceFacts::UNKNOWN),
                object.clone(),
                PIECE.english(),
            )
            .on(object)
            .at_point(*x)
        })
        .collect()
}

/// The points of a Cut's pieces the kernel says no piece holds now: lost,
/// with why, until their × drops them.
fn cut_lost(
    c: &crate::feature_cut::Cut,
    pieces: &[Pick],
) -> Vec<(cad_core::ids::ElementRef, crate::picks::Verdict)> {
    pieces
        .iter()
        .filter(|p| p.point.is_some_and(|x| c.is_lost(&[x])))
        .map(|p| {
            (
                p.at.clone(),
                crate::picks::lost_because(words::NO_PIECE_THERE_NOW_THE_BODIES),
            )
        })
        .collect()
}

/// A build came back to an op on its contract: its picks by the names the
/// kernel gave them (a Cut's bodies; its pieces by the piece holding each
/// point, those no piece holds now lost).
pub fn built_op(t: &mut FeatureTool) {
    // a surface tool's: as its build names them (picked on the preview,
    // named on the part before it)
    if let Some(Op::Surface(sf)) = &t.op {
        let (input, names): (&str, Vec<cad_core::ids::ElementRef>) = match sf.kind {
            OpKind::Thicken => (
                "bodies",
                sf.bodies
                    .iter()
                    .map(|b| cad_core::ids::ElementRef {
                        object: b.clone(),
                        element: ElementName::default(),
                    })
                    .collect(),
            ),
            OpKind::ExtendSurface | OpKind::RepairSurface => {
                ("edges", sf.edges.iter().map(core).collect())
            }
            _ => ("faces", sf.faces.iter().map(core).collect()),
        };
        if let Some(on) = t.contract.as_mut()
            && on.inputs.of(input).len() == names.len()
        {
            on.rename(input, names);
        }
        return;
    }
    let Some(Op::Cut(c)) = &t.op else { return };
    let (bodies, pieces) = (c.bodies.clone(), cut_pieces(c));
    let Some(on) = t.contract.as_mut() else {
        return;
    };
    if on.inputs.of("bodies").len() == bodies.len() {
        on.rename(
            "bodies",
            bodies.iter().map(|b| cad_core::ids::ElementRef {
                object: b.clone(),
                element: ElementName::default(),
            }),
        );
    }
    if on.inputs.of("pieces").len() == pieces.len() {
        on.rename("pieces", pieces.iter().map(|p| p.at.clone()));
    }
    if let Some(Op::Cut(c)) = &t.op {
        on.lost = cut_lost(c, on.inputs.of("pieces"));
    }
}

/// What a click routed into `input` is to the tool, beyond what its
/// element is: a Cut's body by its lasting id (a piece clicked among the
/// bodies the body it was cut from), a piece by the point clicked on it, a
/// face of what it shows as built named on its feature. `Err` with why,
/// or none to say: nothing taken (a face of no piece among the pieces).
pub fn taken(
    d: &OpenDocument,
    t: &FeatureTool,
    input: &str,
    pick: Pick,
    at: Option<[f64; 3]>,
) -> Result<Pick, Option<cad_words::Text>> {
    // what it adds see-through is no element of the part: nothing a tool
    // takes. The view finds what shows through it
    // (`show_preview`); this holds where the preview is meshed anew from its
    // source, as Hide does. What it leaves out faint goes by the same name and
    // is there to click back: a Cut's pieces, a Delete Body's bodies.
    let on_preview = pick.at.object.as_str() == crate::app_state::PREVIEW_OBJECT;
    if on_preview && !d.ghost_shown() {
        return Err(None);
    }
    // a body it is limited to, whatever the tool: by its lasting id, for its
    // faces are named by what the tool makes of it
    if input == "only" {
        return limited_to(d, t, &pick);
    }
    // a surface tool's: a face or an edge of what shows as its result
    // named on its feature, as the kernel finds them; nothing on what it
    // adds see-through; Thicken's surfaces by their ids, a solid refused
    if let Some(Op::Surface(sf)) = &t.op {
        if on_preview {
            return Err(None);
        }
        // Split Surface's sketch is the sketch, whatever the view shows
        if input == "sketch" {
            return Ok(pick);
        }
        if sf.kind == OpKind::Thicken {
            return thickens(d, t, &pick.at.object).map(|b| Pick::whole(Element::Body, b));
        }
        let mut pick = pick;
        if let Some(f) = &t.feature
            && crate::app_state::ops::shows_result(d)
        {
            match d
                .named_before_of(&pick.at.object)
                .map(|names| names.get(&pick.at.element))
            {
                // named on the part before by the preview it landed on
                // (`tool_lit::pick_space`)
                Some(Some(Some(_)) | None) => {}
                Some(Some(None)) => {
                    return Err(Some(words::the_result_name_made_that_click(
                        &t.result_name(),
                    )));
                }
                None => pick.at.object = f.clone(),
            }
        }
        return Ok(pick);
    }
    // an Import's: one of the bodies its file holds, kept or drawn faint
    if let Some(Op::Import(i)) = &t.op {
        return match i.found.iter().any(|b| b.object == pick.at.object) {
            true => Ok(pick),
            false => Err(None),
        };
    }
    let Some(Op::Cut(c)) = &t.op else {
        return Ok(pick);
    };
    let piece_of = |name: &ObjectName| c.pieces.iter().find(|q| q.object.as_ref() == Some(name));
    let id = |name: &ObjectName| crate::app_state::ops::body_id(d, name);
    match (input, pick.element) {
        ("bodies", _) | ("tool", Element::Body) => {
            let name = &pick.at.object;
            let body = piece_of(name)
                .and_then(|q| q.body.clone())
                .unwrap_or_else(|| id(name));
            Ok(Pick::whole(Element::Body, body))
        }
        // a piece, faint or not, by where it was clicked
        ("pieces", _) => {
            let owner = pick.owner.clone().ok_or(None)?;
            piece_of(&owner).ok_or(None)?;
            let point = at.ok_or(None)?;
            Ok(Pick::new(pick.element, owner.clone(), PIECE.english())
                .on(owner)
                .at_point(point))
        }
        // a face of the part shown through it: named on the Cut itself;
        // of the part before it, shown while it waits or its build failed
        // (`show_unbuilt`), on the part
        ("tool", Element::Face(_)) => {
            let mut pick = pick;
            if let Some(f) = &t.feature
                && d.tool_shown
                && !d.unbuilt_shown
                && !on_preview
            {
                pick.at.object = f.clone();
            }
            Ok(pick)
        }
        _ => Ok(pick),
    }
}

/// The body a tool is limited to by a click on `pick` (a body's row, or the
/// body a face is on), by its lasting id, for its faces are named by what the
/// tool makes of it: a piece it cuts off a body is that body. One the tool
/// itself makes is refused, and a surface, which is neither cut nor merged
/// into, each saying so.
fn limited_to(
    d: &OpenDocument,
    t: &FeatureTool,
    pick: &Pick,
) -> Result<Pick, Option<cad_words::Text>> {
    use cad_core::document::BodyKind;
    let name = match pick.element {
        Element::Body => &pick.at.object,
        _ => pick.owner.as_ref().ok_or(None)?,
    };
    let of = |name: &ObjectName| {
        let is = |b: &&cad_core::document::Body| &b.name == name || &b.id == name;
        t.bodies.iter().find(is).or(d.bodies().iter().find(is))
    };
    // made by the tool itself: its name, and a piece's own mark after it
    let own = |id: &ObjectName| {
        t.feature.as_ref().is_some_and(|f| {
            id.as_str()
                .strip_prefix(f.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('#'))
        })
    };
    let held = |r: &&cad_protocol::methods::feature::PlacedRef| r.body.as_ref() == Some(name);
    let mut id = match (t.only.iter().find(held), of(name)) {
        (Some(r), _) => r.element.object.clone(),
        (None, Some(b)) => b.id.clone(),
        (None, None) => name.clone(),
    };
    if own(&id) {
        id = of(&id)
            .and_then(|b| b.from.clone())
            .ok_or_else(|| Some(words::the_result_name_made_that_click(&t.result_name())))?;
    }
    if let Some(b) = of(&id)
        && b.kind == BodyKind::Surface
    {
        let does = match t.effective_operation() {
            Operation::Cut => words::CUTS,
            _ => words::MERGES_INTO,
        };
        return Err(Some(words::label_is_a_surface_it_does(does, &b.label)));
    }
    Ok(Pick::whole(Element::Body, id))
}

/// The surface Thicken takes for a click on `name` (a body, or the
/// state its faces show): its id; one an edit's feature used up, as the
/// kernel said its faces show; a solid refused, saying why (but one it
/// made, on its own preview: nothing).
fn thickens(
    d: &OpenDocument,
    t: &FeatureTool,
    name: &ObjectName,
) -> Result<ObjectName, Option<cad_words::Text>> {
    use cad_core::document::BodyKind;
    let Some(body) = d.bodies().iter().find(|b| &b.name == name || &b.id == name) else {
        return t
            .placed
            .iter()
            .find(|r| r.body.as_ref() == Some(name))
            .map(|r| r.element.object.clone())
            .ok_or(None);
    };
    if body.kind == BodyKind::Solid {
        if t.feature.is_some() && crate::app_state::ops::shows_result(d) {
            return Err(None);
        }
        return Err(Some(words::label_is_a_solid_thicken_takes(&body.label)));
    }
    Ok(crate::app_state::ops::body_id(d, &body.name))
}

/// A row's name where the tool says more of a pick than its kind and
/// place (`name`, the frame's): a Cut's piece by the body it was cut
/// from; a face among Extend Surface's edges, its open edges. `None`:
/// the frame's.
pub fn row_name(
    d: &OpenDocument,
    t: &FeatureTool,
    input: &str,
    pick: &Pick,
    name: &str,
) -> Option<String> {
    if let Some(Op::Surface(sf)) = &t.op {
        return (sf.kind == OpKind::ExtendSurface && matches!(pick.element, Element::Face(_)))
            .then(|| words::name_its_open_edges(&name).to_string());
    }
    let Some(Op::Cut(c)) = &t.op else {
        return None;
    };
    if input != "pieces" {
        return None;
    }
    let piece = c
        .pieces
        .iter()
        .find(|q| q.object.as_ref() == Some(&pick.at.object))
        .or_else(|| {
            let x = pick.point?;
            c.pieces.iter().find(|q| crate::feature_cut::holds(q, &x))
        });
    Some(match piece.and_then(|q| q.body.as_ref()) {
        Some(b) => words::piece_of_b(&body_label(d, t, b)).to_string(),
        None if pick.point.is_some_and(|x| c.is_lost(&[x])) => words::A_PIECE.text().into(),
        None => words::PIECE.text().into(),
    })
}

/// A body as its row is named: as the feature that took it says (an
/// edit's), else as the Outliner lists it, by its id or a name it shows
/// by.
pub fn body_label(d: &OpenDocument, t: &FeatureTool, body: &ObjectName) -> String {
    let limited = || {
        let is = |r: &&cad_protocol::methods::feature::PlacedRef| {
            &r.element.object == body || r.body.as_ref() == Some(body)
        };
        t.only.iter().find(is)?.label.clone()
    };
    t.gone_label(body)
        .or_else(limited)
        .unwrap_or_else(|| crate::app_state::delete_body::listed_body(d, &t.placed, body).0)
}

/// Which end of the surface param `id`, a tension, is: 0 its start, 1 its end.
fn tension_end(id: &str) -> usize {
    usize::from(id == "end_tension")
}

/// What the tension of one end of a surface can do, as its last build says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tension {
    /// Nothing built says yet: its buttons work, for what is picked next.
    #[default]
    Unknown,
    /// It shapes the surface, dragged here.
    Shapes(cad_protocol::methods::feature::TensionArrow),
    /// Nothing while the end is met in contact.
    InContact,
    /// Nothing: no face lies beside the end's curve (a sketch's).
    NoFace,
    /// Nothing: the surface has no ends (a loop filled, a network).
    NoEnds,
}

impl Tension {
    /// Where it is dragged, while it shapes the surface.
    fn arrow(self) -> Option<cad_protocol::methods::feature::TensionArrow> {
        match self {
            Tension::Shapes(a) => Some(a),
            _ => None,
        }
    }
}

/// How long the arrow of param `id`, a tension, is at a tension of 1, mm; 0
/// while it has none.
pub fn pull_reach(t: &FeatureTool, id: &str) -> f64 {
    t.pulls[tension_end(id)].arrow().map_or(0.0, |p| p.reach)
}

/// What each end's tension can do, as a build that worked says of its curves.
/// One that failed says nothing, and they stay as they were, so a tension
/// dragged too far drags back.
pub fn take_pulls(t: &mut FeatureTool, refs: &[cad_protocol::methods::feature::PlacedRef]) {
    let loft = t.kind == ToolKind::Loft;
    let surface = loft || t.kind.fills() || t.kind == ToolKind::Boundary;
    // a build that says which curve each row is of says its ends too; a loft
    // through whole sketches has no rows, and no faces beside them
    if !surface || !(loft || refs.iter().any(|r| r.section.is_some())) {
        t.pulls = Default::default();
        return;
    }
    t.pulls = [false, true].map(|last| {
        let end = refs
            .iter()
            .filter_map(|r| r.tension)
            .find(|e| e.last == last);
        match end {
            Some(e) => match e.arrow {
                Some(a) => Tension::Shapes(a),
                None if e.no_face => Tension::NoFace,
                None => Tension::InContact,
            },
            None if loft => Tension::NoFace,
            None => Tension::NoEnds,
        }
    });
}

/// Why the buttons of param `id`, a tension, do nothing now: none while they
/// do, and for any other param.
pub fn idle(t: &FeatureTool, id: &str) -> Option<cad_words::Msg> {
    if !matches!(id, "start_tension" | "end_tension") {
        return None;
    }
    match t.pulls[tension_end(id)] {
        Tension::Unknown | Tension::Shapes(_) => None,
        Tension::InContact => Some(words::SET_THIS_END_TO_TANGENT_OR),
        Tension::NoFace => Some(words::TENSION_NEEDS_THE_EDGE_OF_A),
        Tension::NoEnds => match &t.target {
            Target::Directions(d) if !d.first.is_empty() && !d.second.is_empty() => {
                Some(words::TENSION_WORKS_WITH_CURVES_IN_ONE)
            }
            _ => Some(words::TENSION_WORKS_BETWEEN_SEPARATE_EDGES),
        },
    }
}

/// Where the dot of param `id`'s gizmo is along its way, mm: an
/// extrude's distance or offset where its end is (`FeatureTool::reach`),
/// Direction 2's where its own is. `None` while it has none.
pub fn reach_of(t: &FeatureTool, id: &str) -> Option<f64> {
    match (t.kind, id) {
        // as far as the surface runs on at that tension
        (_, "start_tension" | "end_tension") => {
            let end = tension_end(id);
            t.pulls[end].arrow().map(|p| p.reach * t.tension[end])
        }
        (ToolKind::Extrude, "distance" | "offset") => Some(t.reach()),
        (ToolKind::Extrude, "second" | "second_offset") => crate::feature_extrude::reach2(t),
        // out from the first edge; in through it, a chamfer's
        (ToolKind::Fillet, "radius" | "size") => Some(t.value),
        // a plane's offset, signed; its angle round the edge it turns on
        (ToolKind::Plane, "offset" | "angle") => Some(t.value),
        // into the material from the first face, out the other way
        (ToolKind::Op(OpKind::Shell), "thickness") => Some(t.value),
        // a linear pattern's spacing along Direction 1, Direction 2's
        // along its own, once the engine placed them
        (ToolKind::Op(OpKind::LinearPattern), "spacing") => {
            t.op.as_ref()?.pattern()?.placed.then_some(t.value)
        }
        (ToolKind::Op(OpKind::LinearPattern), "spacing2") => {
            let p = t.op.as_ref()?.pattern()?;
            (p.second_on && second_way(t).is_some()).then_some(p.spacing2)
        }
        // a circular pattern's angle round its axis; its count where the
        // copy it moves is
        (ToolKind::Op(OpKind::CircularPattern), "angle") => {
            round_of(t)?;
            Some(t.op.as_ref()?.pattern()?.angle)
        }
        (ToolKind::Op(OpKind::CircularPattern), "count") => {
            round_of(t)?;
            let p = t.op.as_ref()?.pattern()?;
            Some(crate::feature_patterns::count_angle(
                p,
                t.value.round().max(2.0),
            ))
        }
        // down into the material from the first hole's place; through
        // all, none
        (ToolKind::Op(OpKind::Hole), "depth") => {
            (!t.op.as_ref()?.hole()?.through).then_some(t.value)
        }
        // its first face turned about where it meets the neutral plane
        (ToolKind::Op(OpKind::Draft), "angle") => Some(t.value),
        // an Edge Flange's, once the engine has said where it goes
        (ToolKind::Op(OpKind::EdgeFlange), "length") => match t.op.as_ref()? {
            Op::EdgeFlange(e) => e.arrow.then_some(t.value),
            _ => None,
        },
        // a surface tool's arrow, once the engine has said where it goes
        (
            ToolKind::Op(OpKind::Thicken | OpKind::OffsetSurface | OpKind::ExtendSurface),
            "thickness" | "distance",
        ) => t.op.as_ref()?.surface()?.arrow.then_some(t.value),
        // round from the profile: half way, a mid plane's
        (ToolKind::Op(OpKind::Revolve), "angle") => match t.op.as_ref()?.revolve()?.end {
            TurnEnd::MidPlane => Some(t.value / 2.0),
            _ => Some(t.value),
        },
        _ => None,
    }
}

/// Where param `id`'s gizmo sits (`gizmos::Frame`): on its place's pick
/// as the tool has it: an extrude's profile, along its normal; a
/// fillet's first edge as the engine last built it, out from it.
pub fn frame_of(t: &FeatureTool, id: &str) -> Option<crate::gizmos::Frame> {
    // a tension's from its end's curve, the way the surface leaves it
    if let "start_tension" | "end_tension" = id {
        let p = t.pulls[tension_end(id)].arrow()?;
        return Some(crate::gizmos::Frame::along(
            DVec3::from_array(p.at),
            DVec3::from_array(p.way),
        ));
    }
    // a circular pattern's angle on an arc outside its copies, its count
    // on the copy it moves, round its axis
    if t.kind == ToolKind::Op(OpKind::CircularPattern) {
        let (centre, axis, out) = round_of(t)?;
        let start = if id == "angle" {
            centre + out * 1.35
        } else {
            t.anchor
        };
        return Some(crate::gizmos::Frame::round(centre, axis, start));
    }
    // Direction 2's arrow from where Direction 1's starts
    if t.kind == ToolKind::Op(OpKind::LinearPattern) && id == "spacing2" {
        let (a, way) = second_way(t)?;
        return Some(crate::gizmos::Frame::along(a, way));
    }
    // a revolve's profile's centre round its axis, once the axis is known
    // (the line picked; a round face's once the engine has built)
    if let Some(Op::Revolve(r)) = &t.op {
        return Some(crate::gizmos::Frame::round(r.pivot?, t.axis, t.anchor));
    }
    // a draft's first face's middle about the line it leans on, once the
    // engine has built it
    if let Some(Op::Draft(d)) = &t.op {
        return Some(crate::gizmos::Frame::round(d.pivot?, t.axis, t.anchor));
    }
    // a plane at an angle: its far side round the edge it turns on, as it
    // stands at 0°, once a build has placed it (`plane_hinge`)
    if t.kind == ToolKind::Plane && t.plane_method == PlaneMethod::Angle {
        let [o, x, y0, _] = plane_hinge(t)?;
        return Some(crate::gizmos::Frame::round(o, x, o + y0 * plane_arm(t)));
    }
    Some(crate::gizmos::Frame::along(t.anchor, t.axis))
}

/// Whether an element clicked on the tool's result, while the view shows
/// it, is named on its feature (the engine finds it on the part before
/// it): a draft's, a shell's faces, which it changes.
pub fn names_on_feature(t: &FeatureTool) -> bool {
    matches!(
        t.kind,
        ToolKind::Op(
            OpKind::Draft
                | OpKind::Shell
                | OpKind::Mirror
                | OpKind::Hole
                | OpKind::LinearPattern
                | OpKind::CircularPattern
        )
    )
}

/// Where param `id`'s angle gizmo's arc starts, degrees: a revolve's
/// back from its profile as far as it turns the other way (half its
/// angle, a mid plane; Direction 2's); else at the profile.
pub fn arc_from(t: &FeatureTool, _id: &str) -> f64 {
    match &t.op {
        Some(Op::Revolve(r)) => match r.end {
            TurnEnd::OneWay => 0.0,
            TurnEnd::MidPlane => -t.value / 2.0,
            TurnEnd::TwoWays => -r.second,
        },
        _ => 0.0,
    }
}

/// What a build read of the rows of the tool's boxes of curves, into its model
/// (`OnContract::take_read`); where that moved rows, what it would send next
/// follows, the same curves in the same order (nothing to build again).
pub fn read_curves(t: &mut FeatureTool) {
    let Some(on) = t.contract.as_ref() else {
        return;
    };
    let o = options_of(t);
    let reads: Vec<(&'static str, Vec<crate::tool_model::RowRead>)> = on
        .tool
        .inputs_now(&o)
        .filter(|i| i.chains)
        .map(|i| {
            let rows = on
                .inputs
                .of(i.id)
                .iter()
                .map(|p| {
                    let r = wire(&p.at);
                    let (_, joined, section) = built_row(t, &r);
                    crate::tool_model::RowRead {
                        section,
                        joined,
                        ends: built_ends(t, &r),
                    }
                })
                .collect();
            (i.id, rows)
        })
        .collect();
    // its own build failed: a box it read no curves of keeps the last (a Loft's
    // and a Velar's guides are read all the same)
    let failed = t.error.is_some();
    let Some(on) = t.contract.as_mut() else {
        return;
    };
    let mut moved = false;
    for (id, rows) in reads {
        if failed && rows.iter().all(|r| r.section.is_none()) {
            on.take_ends(&o, id, rows);
        } else {
            moved |= on.take_read(&o, id, rows);
        }
    }
    if moved {
        sync(t);
    }
}

/// Where a pick starts and ends and how long it is, as last built.
fn built_ends(t: &FeatureTool, at: &ElementRef) -> Option<([f64; 3], [f64; 3], f64)> {
    let points = &t
        .placed
        .iter()
        .find(|p| core(&p.element) == core(at))?
        .points;
    let length = points
        .windows(2)
        .map(|w| {
            ((w[0][0] - w[1][0]).powi(2)
                + (w[0][1] - w[1][1]).powi(2)
                + (w[0][2] - w[1][2]).powi(2))
            .sqrt()
        })
        .sum();
    Some((*points.first()?, *points.last()?, length))
}

/// What the last build came to at a pick, under its row, and
/// whether it runs on from the row above as one curve.
pub fn built_row(t: &FeatureTool, at: &ElementRef) -> (Option<String>, bool, Option<u32>) {
    t.placed
        .iter()
        .find(|p| core(&p.element) == core(at))
        .map_or((None, false, None), |p| {
            (p.met.as_ref().map(ToString::to_string), p.joined, p.section)
        })
}

/// What the build says of input `id` beyond its picks, under its box: a
/// fillet carried on along tangent edges past those picked (the engine
/// cannot stop at the edge picked), and a surface a Thicken
/// folds over, which it builds from all the same.
pub fn note_of(t: &FeatureTool, id: &str) -> Option<String> {
    match (t.kind, id) {
        // (the last build's word, gone with the last edge taken out)
        (ToolKind::Fillet, "edges")
            if t.follows > 0
                && t.contract
                    .as_ref()
                    .is_some_and(|on| !on.inputs.of(id).is_empty()) =>
        {
            let n = t.follows;
            Some(words::carries_on_along_n_tangent_edge(n).to_string())
        }
        (ToolKind::Op(OpKind::Thicken), "bodies") => {
            let some = !t.contract.as_ref()?.inputs.of(id).is_empty();
            let folds = t.placed.iter().find_map(|p| p.problem.as_ref());
            folds.filter(|_| some).map(ToString::to_string)
        }
        _ => None,
    }
}

/// What the main value takes typed, as the status bar says it ("type a
/// radius"): a fillet's turns it into a chamfer below none.
pub fn typed_words(t: &FeatureTool, main: &cad_tools::Param) -> String {
    if main.kind == cad_tools::ParamKind::Count {
        return words::HOW_MANY.text().into();
    }
    if t.kind == ToolKind::Fillet && t.value >= 0.0 {
        return words::A_RADIUS_NEGATIVE_CHAMFER.text().into();
    }
    // a scale's, one factor or X's
    if main.kind == cad_tools::ParamKind::Factor {
        return if main.id == "x" {
            words::XS_FACTOR.text().into()
        } else {
            words::A_FACTOR.text().into()
        };
    }
    // the label in a sentence; English's article goes by its first letter,
    // which the message chooses by
    let vowel = main
        .label
        .english()
        .to_lowercase()
        .starts_with(['a', 'e', 'i', 'o', 'u']);
    words::a_word(if vowel { "yes" } else { "no" }, main.label).to_string()
}

/// The keys card's lines a tool's value has beyond its contract's: a
/// fillet's drag the other way, or a minus, the other type.
pub fn more_keys(t: &FeatureTool) -> Vec<(&'static str, &'static str)> {
    match t.kind {
        ToolKind::Fillet if t.value < 0.0 => {
            vec![(words::FILLET_INSTEAD.text(), words::DRAG_OUT.text())]
        }
        ToolKind::Op(OpKind::Draft) => {
            vec![(words::LEAN_THE_FIRST_FACE.text(), words::DRAG.text())]
        }
        ToolKind::Op(OpKind::Shell) => vec![(words::INWARD_OUTWARD.text(), words::DRAG.text())],
        ToolKind::Fillet => vec![(words::CHAMFER_INSTEAD.text(), words::DRAG_IN.text())],
        // which way a surface tool's arrow goes is dragged
        ToolKind::Op(OpKind::Thicken) => vec![(words::SIDE_1_SIDE_2.text(), words::DRAG.text())],
        ToolKind::Op(OpKind::OffsetSurface) => vec![(words::EITHER_WAY.text(), words::DRAG.text())],
        ToolKind::Op(OpKind::ExtendSurface) => vec![(words::HOW_FAR.text(), words::DRAG.text())],
        ToolKind::Op(OpKind::EdgeFlange) => vec![(words::HOW_LONG.text(), words::DRAG.text())],
        // a move's first value, typed straight away (no value at its
        // panel's top), Translate's on to the next
        ToolKind::Op(OpKind::MoveBodies) => {
            match t.op.as_ref().and_then(Op::bodies).map(|b| b.moving.how) {
                // the value a digit goes to: the axis the gizmo last went
                // along (`FeatureTool::type_at`)
                Some(BodyMove::Translate) => {
                    let typed = match t.type_at {
                        Some("dy") => words::TYPE_Y.text(),
                        Some("dz") => words::TYPE_Z.text(),
                        _ => words::TYPE_X.text(),
                    };
                    vec![
                        (typed, "0\u{2013}9"),
                        (words::NEXT_VALUE.text(), words::TAB.text()),
                    ]
                }
                Some(BodyMove::Along) => vec![(words::TYPE_THE_DISTANCE.text(), "0\u{2013}9")],
                Some(BodyMove::Rotate) => vec![(words::TYPE_THE_ANGLE.text(), "0\u{2013}9")],
                _ => vec![],
            }
        }
        _ => vec![],
    }
}

/// The transform gizmo a tool's values are moved and turned by (a param
/// of its contract with `Handle::Transform`, `gizmos::transforms`): at
/// `middle`, the middle of what it moves, as its values say (Move/Copy's,
/// `feature_move::gizmo`). Drawn and dragged by `gizmo_use`.
pub fn transform_of(t: &FeatureTool, middle: DVec3) -> Option<cad_render::gizmo::Gizmo> {
    match t.kind {
        ToolKind::Op(OpKind::MoveBodies) => crate::feature_move::gizmo(t, middle),
        // the scale circle at its pivot
        ToolKind::Op(OpKind::Scale) => crate::feature_bodyops::gizmo(t, middle),
        _ => None,
    }
}

/// Whether R turns its value with no Reverse of its own on its panel:
/// Thicken's, Side 1 to Side 2 (Mid Plane has no other way).
pub fn reversed_by_key(t: &FeatureTool) -> bool {
    t.op.as_ref()
        .and_then(Op::surface)
        .is_some_and(|s| s.kind == OpKind::Thicken && !s.both)
}

/// `feature.option` for what a tool on its contract names an option
/// that its fields hold otherwise (a fillet's type is its size's sign):
/// `None` where it names none of them.
pub fn option(
    t: &mut FeatureTool,
    args: &serde_json::Value,
) -> Option<Result<(), cad_words::Text>> {
    let word = |key: &str| args.get(key).and_then(serde_json::Value::as_str);
    // a mirror's or a pattern's: features or bodies (`{"bodies": bool}`
    // as before); a mirror of bodies merged or not
    if let ToolKind::Op(OpKind::Mirror | OpKind::LinearPattern | OpKind::CircularPattern) = t.kind {
        let flag = |key: &str| args.get(key).and_then(serde_json::Value::as_bool);
        // Direction 2 on or off; the angle shared out or not
        if let (Some(on), Some(Op::Pattern(p))) = (flag("second"), t.op.as_mut()) {
            p.second_on = on;
            follow(t);
            return Some(Ok(()));
        }
        if let (Some(on), Some(Op::Pattern(p))) = (flag("equal"), t.op.as_mut()) {
            p.equal = on;
            t.error = None;
            t.rebuild();
            return Some(Ok(()));
        }
        // a copy's dot clicked: left out, or taken back (the original
        // never)
        if let Some(at) = args.get("skip").and_then(serde_json::Value::as_array) {
            let n = |k: usize| at.get(k).and_then(serde_json::Value::as_u64).unwrap_or(0) as u32;
            let at = [n(0), n(1)];
            if at == [0, 0] {
                return Some(Ok(()));
            }
            let o = options_of(t);
            if let Some(on) = t.contract.as_mut() {
                on.activate(&o, "skip");
                on.toggle(&o, "skip", instance(at));
            }
            sync(t);
            t.error = None;
            t.rebuild();
            return Some(Ok(()));
        }
        let of = word("of")
            .map(|w| w == "bodies")
            .or_else(|| args.get("bodies").and_then(serde_json::Value::as_bool));
        if let Some(bodies) = of {
            // the box left keeps its picks, hidden (neither lit nor built:
            // only the box shown is), so switching back finds them; the
            // contract drops a box an option hides (`Tool::option_changed`)
            let left = if bodies { "features" } else { "bodies" };
            let kept = t.contract.as_ref().map(|on| on.inputs.of(left).to_vec());
            if let Some(Op::Pattern(p)) = t.op.as_mut() {
                p.copies.bodies = bodies;
            }
            follow(t);
            if let (Some(on), Some(kept)) = (t.contract.as_mut(), kept) {
                on.inputs.set(left, kept);
            }
            return Some(Ok(()));
        }
        if let Some(on) = args.get("merge").and_then(serde_json::Value::as_bool) {
            t.merge = on;
            t.rebuild();
            return Some(Ok(()));
        }
        return None;
    }
    // a hole's type, size, fit and end (`{"through"}` as before); a size
    // of its own is to come
    if t.kind == ToolKind::Op(OpKind::Hole) {
        use crate::tool_words::{HoleFit, HoleType};
        if args.get("custom").is_some() {
            return Some(Err(crate::command_bar::NOT_BUILT.into()));
        }
        let read = |key: &str| args.get(key).cloned();
        let hole: Option<HoleType> = match read("hole") {
            Some(v) => match serde_json::from_value(v) {
                Ok(h) => Some(h),
                Err(_) => {
                    return Some(Err(words::HOLE_IS_SIMPLE_COUNTERBORE_COUNTERSINK_OR.into()));
                }
            },
            None => None,
        };
        let fit: Option<HoleFit> = match read("fit") {
            Some(v) => match serde_json::from_value(v) {
                Ok(f) => Some(f),
                Err(_) => return Some(Err(words::FIT_IS_CLOSE_NORMAL_OR_LOOSE.into())),
            },
            None => None,
        };
        let size = word("size")
            .filter(|s| crate::feature_ops::HOLE_SIZES.contains(s))
            .map(str::to_owned);
        let through = word("end")
            .map(|e| e == "through_all")
            .or_else(|| args.get("through").and_then(serde_json::Value::as_bool));
        if hole.is_none() && fit.is_none() && size.is_none() && through.is_none() {
            return None;
        }
        crate::feature_ops::set_hole(t, hole, size.as_deref(), fit, through);
        return Some(Ok(()));
    }
    // a move's way, what Rotate turns about (`{"how": "rotate"}`,
    // `{"about": "axis"}` as before), Copy, an older part's turn dropped
    if t.kind == ToolKind::Op(OpKind::MoveBodies) {
        let flag = |key: &str| args.get(key).and_then(serde_json::Value::as_bool);
        if let Some(w) = word("how") {
            let Some(how) = crate::feature_move::parse_how(w) else {
                return Some(Err(words::HOW_IS_TRANSLATE_ALONG_POINT_TO.into()));
            };
            crate::feature_bodyops::set_how(t, how);
        } else if let Some(w) = word("about") {
            let about = match w {
                "x" => Some(WorldAxis::X),
                "y" => Some(WorldAxis::Y),
                "z" => Some(WorldAxis::Z),
                "axis" => None,
                _ => return Some(Err(words::ABOUT_IS_X_Y_Z_OR.into())),
            };
            if let Some(Op::Bodies(b)) = t.op.as_mut() {
                crate::feature_move::set_about(&mut b.moving, about);
            }
        } else if let Some(w) = word("orientation") {
            if !matches!(w, "plane" | "world") {
                return Some(Err(words::ORIENTATION_IS_PLANE_OR_WORLD.into()));
            }
            if let Some(Op::Bodies(b)) = t.op.as_mut() {
                b.moving.on_plane = w == "plane";
            }
        } else if let Some(w) = word("pivot") {
            let Some(p) = crate::feature_move::BodyPivot::parse(w) else {
                return Some(Err(words::PIVOT_IS_BBOX_MEDIAN_ACTIVE_OR.into()));
            };
            if let Some(Op::Bodies(b)) = t.op.as_mut() {
                b.moving.pivot = p;
            }
        } else if let Some(on) = flag("copy") {
            if let Some(Op::Bodies(b)) = t.op.as_mut() {
                b.moving.copy = on;
            }
        } else if let Some(on) = flag("move_faces") {
            // faces and edges of one body, or whole bodies
            if let Some(Op::Bodies(b)) = t.op.as_mut() {
                b.on_faces = on;
                if on {
                    b.moving.copy = false;
                }
            }
        } else if let Some(on) = flag("turn_after") {
            if let Some(Op::Bodies(b)) = t.op.as_mut() {
                b.moving.turn_after = on;
                if !on {
                    b.moving.axis = None;
                }
            }
        } else {
            return None;
        }
        follow(t);
        return Some(Ok(()));
    }
    // what a scale scales about, and whether one factor or three: turned
    // to three, Y and Z start at the one factor, so nothing jumps
    if t.kind == ToolKind::Op(OpKind::Scale) {
        let value = t.value;
        let Some(Op::Bodies(b)) = t.op.as_mut() else {
            return None;
        };
        if let Some(w) = word("scale_about") {
            let Some(about) = crate::feature_bodyops::ScaleAbout::parse(w) else {
                return Some(Err(words::SCALE_ABOUT_IS_BBOX_MEDIAN_ACTIVE.into()));
            };
            b.scaling.about = about;
            if b.scaling.about != crate::feature_bodyops::ScaleAbout::Point {
                b.scaling.point = None;
            }
        } else if let Some(w) = word("orientation") {
            if !matches!(w, "plane" | "world") {
                return Some(Err(words::ORIENTATION_IS_PLANE_OR_WORLD.into()));
            }
            b.scaling.on_plane = w == "plane";
        } else if let Some(on) = args.get("uniform").and_then(serde_json::Value::as_bool) {
            if !on && b.scaling.uniform {
                b.scaling.y = value;
                b.scaling.z = value;
            }
            b.scaling.uniform = on;
        } else if let Some(on) = args.get("move_faces").and_then(serde_json::Value::as_bool) {
            // faces and edges of one body, or whole bodies
            b.on_faces = on;
        } else {
            return None;
        }
        follow(t);
        return Some(Ok(()));
    }
    // a combine's operation (`{"operation": ...}` as before)
    if t.kind == ToolKind::Op(OpKind::Combine) {
        let op = word("combine").or_else(|| word("operation"))?;
        let op = match op {
            "add" => CombineOperation::Add,
            "subtract" => CombineOperation::Subtract,
            "common" => CombineOperation::Common,
            _ => {
                return Some(Err(words::OPERATION_IS_ADD_SUBTRACT_OR_COMMON.into()));
            }
        };
        if let Some(Op::Bodies(b)) = t.op.as_mut() {
            b.operation = op;
        }
        follow(t);
        return Some(Ok(()));
    }
    // a plane's method, chosen on its panel, any of them whatever is picked: the references it can use kept, the rest
    // out of the box, which waits for what it still needs; kept while the
    // picks build up to it (`FeatureTool::set_plane_refs`)
    if t.kind == ToolKind::Plane {
        return word("plane_method").map(|w| match plane_method_of(w) {
            Some(m) => {
                keep_plane_refs_for(t, m);
                t.set_plane_method(m);
                Ok(())
            }
            None => Err(words::w_is_no_way_to_place(&w)),
        });
    }
    // a shell's walls: its thickness's sign; a hollow is to come
    if t.kind == ToolKind::Op(OpKind::Shell) {
        if let Some(walls) = word("walls") {
            let outward = walls == "outward";
            if (t.value < 0.0) != outward {
                let v = -t.value;
                t.set_value(v);
            }
            return Some(Ok(()));
        }
        return args
            .get("hollow")
            .map(|_| Err(crate::command_bar::NOT_BUILT.into()));
    }
    // a draft's type: a neutral plane's alone is built
    if t.kind == ToolKind::Op(OpKind::Draft) {
        return word("type").map(|ty| match ty {
            "neutral_plane" => Ok(()),
            _ => Err(crate::command_bar::NOT_BUILT.into()),
        });
    }
    if t.kind != ToolKind::Fillet {
        return None;
    }
    if let Some(ty) = word("type") {
        return Some(match ty {
            "fillet" | "chamfer" => {
                if (t.value < 0.0) != (ty == "chamfer") {
                    t.flip();
                }
                Ok(())
            }
            _ => Err(crate::command_bar::NOT_BUILT.into()),
        });
    }
    if let Some(ty) = word("chamfer_type") {
        return Some(match ty {
            "equal" => Ok(()),
            _ => Err(crate::command_bar::NOT_BUILT.into()),
        });
    }
    if args.get("multiple_radii").is_some() {
        return Some(Err(crate::command_bar::NOT_BUILT.into()));
    }
    None
}

/// An option changed in the tool's fields: its contract follows (the
/// inputs it took away drop their picks), its fields follow its inputs
/// and it builds again.
fn follow(t: &mut FeatureTool) {
    let o = options_of(t);
    if let Some(on) = t.contract.as_mut() {
        on.follow(&o);
    }
    sync(t);
    t.error = None;
    t.rebuild();
}

/// The way param `id` goes: its sign (an extrude's distance is negative
/// the other way).
pub fn sign_of(t: &FeatureTool, id: &str) -> f64 {
    match id {
        "distance" | "offset" if t.value < 0.0 => -1.0,
        _ => 1.0,
    }
}

/// What param `id`'s gizmo's chip says, but the main one's (the value
/// typed into it): Direction 2's distance or its end.
pub fn label_of(t: &FeatureTool, id: &str) -> String {
    let p = t.op.as_ref().and_then(Op::pattern);
    match (id, p) {
        ("start_tension" | "end_tension", _) => {
            Shown::new(format!("{:.2}", t.tension[tension_end(id)])).to_string()
        }
        ("second" | "second_offset", _) => {
            crate::feature_extrude::second_label(t).unwrap_or_default()
        }
        ("spacing2", Some(p)) => t
            .units
            .show(p.spacing2.abs(), cad_core::units::Quantity::Length)
            .to_string(),
        ("angle", Some(p)) => t
            .units
            .show(p.angle, cad_core::units::Quantity::Angle)
            .to_string(),
        _ => String::new(),
    }
}

/// A param dragged is a value again, bound to no variable.
pub fn unbind(t: &mut FeatureTool, id: &str) {
    let pattern = t.op.as_ref().and_then(Op::pattern).is_some();
    let path = match id {
        "second" | "second_offset" if t.kind == ToolKind::Extrude => id,
        "spacing2" if pattern => "spacing2",
        "angle" if pattern => "angle",
        // a circular pattern's count, its main value
        "count" if pattern => match t.value_path() {
            Some(path) => path,
            None => return,
        },
        _ => return,
    };
    t.expressions.remove(path);
}

/// Param `id`'s gizmo dragged to `v` along its way: what the tool makes
/// of it (Direction 2's end made Blind where its dot goes; its offset
/// following it).
pub fn dragged(t: &mut FeatureTool, id: &str, v: f64) {
    if let "second" | "second_offset" = id {
        crate::feature_extrude::drag_second(t, v);
        return;
    }
    if let "start_tension" | "end_tension" = id {
        let reach = pull_reach(t, id);
        if reach > 1e-9 {
            set_tension(t, id, v / reach);
        }
        return;
    }
    let Some(p) = t.op.as_mut().and_then(Op::pattern_mut) else {
        return;
    };
    match id {
        // Direction 2's spacing, signed the way it goes
        "spacing2" if v.abs() > 1e-6 && (p.spacing2 - v).abs() > 1e-9 => {
            p.spacing2 = v;
            t.rebuild();
        }
        "angle" => {
            let v = v.clamp(1.0, 360.0);
            if (p.angle - v).abs() > 1e-9 {
                p.angle = v;
                t.rebuild();
            }
        }
        // the count that puts the copy it moves where its dot is
        "count" => {
            let n = crate::feature_patterns::count_at(p, v);
            t.set_value(n);
        }
        _ => {}
    }
}

/// Where param `id`'s value is among the tool's fields
/// (`feature_ops::fields`), for its field's row: an extrude's thickness,
/// drafts and Direction 2's distance or offset; a loft's thickness its
/// only one.
pub fn field_of(t: &FeatureTool, id: &str) -> Option<usize> {
    // a line's two points, Move/Copy's and Scale's (Freestyle's)
    if matches!(t.kind, ToolKind::Op(OpKind::MoveBodies | OpKind::Scale))
        && crate::feature_move::LINE_FIELDS
            .iter()
            .any(|(_, i, _)| *i == id)
    {
        return by_path(t, id);
    }
    match t.kind {
        ToolKind::Extrude => crate::feature_extrude::field_index(
            t,
            match id {
                "second_offset" => "second",
                other => other,
            },
        ),
        // a Base Flange's, by place
        ToolKind::Op(OpKind::BaseFlange) => match id {
            "sheet_thickness" => Some(0),
            "radius" => Some(1),
            "k" => Some(2),
            "depth" => Some(3),
            _ => None,
        },
        // a corner relief's one value
        ToolKind::Op(OpKind::CornerRelief) => (id == "relief_size").then_some(0),
        ToolKind::Op(OpKind::BendNotch) => (id == "notch_depth").then_some(0),
        ToolKind::Op(OpKind::ClosedCorner) => (id == "gap").then_some(0),
        ToolKind::Op(OpKind::SketchedBend) => match id {
            "angle" => Some(0),
            "radius" => Some(1),
            _ => None,
        },
        ToolKind::Op(OpKind::Jog) => match id {
            "jog_offset" => Some(0),
            "angle" => Some(1),
            "radius" => Some(2),
            _ => None,
        },
        // Velar's Relax distance, its value
        ToolKind::Velar => (id == "relax_within").then_some(0),
        // a Hem's, by place
        ToolKind::Op(OpKind::Hem) => match id {
            "length" => Some(0),
            "hem_gap" => Some(1),
            "hem_radius" => Some(2),
            "hem_angle" => Some(3),
            "start_offset" => Some(4),
            "end_offset" => Some(5),
            _ => None,
        },
        // an Edge Flange's, by place
        ToolKind::Op(OpKind::EdgeFlange) => match id {
            "length" => Some(0),
            "angle" => Some(1),
            "radius" => Some(2),
            "start_offset" => Some(3),
            "end_offset" => Some(4),
            "relief_width" => Some(5),
            "relief_depth" => Some(6),
            "gap" => Some(7),
            _ => None,
        },
        // a pattern's, by place (its counts and spacings say alike)
        ToolKind::Op(OpKind::LinearPattern) => match id {
            "count" => Some(1),
            "spacing2" => Some(2),
            "count2" => Some(3),
            _ => None,
        },
        ToolKind::Op(OpKind::CircularPattern) => (id == "angle").then_some(1),
        // a move's: its way's first is the tool's own value
        ToolKind::Op(OpKind::MoveBodies) => by_path(t, id),
        // a scale's one factor (its row was missing)
        ToolKind::Op(OpKind::Scale) if id == "factor" => by_path(t, id),
        // a revolve's Direction 2, after its angle
        ToolKind::Op(OpKind::Revolve) if id == "second" => by_path(t, id),
        // a draft's angle is the panel's main value row, as it was while
        // fields were found by label ("Draft angle" is not its id)
        ToolKind::Op(OpKind::Draft) => None,
        // by its param's id; else by its label, which is the id in
        // English alone
        _ => by_path(t, id).or_else(|| {
            crate::feature_ops::fields(t)
                .iter()
                .position(|f| f.label.eq_ignore_ascii_case(id))
        }),
    }
}

/// The field whose value goes to param `id` (`Field::path`).
fn by_path(t: &FeatureTool, id: &str) -> Option<usize> {
    crate::feature_ops::fields(t)
        .iter()
        .position(|f| f.path == Some(id))
}

/// The main value said as words where it has no number (an extrude's
/// end with no distance of its own: Through All, Up to Next), in its
/// field and on its gizmo's chip.
pub fn named_value(t: &FeatureTool) -> Option<&'static str> {
    let on = t.contract.as_ref()?;
    if t.kind != ToolKind::Extrude {
        return None;
    }
    let o = options_of(t);
    let end = on.tool.chosen(&o, "end")?;
    let opt = on.tool.options.iter().find(|x| x.id == "end")?;
    let cad_tools::OptKind::OneOf { choices, .. } = &opt.kind else {
        return None;
    };
    crate::feature_extrude::named_value(t)?;
    choices.iter().find(|c| c.id == end).map(|c| c.label.text())
}

/// A contact as its choice's id says it, and back.
fn contact(word: Option<&str>) -> crate::tool_words::Contact {
    use crate::tool_words::Contact;
    match word {
        Some("tangent") => Contact::Tangent,
        Some("curvature") => Contact::Curvature,
        _ => Contact::Contact,
    }
}

fn contact_word(c: crate::tool_words::Contact) -> &'static str {
    use crate::tool_words::Contact;
    match c {
        Contact::Contact => "contact",
        Contact::Tangent => "tangent",
        Contact::Curvature => "curvature",
    }
}

/// Param `id`, a tension, set to `v`, held to its range: a button of its row
/// or its handle dragged. The same value builds nothing again.
fn set_tension(t: &mut FeatureTool, id: &str, v: f64) {
    let Some(p) = t
        .contract
        .as_ref()
        .and_then(|on| on.tool.params.iter().find(|p| p.id == id))
    else {
        return;
    };
    // as its two figures read, clear of what the drag's rounding leaves
    let v = (p.held(v) * 1e6).round() / 1e6;
    let at = tension_end(id);
    if !v.is_finite() || (t.tension[at] - v).abs() < 1e-9 {
        return;
    }
    t.tension[at] = v;
    if let Some(Op::Bridging(b)) = t.op.as_mut() {
        b.ends[at].tension = v;
    }
    t.error = None;
    t.rebuild();
}

/// An option of the tool's that is its picks' own choices
/// (`feature.option`'s `{"contact"}` for a fill: every edge's contact at
/// once, Meets the surfaces; with `"edge": i`, that edge's alone, as
/// `feature.pick_option` sets it): set on its contract's picks, `true`
/// when it was one.
pub fn set_option(t: &mut FeatureTool, args: &serde_json::Value) -> bool {
    // how far a surface runs on from its ends: a button's
    // word, or any number
    for key in ["start_tension", "end_tension"] {
        if let Some(v) = args.get(key)
            && let Some(v) = v
                .as_f64()
                .or_else(|| v.as_str().and_then(|w| w.parse().ok()))
        {
            set_tension(t, key, v);
            return true;
        }
    }
    // a Base Flange's way for its thickness, and its depth both ways
    if let Some(Op::BaseFlange(b)) = t.op.as_mut() {
        use crate::tool_words::SheetSide;
        let side = args
            .get("sheet_side")
            .and_then(serde_json::Value::as_str)
            .map(|w| match w {
                "two" => SheetSide::Two,
                "mid" => SheetSide::Mid,
                _ => SheetSide::One,
            });
        let both = args.get("mid_depth").and_then(serde_json::Value::as_bool);
        if side.is_some() || both.is_some() {
            if let Some(side) = side {
                b.side = side;
            }
            if let Some(both) = both {
                b.mid_depth = both;
            }
            t.error = None;
            t.rebuild();
            return true;
        }
    }
    // how a corner is taken off, what a relief cuts
    if let Some(Op::BreakCorner(b)) = t.op.as_mut()
        && let Some(w) = args.get("corner_kind").and_then(serde_json::Value::as_str)
    {
        use crate::tool_words::CornerKind;
        b.kind = match w {
            "round" => CornerKind::Round,
            "notch" => CornerKind::Notch,
            _ => CornerKind::Chamfer,
        };
        t.error = None;
        t.rebuild();
        return true;
    }
    if let Some(Op::SketchedBend(b) | Op::Jog(b)) = t.op.as_mut() {
        let on = |k: &str| args.get(k).and_then(serde_json::Value::as_bool);
        let mut changed = false;
        if let Some(w) = args
            .get("line_position")
            .and_then(serde_json::Value::as_str)
        {
            b.position = line_position(Some(w));
            changed = true;
        }
        if let Some(on) = on("flip") {
            b.flip = on;
            changed = true;
        }
        if let Some(on) = on("other_side") {
            b.other_side = on;
            changed = true;
        }
        if changed {
            t.error = None;
            t.rebuild();
            return true;
        }
    }
    if let Some(Op::ClosedCorner(c)) = t.op.as_mut()
        && let Some(w) = args.get("corner_meet").and_then(serde_json::Value::as_str)
    {
        c.meet = corner_meet(Some(w));
        t.error = None;
        t.rebuild();
        return true;
    }
    if let Some(Op::BendNotch(n)) = t.op.as_mut()
        && let Some(on) = args.get("all_bends").and_then(serde_json::Value::as_bool)
    {
        n.all = on;
        t.error = None;
        t.rebuild();
        return true;
    }
    if let Some(Op::BendNotch(n)) = t.op.as_mut()
        && let Some(w) = args.get("notch_shape").and_then(serde_json::Value::as_str)
    {
        use crate::tool_words::NotchShape;
        n.shape = match w {
            "square" => NotchShape::Square,
            "round" => NotchShape::Round,
            _ => NotchShape::V,
        };
        t.error = None;
        t.rebuild();
        return true;
    }
    if let Some(Op::CornerRelief(c)) = t.op.as_mut()
        && let Some(w) = args.get("relief_shape").and_then(serde_json::Value::as_str)
    {
        use crate::tool_words::ReliefShape;
        c.shape = match w {
            "square" => ReliefShape::Square,
            "obround" => ReliefShape::Obround,
            _ => ReliefShape::Circular,
        };
        t.error = None;
        t.rebuild();
        return true;
    }
    // a Hem's choices
    if let Some(Op::Hem(h)) = t.op.as_mut() {
        use crate::tool_words::{HemKind, ReliefKind};
        let word = |k: &str| args.get(k).and_then(serde_json::Value::as_str);
        let mut changed = false;
        if let Some(w) = word("hem_kind") {
            h.kind = match w {
                "open" => HemKind::Open,
                "teardrop" => HemKind::Teardrop,
                "rolled" => HemKind::Rolled,
                _ => HemKind::Closed,
            };
            changed = true;
        }
        if let Some(w) = word("hem_position") {
            h.outside = w == "outside";
            changed = true;
        }
        if let Some(w) = word("relief") {
            h.relief = match w {
                "obround" => ReliefKind::Obround,
                "tear" => ReliefKind::Tear,
                _ => ReliefKind::Rectangular,
            };
            changed = true;
        }
        if let Some(on) = args.get("flip").and_then(serde_json::Value::as_bool) {
            h.flip = on;
            changed = true;
        }
        if changed {
            t.error = None;
            t.rebuild();
            return true;
        }
    }
    // an Edge Flange's choices
    if let Some(Op::EdgeFlange(e)) = t.op.as_mut() {
        use crate::tool_words::{FlangeFrom, FlangePosition, ReliefKind};
        let word = |k: &str| args.get(k).and_then(serde_json::Value::as_str);
        let mut changed = false;
        if let Some(w) = word("flange_from") {
            e.from = match w {
                "inner" => FlangeFrom::InnerSharp,
                "tangent" => FlangeFrom::Tangent,
                _ => FlangeFrom::OuterSharp,
            };
            changed = true;
        }
        if let Some(w) = word("flange_position") {
            e.position = match w {
                "outside" => FlangePosition::MaterialOutside,
                "bend" => FlangePosition::BendOutside,
                _ => FlangePosition::MaterialInside,
            };
            changed = true;
        }
        if let Some(w) = word("relief") {
            e.relief = match w {
                "obround" => ReliefKind::Obround,
                "tear" => ReliefKind::Tear,
                _ => ReliefKind::Rectangular,
            };
            changed = true;
        }
        if let Some(on) = args.get("flip").and_then(serde_json::Value::as_bool) {
            e.flip = on;
            changed = true;
        }
        if changed {
            t.error = None;
            t.rebuild();
            return true;
        }
    }
    // a knit's Result, a solid or a surface
    if let Some(word) = args.get("knit_result").and_then(serde_json::Value::as_str) {
        t.set_solid(word == "solid");
        return true;
    }
    // Split Surface's Extend curves
    if let Some(Op::Surface(sf)) = t.op.as_mut()
        && sf.kind == OpKind::SplitSurface
        && let Some(on) = args.get("extend").and_then(serde_json::Value::as_bool)
    {
        if sf.extend != on {
            sf.extend = on;
            t.error = None;
            t.rebuild();
        }
        return true;
    }
    // Thicken's Add or Cut, and Merge result: added,
    // merged or a new body
    if let Some(Op::Surface(sf)) = t.op.as_mut()
        && sf.kind == OpKind::Thicken
    {
        use crate::tool_words::ThickenResult;
        let result = match (
            args.get("thicken_op").and_then(serde_json::Value::as_str),
            args.get("thicken_merge")
                .and_then(serde_json::Value::as_bool),
        ) {
            (Some("cut"), _) => Some(ThickenResult::Cut),
            (Some(_), _) if sf.result == ThickenResult::Cut => Some(ThickenResult::Add),
            (Some(_), _) => None,
            (None, Some(true)) => Some(ThickenResult::Add),
            (None, Some(false)) => Some(ThickenResult::NewBody),
            (None, None) => return false,
        };
        if let Some(result) = result
            && sf.result != result
        {
            sf.result = result;
            t.error = None;
            t.rebuild();
        }
        return true;
    }
    // a Cut's mode: the pieces named the other mode's (its tool goes with
    // Standard, `OnContract::follow`)
    if let Some(Op::Cut(c)) = t.op.as_mut()
        && let Some(word) = args.get("mode").and_then(serde_json::Value::as_str)
    {
        use crate::tool_words::CutMode;
        let mode = if word == "mutual" {
            CutMode::Mutual
        } else {
            CutMode::Standard
        };
        if crate::feature_cut::set_mode(c, mode)
            && let Some(on) = t.contract.as_mut()
        {
            on.inputs.clear("pieces");
            on.lost.clear();
            if on.selected.as_ref().is_some_and(|(i, _)| *i == "pieces") {
                on.selected = None;
            }
        }
        let o = options_of(t);
        if let Some(on) = t.contract.as_mut() {
            on.follow(&o);
        }
        sync(t);
        t.rebuild();
        return true;
    }
    // Velar's Relax
    if t.kind == ToolKind::Velar
        && let Some(on) = args.get("relax").and_then(serde_json::Value::as_bool)
    {
        if t.relax != on {
            t.relax = on;
            // its distance, the contract's until one is typed
            if on && t.value <= 0.0 {
                t.value = cad_tools::VELAR
                    .params
                    .iter()
                    .find(|p| p.id == "relax_within")
                    .map_or(0.5, |p| p.default);
            }
            t.error = None;
            t.rebuild();
        }
        return true;
    }
    let Some(word) = args.get("contact").and_then(serde_json::Value::as_str) else {
        return false;
    };
    if !t.kind.fills() {
        return false;
    }
    let o = options_of(t);
    let Some(on) = t.contract.as_mut() else {
        return false;
    };
    match args.get("edge").and_then(serde_json::Value::as_u64) {
        Some(k) => {
            on.set_each(&o, "edges", k as usize, word);
        }
        None => {
            let n = on.inputs.of("edges").len();
            on.each.retain(|(i, _, _)| *i != "edges");
            for k in 0..n {
                on.set_each(&o, "edges", k, word);
            }
        }
    }
    sync(t);
    t.rebuild();
    true
}

/// What a section of its panel says under its controls: a knit's result
/// closing a volume or not (`note`: `Some(true)` as it should be,
/// `Some(false)` a warning); a tapped hole's thread, which is not
/// modelled, and the K a Base Flange still wants (`None`: said, muted).
pub fn section_note(t: &FeatureTool, section: &str) -> Option<(Option<bool>, String)> {
    if section.ends_with(".result") {
        return note(t).map(|(ok, text)| (Some(ok), text));
    }
    if section == "base_flange.sheet" {
        // OK pressed without it, the panel says the same over its boxes
        return t
            .wants_value()
            .filter(|_| t.error.is_none())
            .map(|what| (None, what.text().to_owned()));
    }
    let h = t.op.as_ref().and_then(Op::hole)?;
    if section != "hole.spec" || h.hole != crate::tool_words::HoleType::Tapped {
        return None;
    }
    let pitch = match h.size.as_str() {
        "M2" => "0.4",
        "M2.5" => "0.45",
        "M3" => "0.5",
        "M4" => "0.7",
        "M5" => "0.8",
        "M6" => "1.0",
        "M8" => "1.25",
        "M10" => "1.5",
        "M12" => "1.75",
        "M16" => "2.0",
        "M20" => "2.5",
        "M24" => "3.0",
        _ => "",
    };
    Some((
        None,
        words::size_x_pitch_thread_cosmetic_not(&pitch, &h.size).to_string(),
    ))
}

/// What its last build says of what it made, beside its result: a
/// knit closing a volume or open where red. `true` with it
/// when it is as it should be. In its Result section and the status bar.
pub fn note(t: &FeatureTool) -> Option<(bool, String)> {
    // curves open, or in no one plane, make a surface whatever Result says:
    // the Solid choice says why it cannot
    let sweeps = matches!(
        t.kind,
        ToolKind::Extrude | ToolKind::Op(OpKind::Revolve | OpKind::Sweep)
    );
    if sweeps && t.made_surface && !t.surface && t.thin.is_none() && t.error.is_none() {
        return Some((false, words::OPEN_OR_IN_NO_ONE_PLANE.text().to_owned()));
    }
    if !matches!(t.target, Target::Bodies(_)) {
        return None;
    }
    // nothing built: no edges to say are open, its error says why
    if t.error.is_some() {
        return None;
    }
    let open = t.placed.len();
    t.knit_closed().map(|closed| match closed {
        true if t.solid => (true, words::CLOSES_A_VOLUME_A_SOLID.text().to_owned()),
        true => (
            true,
            words::CLOSES_A_VOLUME_SOLID_MAKES_IT.text().to_owned(),
        ),
        false => (false, words::open_open_edge_else_not_met(open).to_string()),
    })
}

/// An option its build does not read now, by what its picks are, not
/// its options: a boundary's fill, but for a patch of two to four curves
/// meeting by contact. Its control is not shown.
pub fn hides(t: &FeatureTool, option: &str) -> bool {
    // a hem shows the sizes its kind has
    if let Some(Op::Hem(h)) = &t.op {
        use crate::tool_words::HemKind;
        return match option {
            "length" => h.kind == HemKind::Rolled,
            "hem_gap" => h.kind != HemKind::Open,
            "hem_radius" => h.kind == HemKind::Open,
            "hem_angle" => matches!(h.kind, HemKind::Closed | HemKind::Open),
            _ => false,
        };
    }
    // a plate's outline sets its size: it has no depth to type
    if let Some(Op::BaseFlange(b)) = &t.op
        && b.closed
        && matches!(option, "depth" | "mid_depth")
    {
        return true;
    }
    // an extrude's end with no distance of its own (Through All, Up to
    // Next, one picked) has no Distance row: its End condition says it,
    // the value keeping only the way it goes
    if t.kind == ToolKind::Extrude && option == "distance" {
        return crate::feature_extrude::named_value(t).is_some();
    }
    match (&t.target, option) {
        (Target::Directions(d), "fill") => !d.takes_fill(),
        _ => false,
    }
}

/// What a loft waits for where a profile of it is all gone, its sketch having
/// lost its regions or the part before it a face or an edge: through the others
/// it is another shape, so it is built without one only once its row is taken
/// out.
pub fn profile_gone(t: &FeatureTool) -> Option<cad_words::Msg> {
    let on = t.contract.as_ref().filter(|_| t.kind == ToolKind::Loft)?;
    let gone: Vec<&Pick> = on.profiles_gone("profiles").collect();
    Some(match gone.len() {
        0 => return None,
        _ if gone.iter().any(|p| p.element == Element::Region) => {
            words::CHANGE_A_DIMENSION_TO_BRING_THE
        }
        1 => words::CLICK_ANOTHER_PROFILE_TO_REPLACE_THE,
        _ => words::CLICK_OTHER_PROFILES_TO_REPLACE_THE,
    })
}

/// Why a tool on its contract still waits when every input has its
/// count: an extrude's sketch of several regions none picked; a
/// boundary's one direction of a single curve (it needs two, or a curve
/// across). `None` when it does not.
pub fn waits(t: &FeatureTool) -> Option<cad_words::Msg> {
    use crate::feature_edit::{plane_fits, plane_kinds, plane_needs};
    match &t.target {
        _ if profile_gone(t).is_some() => profile_gone(t),
        Target::Directions(d) if t.kind == ToolKind::Boundary && !d.ready() => {
            Some(words::CLICK_ANOTHER_CURVE_OR_TAB_FOR)
        }
        // a plane's references that place it by no method yet, or a method
        // chosen that none of them serves: what its method takes
        Target::Plane(refs)
            if (!refs.is_empty() || t.plane_chosen)
                && !plane_fits(t.plane_method, &plane_kinds(refs, &t.plane_known)) =>
        {
            Some(plane_needs(t.plane_method))
        }
        // each tool its own verb: a revolve's said "to extrude"
        _ if t.waiting_for_regions() => Some(match t.kind {
            ToolKind::Op(OpKind::Revolve) => words::CLICK_THE_REGIONS_TO_REVOLVE,
            ToolKind::Op(OpKind::Sweep) => words::CLICK_THE_REGIONS_TO_SWEEP,
            _ => words::CLICK_THE_REGIONS_TO_EXTRUDE,
        }),
        // its box takes any place, but holes go at one sketch's points or
        // on one face: more than that has nothing to build, and says why
        _ if t.kind == ToolKind::Op(OpKind::Hole)
            && t.contract
                .as_ref()
                .is_some_and(|on| !on.inputs.of("positions").is_empty())
            && matches!(
                t.op.as_ref().and_then(crate::feature_ops::Op::hole),
                Some(h) if matches!(h.at, crate::feature_ops::HoleAt::Nowhere)
            ) =>
        {
            Some(words::HOLES_GO_AT_ONE_SKETCHS_POINTS)
        }
        _ => None,
    }
}

/// What an empty box asks for when the tool knows better than its contract:
/// a plane's references once its method is chosen ("Three vertices"), where
/// a method changed on an edit kept none of them.
pub fn prompt_of(t: &FeatureTool, input: &str) -> Option<cad_words::Msg> {
    (t.kind == ToolKind::Plane && input == "refs" && t.plane_chosen && t.plane_refs().is_empty())
        .then(|| crate::feature_edit::plane_needs(t.plane_method))
}

/// A plane's references that method `m` can use, in the order picked, the
/// rest taken out of its box: a plane offset from a face keeps the face when
/// it is turned at an angle, and waits for the edge (`plane_could_fit`).
fn keep_plane_refs_for(t: &mut FeatureTool, m: PlaneMethod) {
    let Some(on) = t.contract.as_mut() else {
        return;
    };
    let mut kinds = vec![];
    let mut kept = vec![];
    for p in on.inputs.of("refs") {
        let k = t
            .plane_known
            .get(&wire(&p.at))
            .copied()
            .unwrap_or_else(|| plane_ref(p));
        kinds.push(k);
        if crate::feature_edit::plane_could_fit(m, &kinds) {
            kept.push(p.clone());
        } else {
            kinds.pop();
        }
    }
    if kept.len() == on.inputs.of("refs").len() {
        return;
    }
    let refs = kept.iter().map(|p| wire(&p.at)).collect();
    on.inputs.set("refs", kept);
    t.target = Target::Plane(refs);
}

/// Whether its main value is an angle (a plane's at an angle): shown in
/// degrees.
pub fn main_is_angle(t: &FeatureTool) -> bool {
    let Some(on) = &t.contract else {
        return false;
    };
    let o = options_of(t);
    on.tool
        .params_now(&o)
        .find(|p| p.main)
        .is_some_and(|p| p.kind == cad_tools::ParamKind::Angle)
}

/// Whether its main value shows its sign: a plane's offset, the other
/// side below none (a fillet's below none is a chamfer's, an extrude's
/// the other way, said otherwise).
pub fn signed(t: &FeatureTool) -> bool {
    t.kind == ToolKind::Plane
}

/// A plane's method as its contract's choice says it.
fn plane_word(m: PlaneMethod) -> String {
    serde_json::to_value(m)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// A plane's method from its contract's choice.
fn plane_method_of(word: &str) -> Option<PlaneMethod> {
    serde_json::from_value(serde_json::Value::String(word.to_owned())).ok()
}

/// What a plane's reference is, by what was picked: a reference axis is
/// a line, a sketch's curve that is no line a curve, and so an edge or a 3D
/// sketch's curve known not to be straight (a joined one);
/// what the part no longer has (an edit's), by its name.
fn plane_ref(p: &Pick) -> PlaneRef {
    match p.element {
        Element::Plane => PlaneRef::Plane,
        Element::Edge(Some(cad_tools::EdgeKind::Circular | cad_tools::EdgeKind::Other)) => {
            PlaneRef::Curve
        }
        Element::Axis | Element::Edge(_) => PlaneRef::Edge,
        Element::Vertex | Element::Point | Element::SketchPoint { .. } => PlaneRef::Point,
        Element::Curve {
            straight: Some(false),
            ..
        } => PlaneRef::Curve,
        Element::Curve { .. } => PlaneRef::Edge,
        _ => crate::feature_edit::plane_kind(&wire(&p.at)),
    }
}

/// The radius a plane's angle turns its dot at, mm: inside the plane as
/// it is drawn (`FeatureTool::plane_rect`, its size).
fn plane_arm(t: &FeatureTool) -> f64 {
    let r = t.plane_rect;
    0.35 * (r[2] - r[0]).min(r[3] - r[1])
}

/// A plane at an angle as it stands at 0°: its origin on the edge it
/// turns on, that edge (x), the way it goes from it in its base plane
/// (y) and that plane's normal, from where its last build put it and
/// the angle that build had (`FeatureTool::plane_built`).
fn plane_hinge(t: &FeatureTool) -> Option<[DVec3; 4]> {
    use crate::gizmos::turn;
    let [o, x, y, n] = t.plane_frame?;
    let built = t.plane_built?;
    let x = x.normalize_or_zero();
    if x == DVec3::ZERO {
        return None;
    }
    Some([
        o,
        x,
        turn(y, DVec3::ZERO, x, -built),
        turn(n, DVec3::ZERO, x, -built),
    ])
}

/// A contract's Orientation as a choice.
fn orientation(on_plane: bool) -> &'static str {
    if on_plane { "plane" } else { "world" }
}

/// A face or an edge moved on its body, as its box shows it.
fn face_or_edge(d: &OpenDocument, r: &ElementRef) -> Pick {
    pick_of(d, r).unwrap_or_else(|| match r.element.as_str() {
        e if e.starts_with("Edge") => Pick::new(Element::Edge(None), r.object.clone(), e),
        e => Pick::new(Element::Face(FaceFacts::UNKNOWN), r.object.clone(), e),
    })
}

/// A plane a move's or a scale's axes go along, as its box shows it: a
/// plane whole, or a flat face.
fn plane_pick(d: &OpenDocument, r: &ElementRef) -> Pick {
    pick_of(d, r).unwrap_or_else(|| match r.element.as_str() {
        "" => Pick::whole(Element::Plane, r.object.clone()),
        e => Pick::new(Element::Face(FaceFacts::UNKNOWN), r.object.clone(), e),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool_model::OnContract;

    /// A hole's place as an edit opens it, on a face the part shown does not
    /// have (the engine names it on its body, as the part before the hole has
    /// it), keeps the point the engine sent. It was dropped: the hole had no
    /// place, showed none, and waited, OK keeping nothing.
    #[test]
    fn a_holes_place_on_a_face_not_shown_keeps_its_point() {
        use cad_core::document::{DocumentState, Part};
        let state = DocumentState {
            part: Some(Part {
                name: "Part".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let d = OpenDocument::new(cad_core::ids::DocId(1), state);
        let call: ToolCall = serde_json::from_value(serde_json::json!({
            "tool": "feature.hole",
            "version": 1,
            "inputs": {"positions": [
                {"object": "Extrude001", "element": "Face12", "at": [1.5, -2.0, 20.0]}
            ]},
        }))
        .expect("a call");
        let tool = &cad_tools::HOLE;
        let inputs = inputs_of_call(&d, tool, &tool.defaults(), &call);
        let [place] = inputs.of("positions") else {
            panic!("one place: {:?}", inputs.of("positions"))
        };
        assert_eq!(place_point(place), Some(DVec3::new(1.5, -2.0, 20.0)));
    }

    /// A Cut on its contract: its fields follow its picks (the tool, the
    /// bodies, the pieces by their points); a build names its pieces
    /// afresh, one no piece holds now lost; a body out takes its pieces'
    /// points; Mutual drops the tool and the pieces, keeping the bodies.
    #[test]
    fn a_cut_follows_its_picks_and_its_builds() {
        use crate::feature_cut::Cut;
        use crate::tool_words::CutMode;
        use cad_protocol::methods::feature::CutPiece;
        let mut t = FeatureTool::start_op(
            OpKind::Cut,
            "Part".into(),
            Target::Op,
            0.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        t.op = Some(Op::Cut(Cut::new()));
        let o = options_of(&t);
        let mut on = OnContract::new(&cad_tools::CUT, &o);
        assert_eq!(on.active, Some("tool"));
        on.inputs
            .put("tool", Pick::whole(Element::Sketch, "Sketch"));
        on.inputs.put("bodies", Pick::whole(Element::Body, "Pad"));
        on.inputs.put("bodies", Pick::whole(Element::Body, "Rib"));
        let piece = |name: &str, x: f64| {
            Pick::new(Element::Face(FaceFacts::UNKNOWN), name, PIECE.english())
                .on(name)
                .at_point([x, 0.0, 0.0])
        };
        on.inputs.put("pieces", piece("Piece001", 5.0));
        on.inputs.put("pieces", piece("Piece003", 9.0));
        t.contract = Some(on);
        sync(&mut t);
        let cut = |t: &FeatureTool| t.op.as_ref().and_then(Op::cut).cloned().expect("a Cut");
        let c = cut(&t);
        assert_eq!(c.tool.map(|r| r.object), Some("Sketch".into()));
        assert_eq!(c.bodies, vec![ObjectName::from("Pad"), "Rib".into()]);
        assert_eq!(c.delete, vec![[5.0, 0.0, 0.0], [9.0, 0.0, 0.0]]);
        // the kernel's answer: the first piece named afresh, the second
        // point on no piece now
        if let Some(Op::Cut(c)) = t.op.as_mut() {
            crate::feature_cut::built(
                c,
                true,
                vec![],
                &[
                    CutPiece {
                        object: Some("Piece007".into()),
                        body: Some("Pad".into()),
                        points: vec![[5.0, 0.0, 0.0]],
                    },
                    CutPiece {
                        points: vec![[9.0, 0.0, 0.0]],
                        ..Default::default()
                    },
                ],
            );
        }
        built_op(&mut t);
        let on = t.contract.as_ref().expect("on its contract");
        let names: Vec<String> = on
            .inputs
            .of("pieces")
            .iter()
            .map(|p| p.at.object.to_string())
            .collect();
        assert_eq!(names[0], "Piece007");
        let lost = &on.inputs.of("pieces")[1];
        assert!(on.lost_of(&lost.at).is_some(), "no piece holds it now");
        // Pad out: its piece's point goes with it, the lost one stays
        let mut on = on.clone();
        assert!(on.remove("bodies", 0));
        t.contract = Some(on);
        sync(&mut t);
        assert_eq!(cut(&t).delete, vec![[9.0, 0.0, 0.0]]);
        // Mutual: no tool, no pieces, the body kept
        assert!(set_option(&mut t, &serde_json::json!({ "mode": "mutual" })));
        let c = cut(&t);
        assert_eq!(c.mode, CutMode::Mutual);
        assert_eq!((c.tool, c.delete.len()), (None, 0));
        assert_eq!(c.bodies, vec![ObjectName::from("Rib")]);
        assert!(t.waiting(), "mutual: two bodies");
    }

    /// Holes go at one sketch's points or on one face, while the box takes
    /// any place: two sketches, selected first or clicked in, wait and say
    /// why. `spec` had nothing for them and stopped the app.
    #[test]
    fn a_hole_on_two_sketches_waits_and_says_why() {
        let mut t = FeatureTool::start_op(
            OpKind::Hole,
            "Body".into(),
            Target::Op,
            10.0,
            DVec3::ZERO,
            -DVec3::Z,
        );
        let o = options_of(&t);
        let mut on = OnContract::new(&cad_tools::HOLE, &o);
        on.inputs
            .put("positions", Pick::new(Element::Sketch, "Sketch1", ""));
        on.inputs
            .put("positions", Pick::new(Element::Sketch, "Sketch2", ""));
        t.contract = Some(on);
        sync(&mut t);
        assert!(t.waiting());
        assert!(
            t.waiting_for()
                .map(|m| m.english())
                .is_some_and(|w| w.contains("one sketch"))
        );
        t.rebuild();
        let builds = |r: &crate::feature_edit::Request| {
            matches!(r, crate::feature_edit::Request::Call { .. })
        };
        assert!(!t.take_requests().iter().any(builds), "nothing to build");
        // the other taken out, one sketch's points build
        let on = t.contract.as_mut().unwrap();
        let first = on.inputs.of("positions")[0].clone();
        on.inputs.set("positions", vec![first]);
        sync(&mut t);
        assert!(!t.waiting());
        t.rebuild();
        assert!(t.take_requests().iter().any(builds));
    }

    /// A box filled before the tool's target has followed it (the selection
    /// it started on) builds nothing yet: `spec` has no target to read, and
    /// a panic there stops the app. Extruded Cut on a selected flat face or
    /// sketch did, asking for its build as it started.
    #[test]
    fn a_filled_box_with_no_target_yet_builds_nothing() {
        let mut t = FeatureTool::start(
            ToolKind::Extrude,
            "Body".into(),
            Target::Pending,
            10.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        let o = options_of(&t);
        let mut on = OnContract::new(&cad_tools::EXTRUDE, &o);
        on.inputs.put(
            "profile",
            Pick::new(
                Element::Face(cad_tools::FaceFacts::kind(cad_tools::FaceKind::Flat)),
                "Body",
                "Face1",
            )
            .on("Body"),
        );
        t.contract = Some(on);
        assert!(t.waiting(), "no target yet");
        t.force(Operation::Cut);
        assert!(t.take_requests().is_empty(), "nothing to build from");
        // what the app does next (`contract_edited`)
        sync(&mut t);
        assert!(matches!(t.target, Target::Face(_)));
        assert!(!t.waiting());
        t.rebuild();
        assert!(matches!(
            t.take_requests().as_slice(),
            [
                crate::feature_edit::Request::Begin { .. },
                crate::feature_edit::Request::Call { feature: None, .. }
            ]
        ));
    }

    /// An edited extrude's region its sketch lost is a row of its box,
    /// lost with why, never sent: its fields keep it apart (`lost`) from
    /// the regions built.
    #[test]
    fn a_lost_region_is_listed_and_never_sent() {
        let mut t = FeatureTool::start(
            ToolKind::Extrude,
            "Body".into(),
            Target::Pending,
            10.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        let o = options_of(&t);
        let mut on = OnContract::new(&cad_tools::EXTRUDE, &o);
        let kept = Pick::new(Element::Region, "Sketch", "Region1")
            .on("Sketch")
            .inside([1.0, 1.0]);
        let gone = Pick::new(Element::Region, "Sketch", "LostRegion1")
            .on("Sketch")
            .inside([9.0, 9.0]);
        on.lost.push((
            gone.at.clone(),
            crate::picks::lost_because(cad_words::Text::verbatim("No longer in the sketch")),
        ));
        on.inputs.put("profile", kept);
        on.inputs.put("profile", gone.clone());
        t.contract = Some(on);
        sync(&mut t);
        assert_eq!(t.target, Target::Sketch("Sketch".into(), vec![[1.0, 1.0]]));
        assert_eq!(t.lost, vec![[9.0, 9.0]]);
        let on = t.contract.as_ref().expect("on its contract");
        assert!(matches!(
            on.lost_of(&gone.at),
            Some(crate::picks::Verdict::Lost { .. })
        ));
        // its × takes it out: nothing lost is left to list
        let mut on = on.clone();
        assert!(on.remove("profile", 1));
        t.contract = Some(on);
        sync(&mut t);
        assert!(t.lost.is_empty());
    }

    /// Plane on its contract: what its
    /// box holds says how it goes until the panel chooses (every method
    /// offered, what it takes asked for); offset, the arrow on the plane it
    /// is offset from; at an angle, once a build has placed it, the Angle
    /// gizmo turning its far side about the edge, the plane built again
    /// as it is dragged.
    #[test]
    fn a_plane_on_its_contract_follows_its_references_and_drags_its_gizmos() {
        use crate::feature_edit::Request;
        use crate::gizmos::turn;
        let mut t = FeatureTool::start_plane("Part".into());
        let o = options_of(&t);
        t.contract = Some(OnContract::new(&cad_tools::REF_PLANE, &o));
        assert!(t.waiting());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select planes, faces, edges or vertices as references")
        );
        let takes = t.view_takes();
        assert!(
            takes.looks_for(cad_tools::Kind::Plane)
                && takes.looks_for(cad_tools::Kind::Face)
                && takes.looks_for(cad_tools::Kind::Edge)
                && takes.looks_for(cad_tools::Kind::Vertex)
                && takes.looks_for(cad_tools::Kind::Curve)
        );
        let places = |t: &FeatureTool, m: PlaneMethod| {
            crate::feature_edit::plane_fits(
                m,
                &crate::feature_edit::plane_kinds(t.plane_refs(), &t.plane_known),
            )
        };
        assert!(!places(&t, PlaneMethod::Offset), "nothing picked places it");
        let pick = |t: &mut FeatureTool, p: Pick| {
            let o = options_of(t);
            let before = t.target.clone();
            t.contract.as_mut().unwrap().toggle(&o, "refs", p);
            sync(t);
            place(
                t,
                Placing {
                    profile: None,
                    busy: false,
                    closes: false,
                    axis: None,
                    centreline: None,
                    target: before,
                    turns_about: None,
                    curves: None,
                    normal: None,
                },
            );
        };
        // the Top Plane: offset, the arrow on it along its normal
        let top = Pick::whole(Element::Plane, "XY_Plane").in_plane([0.0; 3], [0.0, 0.0, 1.0]);
        pick(&mut t, top.clone());
        assert_eq!(t.plane_method, PlaneMethod::Offset);
        assert!(!t.waiting());
        let arrow = crate::gizmos::of(&t);
        assert!(
            matches!(arrow.as_slice(), [g] if g.main && g.handle == cad_tools::Handle::Arrow
                && g.axis == DVec3::Z && g.at == 20.0),
            "{arrow:?}"
        );
        assert!(places(&t, PlaneMethod::Offset) && !places(&t, PlaneMethod::Angle));
        // an edge in it: at an angle, 30°, no gizmo until a build places it
        pick(&mut t, Pick::new(Element::Edge(None), "Part", "Edge3"));
        assert_eq!((t.plane_method, t.value), (PlaneMethod::Angle, 30.0));
        assert_eq!(
            options_of(&t).get("plane_method"),
            Some(&Value::Choice("angle".into()))
        );
        assert!(crate::gizmos::of(&t).is_empty(), "not placed yet");
        // built at 30° about x: the dot on its far side, turned up
        let y = turn(DVec3::Y, DVec3::ZERO, DVec3::X, 30.0);
        let n = turn(DVec3::Z, DVec3::ZERO, DVec3::X, 30.0);
        t.plane_frame = Some([DVec3::ZERO, DVec3::X, y, n]);
        t.plane_built = Some(30.0);
        let g = crate::gizmos::of(&t).pop().expect("its angle's gizmo");
        assert_eq!(g.handle, cad_tools::Handle::Angle);
        let arm = plane_arm(&t);
        assert_eq!(arm, cad_render::overlays::PLANE_HALF_SIZE * 0.7);
        assert!(g.tip().distance(y * arm) < 1e-9, "{:?}", g.tip());
        // dragged up to 60°: the angle, built again
        let ray = |p: DVec3| (p + DVec3::X * 100.0, -DVec3::X);
        let (o, d) = ray(g.tip());
        assert!(crate::gizmos::begin(&mut t, "angle", o, d));
        let (o, d) = ray(turn(DVec3::Y * arm, DVec3::ZERO, DVec3::X, 60.2));
        crate::gizmos::drag_to(&mut t, o, d, 1.0);
        crate::gizmos::end(&mut t);
        assert_eq!(t.value, 60.0);
        let sent: Vec<ToolCall> = t
            .take_requests()
            .into_iter()
            .filter_map(|q| match q {
                Request::Call { call, .. } => Some(call),
                _ => None,
            })
            .collect();
        assert!(
            matches!(sent.last(), Some(c) if c.choice("plane_method") == Some("angle")
                && c.param("angle") == Some(60.0) && c.input("refs").len() == 2),
            "{sent:?}"
        );
        // chosen on the panel: the references it can use kept, the rest out
        // of the box, which waits for what it still needs
        let chose =
            |t: &mut FeatureTool, m: &str| option(t, &serde_json::json!({ "plane_method": m }));
        assert!(chose(&mut t, "sideways").is_some_and(|r| r.is_err()));
        assert_eq!(chose(&mut t, "offset"), Some(Ok(())));
        assert_eq!(t.plane_method, PlaneMethod::Offset);
        assert_eq!(t.plane_refs().len(), 1, "the plane, without the edge");
        assert!(!t.waiting());
        assert_eq!(chose(&mut t, "mid_plane"), Some(Ok(())));
        assert_eq!(
            waits(&t),
            Some(crate::feature_edit::plane_needs(PlaneMethod::MidPlane))
        );
        assert!(t.waiting());
    }
}
