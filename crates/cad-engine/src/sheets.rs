//! Sheet metal on the engine: its features' calls
//! read and given back, and a sheet body's flat, worked out when asked for and
//! kept while the body is as it was. Looking at the flat is no change to the
//! part: nothing here touches the document, its history or its build.

use crate::doc::Doc;
use crate::features::profile_from;
use crate::part::Upto;
use crate::{Answer, Engine, plain, refuse};
use cad_core::ids::{DocId, ObjectName};
use cad_features::{
    BaseFlange, BendNotch, BendRules, BreakCorner, ClosedCorner, CornerKind, CornerMeet,
    CornerRelief, EdgeFlange, Feature, FlangeFrom, FlangePosition, Flat, Hem, HemKind, Jog,
    LinePosition, NormalCut, NotchShape, ReliefKind, ReliefShape, SheetSide, SketchedBend, Tab,
    Target, Unfold, unfold,
};
use cad_model::ObjectId;
use cad_protocol::RpcError;
use cad_protocol::methods::feature::{PickRef, ToolCall};
use cad_protocol::methods::{feature as pf, part as ppart};
use cad_topo::Kind;
use cad_words::engine::sheets as words;
use serde::Deserialize;
use std::sync::Arc;

/// The sheet metal tools as their calls make them:
/// a value of none (0: a radius, a relief's size, a hem's gap) is the
/// sheet's own; none for another tool.
pub(crate) fn feature_of_call(
    d: &Doc,
    call: &pf::ToolCall,
    before: Option<ObjectId>,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Option<Result<Feature, RpcError>> {
    let refs = |id: &str| -> Vec<pf::ElementRef> {
        call.input(id)
            .iter()
            .map(|p| pf::ElementRef {
                object: p.object.clone(),
                element: p.element.clone(),
            })
            .collect()
    };
    let number = |id: &str| call.param(id).unwrap_or(0.0);
    let some = |id: &str| call.param(id).filter(|v| *v > 0.0);
    let relief = |tool: &cad_tools::Tool| match call.chosen(tool, "relief") {
        Some("obround") => ReliefKind::Obround,
        Some("tear") => ReliefKind::Tear,
        _ => ReliefKind::Rectangular,
    };
    let profile = || {
        crate::calls::profile(call, "profile")
            .ok_or_else(|| refuse(words::PICK_ITS_PROFILE_A_SKETCH))
    };
    Some(match call.tool.as_str() {
        "feature.break_corner" => elements_before(
            d,
            &refs("edges"),
            before,
            &[Kind::Edge, Kind::Face],
            words::THE_CORNERS_OF_A_SHEET_METAL,
        )
        .map(|(base, targets)| {
            Feature::BreakCorner(BreakCorner {
                base,
                edges: targets,
                corner: match call.chosen(&cad_tools::BREAK_CORNER, "corner_kind") {
                    Some("round") => CornerKind::Round,
                    Some("notch") => CornerKind::Notch,
                    _ => CornerKind::Chamfer,
                },
                size: number("size"),
            })
        }),
        "feature.corner_relief" => elements_before(
            d,
            &refs("corners"),
            before,
            &[Kind::Edge, Kind::Face],
            words::THE_CORNERS_OF_A_SHEET_METAL,
        )
        .map(|(base, targets)| {
            Feature::CornerRelief(CornerRelief {
                own: own_rules(&d.model.doc),
                base,
                corners: targets,
                shape: match call.chosen(&cad_tools::CORNER_RELIEF, "relief_shape") {
                    Some("square") => ReliefShape::Square,
                    Some("obround") => ReliefShape::Obround,
                    _ => ReliefShape::Circular,
                },
                size: some("relief_size"),
            })
        }),
        "feature.bend_notch" => elements_before(
            d,
            &refs("bends"),
            before,
            &[Kind::Face],
            words::THE_BENDS_OF_A_SHEET_METAL,
        )
        .map(|(base, targets)| {
            let tool = &cad_tools::BEND_NOTCH;
            Feature::BendNotch(BendNotch {
                base,
                bends: targets,
                all: call.is_on(tool, "all_bends"),
                shape: match call.chosen(tool, "notch_shape") {
                    Some("square") => NotchShape::Square,
                    Some("round") => NotchShape::Round,
                    _ => NotchShape::V,
                },
                depth: number("notch_depth"),
                own: own_rules(&d.model.doc),
            })
        }),
        "feature.normal_cut" => {
            let prompt = crate::surfaces::prompt_of(&cad_tools::NORMAL_CUT, call, "profile");
            profile()
                .and_then(|p| profile_from(d, &p, before, prompt))
                .map(|profile| {
                    Feature::NormalCut(NormalCut {
                        bases: join(),
                        profile,
                        own: own_rules(&d.model.doc),
                    })
                })
        }
        "feature.sketched_bend" => {
            let tool = &cad_tools::SKETCHED_BEND;
            let prompt = crate::surfaces::prompt_of(tool, call, "profile");
            line_of(call)
                .and_then(|p| profile_from(d, &p, before, prompt))
                .map(|profile| {
                    Feature::SketchedBend(SketchedBend {
                        bases: join(),
                        profile,
                        angle: call.param("angle").unwrap_or(90.0),
                        radius: some("radius"),
                        position: line_position(call.chosen(tool, "line_position")),
                        flip: call.is_on(tool, "flip"),
                        other_side: call.is_on(tool, "other_side"),
                        own: own_rules(&d.model.doc),
                    })
                })
        }
        "feature.jog" => {
            let tool = &cad_tools::JOG;
            let prompt = crate::surfaces::prompt_of(tool, call, "profile");
            line_of(call)
                .and_then(|p| profile_from(d, &p, before, prompt))
                .map(|profile| {
                    Feature::Jog(Jog {
                        bases: join(),
                        profile,
                        offset: number("jog_offset"),
                        angle: call.param("angle").unwrap_or(90.0),
                        radius: some("radius"),
                        position: line_position(call.chosen(tool, "line_position")),
                        flip: call.is_on(tool, "flip"),
                        other_side: call.is_on(tool, "other_side"),
                        own: own_rules(&d.model.doc),
                    })
                })
        }
        "feature.tab" => {
            let prompt = crate::surfaces::prompt_of(&cad_tools::TAB, call, "profile");
            profile()
                .and_then(|p| profile_from(d, &p, before, prompt))
                .map(|profile| {
                    Feature::Tab(Tab {
                        bases: join(),
                        profile,
                    })
                })
        }
        "feature.closed_corner" => elements_before(
            d,
            &refs("faces"),
            before,
            &[Kind::Face],
            words::THE_ENDS_OF_THE_FLANGES_TO_CLOSE,
        )
        .map(|(base, faces)| {
            let tool = &cad_tools::CLOSED_CORNER;
            Feature::ClosedCorner(ClosedCorner {
                base,
                faces,
                meet: match call.chosen(tool, "corner_meet") {
                    Some("butt") => CornerMeet::Butt,
                    Some("underlap") => CornerMeet::Underlap,
                    _ => CornerMeet::Overlap,
                },
                gap: call.param("gap").unwrap_or(1.0),
            })
        }),
        "feature.base_flange" => (|| {
            let tool = &cad_tools::BASE_FLANGE;
            // its K typed, else (an edit, its K 0) the rule it has: a table is
            // set by the sheet's Bend Rule, never typed here
            let rule = match some("k") {
                Some(k) => cad_core::sheet_metal::BendRule::K(k),
                None => match before.and_then(|id| d.model.doc.get(id)).map(|o| &o.data) {
                    Some(Feature::BaseFlange(x)) => x.rule.clone(),
                    _ => {
                        return Err(refuse(words::TYPE_ITS_K_FACTOR_IT_HAS));
                    }
                },
            };
            let prompt = crate::surfaces::prompt_of(tool, call, "profile");
            let profile = profile_from(d, &profile()?, before, prompt)?;
            Ok(Feature::BaseFlange(BaseFlange {
                profile,
                thickness: number("sheet_thickness"),
                radius: number("radius"),
                rule,
                side: match call.chosen(tool, "sheet_side") {
                    Some("two") => SheetSide::Two,
                    Some("mid") => SheetSide::Mid,
                    _ => SheetSide::One,
                },
                depth: number("depth"),
                mid_depth: call.is_on(tool, "mid_depth"),
            }))
        })(),
        "feature.edge_flange" => (|| {
            let tool = &cad_tools::EDGE_FLANGE;
            let (base, targets) = elements_before(
                d,
                &refs("edges"),
                before,
                &[Kind::Edge],
                words::THE_EDGES_OF_A_SHEET_METAL,
            )?;
            Ok(Feature::EdgeFlange(EdgeFlange {
                base,
                edges: targets,
                length: number("length"),
                angle: call.param("angle").unwrap_or(90.0),
                from: match call.chosen(tool, "flange_from") {
                    Some("inner") => FlangeFrom::InnerSharp,
                    Some("tangent") => FlangeFrom::Tangent,
                    _ => FlangeFrom::OuterSharp,
                },
                position: match call.chosen(tool, "flange_position") {
                    Some("outside") => FlangePosition::MaterialOutside,
                    Some("bend") => FlangePosition::BendOutside,
                    _ => FlangePosition::MaterialInside,
                },
                flip: call.is_on(tool, "flip"),
                radius: some("radius"),
                start_offset: number("start_offset"),
                end_offset: number("end_offset"),
                relief: relief(tool),
                relief_width: some("relief_width"),
                relief_depth: some("relief_depth"),
                gap: call.param("gap").unwrap_or(1.0),
            }))
        })(),
        "feature.hem" => (|| {
            let tool = &cad_tools::HEM;
            let (base, targets) = elements_before(
                d,
                &refs("edges"),
                before,
                &[Kind::Edge],
                words::THE_EDGES_OF_A_SHEET_METAL,
            )?;
            Ok(Feature::Hem(Hem {
                base,
                edges: targets,
                hem: match call.chosen(tool, "hem_kind") {
                    Some("open") => HemKind::Open,
                    Some("teardrop") => HemKind::Teardrop,
                    Some("rolled") => HemKind::Rolled,
                    _ => HemKind::Closed,
                },
                length: number("length"),
                gap: some("hem_gap"),
                radius: some("hem_radius"),
                angle: some("hem_angle"),
                outside: call.chosen(tool, "hem_position") == Some("outside"),
                flip: call.is_on(tool, "flip"),
                start_offset: number("start_offset"),
                end_offset: number("end_offset"),
                relief: relief(tool),
            }))
        })(),
        _ => return None,
    })
}

/// The sketch whose line a Sketched Bend or a Jog bends along.
fn line_of(call: &ToolCall) -> Result<crate::calls::Picked<'_>, RpcError> {
    crate::calls::profile(call, "profile").ok_or_else(|| refuse(words::PICK_THE_SKETCH_OF_ITS_LINE))
}

fn line_position(word: Option<&str>) -> LinePosition {
    match word {
        Some("inside") => LinePosition::MaterialInside,
        Some("outside") => LinePosition::MaterialOutside,
        _ => LinePosition::Centred,
    }
}

fn line_position_word(at: LinePosition) -> &'static str {
    match at {
        LinePosition::Centred => "centred",
        LinePosition::MaterialInside => "inside",
        LinePosition::MaterialOutside => "outside",
    }
}

/// Picked edges as the part before the feature has them, each once, all on one
/// body, and the feature that left that body so.
fn elements_before(
    d: &Doc,
    edges: &[pf::ElementRef],
    before: Option<ObjectId>,
    kinds: &[Kind],
    what: cad_words::Msg,
) -> Result<(ObjectId, Vec<Target>), RpcError> {
    if edges.is_empty() {
        return Err(refuse(words::pick_what(what)));
    }
    let mut picked: Vec<(Target, ObjectId)> = vec![];
    for e in edges {
        picked.push(crate::surfaceops::element_before(
            d, e, before, kinds, what,
        )?);
    }
    if picked.iter().any(|(t, _)| t.body != picked[0].0.body) {
        return Err(refuse(words::PICK_FROM_ONE_SHEET_METAL_BODY));
    }
    let base = picked[0].1;
    let mut targets: Vec<Target> = vec![];
    for (t, _) in picked {
        if !targets.contains(&t) {
            targets.push(t);
        }
    }
    Ok((base, targets))
}

/// A feature of this file's as the call that makes it again; `refs` are its
/// edges as the part before it names them.
pub(crate) fn call_from(
    d: &Doc,
    id: ObjectId,
    f: &Feature,
    refs: &[pf::PlacedRef],
) -> Option<pf::ToolCall> {
    let picked = || refs.iter().map(|r| PickRef::from(&r.element));
    let or_none = |v: Option<f64>| v.unwrap_or(0.0);
    Some(match f {
        Feature::BreakCorner(x) => ToolCall::of(&cad_tools::BREAK_CORNER)
            .with_picks("edges", picked())
            .with_param("size", x.size)
            .with_choice(
                "corner_kind",
                match x.corner {
                    CornerKind::Chamfer => "chamfer",
                    CornerKind::Round => "round",
                    CornerKind::Notch => "notch",
                },
            ),
        Feature::CornerRelief(x) => ToolCall::of(&cad_tools::CORNER_RELIEF)
            .with_picks("corners", picked())
            .with_param("relief_size", or_none(x.size))
            .with_choice(
                "relief_shape",
                match x.shape {
                    ReliefShape::Circular => "circular",
                    ReliefShape::Square => "square",
                    ReliefShape::Obround => "obround",
                },
            ),
        Feature::BendNotch(x) => ToolCall::of(&cad_tools::BEND_NOTCH)
            .with_picks("bends", picked())
            .with_switch("all_bends", x.all)
            .with_param("notch_depth", x.depth)
            .with_choice(
                "notch_shape",
                match x.shape {
                    NotchShape::V => "v",
                    NotchShape::Square => "square",
                    NotchShape::Round => "round",
                },
            ),
        Feature::NormalCut(x) => ToolCall::of(&cad_tools::NORMAL_CUT).with_picks(
            "profile",
            crate::calls::profile_picks(d, id, None, &x.profile),
        ),
        Feature::SketchedBend(x) => ToolCall::of(&cad_tools::SKETCHED_BEND)
            .with_picks(
                "profile",
                crate::calls::profile_picks(d, id, None, &x.profile),
            )
            .with_param("angle", x.angle)
            .with_param("radius", or_none(x.radius))
            .with_choice("line_position", line_position_word(x.position))
            .with_switch("flip", x.flip)
            .with_switch("other_side", x.other_side),
        Feature::Jog(x) => ToolCall::of(&cad_tools::JOG)
            .with_picks(
                "profile",
                crate::calls::profile_picks(d, id, None, &x.profile),
            )
            .with_param("jog_offset", x.offset)
            .with_param("angle", x.angle)
            .with_param("radius", or_none(x.radius))
            .with_choice("line_position", line_position_word(x.position))
            .with_switch("flip", x.flip)
            .with_switch("other_side", x.other_side),
        Feature::Tab(x) => ToolCall::of(&cad_tools::TAB).with_picks(
            "profile",
            crate::calls::profile_picks(d, id, None, &x.profile),
        ),
        Feature::ClosedCorner(x) => ToolCall::of(&cad_tools::CLOSED_CORNER)
            .with_picks("faces", picked())
            .with_param("gap", x.gap)
            .with_choice(
                "corner_meet",
                match x.meet {
                    CornerMeet::Butt => "butt",
                    CornerMeet::Overlap => "overlap",
                    CornerMeet::Underlap => "underlap",
                },
            ),
        Feature::BaseFlange(x) => {
            let c = ToolCall::of(&cad_tools::BASE_FLANGE)
                .with_picks(
                    "profile",
                    crate::calls::profile_picks(d, id, None, &x.profile),
                )
                .with_param("sheet_thickness", x.thickness)
                .with_param("radius", x.radius)
                .with_param("depth", x.depth)
                .with_choice(
                    "sheet_side",
                    match x.side {
                        SheetSide::One => "one",
                        SheetSide::Two => "two",
                        SheetSide::Mid => "mid",
                    },
                )
                .with_switch("mid_depth", x.mid_depth);
            // a K typed; 0 for a table, the sheet's Bend Rule's, kept on an
            // edit
            match x.rule {
                cad_core::sheet_metal::BendRule::K(k) => c.with_param("k", k),
                _ => c.with_param("k", 0.0),
            }
        }
        Feature::Hem(x) => ToolCall::of(&cad_tools::HEM)
            .with_picks("edges", picked())
            .with_param("length", x.length)
            .with_param("hem_gap", or_none(x.gap))
            .with_param("hem_radius", or_none(x.radius))
            .with_param("hem_angle", or_none(x.angle))
            .with_param("start_offset", x.start_offset)
            .with_param("end_offset", x.end_offset)
            .with_choice(
                "hem_kind",
                match x.hem {
                    HemKind::Closed => "closed",
                    HemKind::Open => "open",
                    HemKind::Teardrop => "teardrop",
                    HemKind::Rolled => "rolled",
                },
            )
            .with_choice("hem_position", if x.outside { "outside" } else { "inside" })
            .with_switch("flip", x.flip)
            .with_choice("relief", crate::calls::relief_word(x.relief)),
        Feature::EdgeFlange(x) => ToolCall::of(&cad_tools::EDGE_FLANGE)
            .with_picks("edges", picked())
            .with_param("length", x.length)
            .with_param("angle", x.angle)
            .with_param("radius", or_none(x.radius))
            .with_param("start_offset", x.start_offset)
            .with_param("end_offset", x.end_offset)
            .with_param("relief_width", or_none(x.relief_width))
            .with_param("relief_depth", or_none(x.relief_depth))
            .with_param("gap", x.gap)
            .with_choice(
                "flange_from",
                match x.from {
                    FlangeFrom::OuterSharp => "outer",
                    FlangeFrom::InnerSharp => "inner",
                    FlangeFrom::Tangent => "tangent",
                },
            )
            .with_choice(
                "flange_position",
                match x.position {
                    FlangePosition::MaterialInside => "inside",
                    FlangePosition::MaterialOutside => "outside",
                    FlangePosition::BendOutside => "bend",
                },
            )
            .with_switch("flip", x.flip)
            .with_choice("relief", crate::calls::relief_word(x.relief)),
        _ => return None,
    })
}

/// The corners a corner tool holds, as the app shows them.
pub(crate) fn corners_handle(
    d: &Doc,
    id: ObjectId,
    base: ObjectId,
    targets: &[Target],
) -> (Option<[f64; 3]>, Option<[f64; 3]>, Vec<pf::PlacedRef>) {
    let (refs, _) = crate::surfaceops::placed_elements(d, id, targets, Upto::Through(base), false);
    (None, Some([0.0, 0.0, 1.0]), refs)
}

/// Where an Edge Flange shows its arrow, and its edges as the app shows them.
pub(crate) fn handle(
    d: &Doc,
    id: ObjectId,
    x: &EdgeFlange,
) -> (Option<[f64; 3]>, Option<[f64; 3]>, Vec<pf::PlacedRef>) {
    let upto = Upto::Through(x.base);
    let (refs, first) = crate::surfaceops::placed_elements(d, id, &x.edges, upto, false);
    let bodies = d.bodies(upto);
    let arrow =
        first.and_then(|(b, local, _)| cad_features::flange_handle(bodies.get(b)?, local, x));
    match arrow {
        Some((at, way)) => (Some(at), Some(way), refs),
        None => (None, Some([0.0, 0.0, 1.0]), refs),
    }
}

/// A body's flat, or why not and where.
pub(crate) type FlatOrWhy = Result<Flat, (cad_words::Text, Option<[f64; 3]>)>;

/// One body's flat, or why not. `at`: what it was worked out from.
#[derive(Clone)]
pub(crate) struct KeptFlat {
    at: u128,
    /// The body's own flat on the Top plane, before it moved apart from the part's
    /// other flats: what a change to another body moves again, unworked.
    own: Arc<FlatOrWhy>,
    /// What it moved by to lie apart from them (`cad_features::arrange`).
    pub shift: [f64; 3],
    /// Where it lies.
    pub result: Arc<FlatOrWhy>,
}

/// Where the document keeps the bends given a rule of their own (`BendRules`). An
/// attribute, so a step records it and an undo puts it back and a save writes it, and
/// nothing rebuilds for it (attributes are no feature's input).
const OWN_RULES: &str = "sheet.bends";

/// What the manufacturing checks hold the part's sheets to: a document attribute too, so
/// a step records it and a save writes it, and nothing rebuilds for it.
const LIMITS: &str = "sheet.limits";

fn limits_of(doc: &cad_model::Document<Feature>) -> cad_core::sheet_metal::SheetLimits {
    doc.attr(LIMITS)
        .and_then(|v| cad_core::sheet_metal::SheetLimits::deserialize(v).ok())
        .unwrap_or_default()
}

/// The bends given a rule of their own. One the engine cannot read (a damaged file) is
/// none.
pub(crate) fn own_rules(doc: &cad_model::Document<Feature>) -> BendRules {
    doc.attr(OWN_RULES)
        .and_then(|v| BendRules::deserialize(v).ok())
        .unwrap_or_default()
}

/// A body's flat as it depends on its bends' own rules: a state of the body and those
/// rules together are one flat.
fn rules_key(own: &BendRules, body: &cad_features::Body) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for b in body.sheet.iter().flat_map(|s| &s.bends) {
        if let Some(rule) = own.get(&b.id) {
            b.id.hash(&mut h);
            serde_json::to_string(rule).unwrap_or_default().hash(&mut h);
        }
    }
    h.finish()
}

fn flat_at(d: &Doc, own: &BendRules, body: &cad_features::Body) -> u128 {
    d.built_as(body.changed_by) ^ u128::from(rules_key(own, body))
}

/// What the mesh of a body's flat is known by: another rule, another mesh, and
/// another place among the part's flats (`KeptFlat::shift`).
pub(crate) fn flat_mesh_key(d: &Doc, body: &cad_features::Body, shift: [f64; 3]) -> u64 {
    let moved = shift
        .iter()
        .enumerate()
        .fold(0u64, |h, (k, x)| h ^ x.to_bits().rotate_left(21 * k as u32));
    rules_key(&own_rules(&d.model.doc), body) ^ moved
}

/// Each sheet body at the bar has its flat worked out, once for a state of it.
/// Before `shapes::pieces` is asked, which only reads, as `removed_of` is.
pub(crate) fn flats_ready(e: &mut Engine, doc: DocId) -> Result<(), RpcError> {
    let cancel = e.cancel.clone();
    let own = own_rules(&e.doc(doc)?.model.doc);
    let wanted: Vec<(ObjectId, u128, cad_features::Body)> = {
        let d = e.doc(doc)?;
        d.bodies(Upto::Bar)
            .iter()
            .filter(|b| b.sheet.is_some())
            .map(|b| (b.id, flat_at(d, &own, b), b.clone()))
            .collect()
    };
    // each body's own flat, worked out once for a state of it
    let mut owns: Vec<(ObjectId, u128, Arc<FlatOrWhy>)> = Vec::with_capacity(wanted.len());
    for (id, at, body) in wanted {
        if let Some(k) = e.meshes.flats.get(&(doc, id)).filter(|k| k.at == at) {
            owns.push((id, at, k.own.clone()));
            continue;
        }
        let result = match unfold(&body, &|bend| own.get(&bend).cloned(), &cancel) {
            Ok(flat) => Ok(flat),
            Err(Unfold::Refused { message, at }) => Err((message, at)),
            Err(Unfold::Cancelled) => {
                return Err(crate::fail(
                    cad_protocol::envelope::ErrorCode::Stopped,
                    cad_words::engine::lib::STOPPED,
                ));
            }
        };
        owns.push((id, at, Arc::new(result)));
    }
    // then apart from each other, in the bodies' order
    let laid: Vec<usize> = (0..owns.len())
        .filter(|&i| owns[i].2.as_ref().is_ok())
        .collect();
    let boxes: Vec<([f64; 3], [f64; 3])> = laid
        .iter()
        .filter_map(|&i| owns[i].2.as_ref().as_ref().ok())
        .map(|f| cad_features::box_of_shape(&f.shape))
        .collect();
    let mut shifts = vec![[0.0; 3]; owns.len()];
    for (&i, by) in laid.iter().zip(cad_features::arrange(&boxes)) {
        shifts[i] = by;
    }
    for ((id, at, own_flat), shift) in owns.into_iter().zip(shifts) {
        let kept = e.meshes.flats.get(&(doc, id));
        if kept.is_some_and(|k| k.at == at && k.shift == shift) {
            continue;
        }
        let result = match own_flat.as_ref() {
            Ok(flat) => match flat.shifted(shift) {
                Ok(moved) => Arc::new(Ok(moved)),
                Err(Unfold::Refused { message, at }) => Arc::new(Err((message, at))),
                Err(Unfold::Cancelled) => own_flat.clone(),
            },
            Err(_) => own_flat.clone(),
        };
        e.meshes.flats.insert(
            (doc, id),
            KeptFlat {
                at,
                own: own_flat,
                shift,
                result,
            },
        );
    }
    Ok(())
}

/// A body's flat as last worked out for this state of it.
pub(crate) fn flat_of<'e>(
    e: &'e Engine,
    d: &Doc,
    body: &cad_features::Body,
) -> Option<&'e KeptFlat> {
    e.meshes
        .flats
        .get(&(d.id, body.id))
        .filter(|k| k.at == flat_at(d, &own_rules(&d.model.doc), body))
}

/// Element `index` of `kind` of the part laid flat, numbered body after body as its
/// mesh is (`shapes::pieces`): a sheet that does not lie flat counts as it is. Its
/// flats worked out first (`flats_ready`).
pub(crate) fn flat_element<'e>(
    e: &'e Engine,
    d: &'e Doc,
    kind: cad_topo::Kind,
    index: u32,
) -> Option<(&'e cad_topo::NamedShape, u32)> {
    let bodies = d.bodies(Upto::Bar);
    let mut before = 0u32;
    for b in bodies.iter() {
        let shape = match flat_of(e, d, b).map(|k| &*k.result) {
            Some(Ok(flat)) => &flat.shape,
            _ => &b.shape,
        };
        let n = shape.elements(kind).len() as u32;
        if index <= before + n {
            return Some((shape, index - before));
        }
        before += n;
    }
    None
}

/// A sheet body's flat as a drawing draws it: laid out as its
/// flat DXF lays it out, or why it does not lie flat; none for a body that is not
/// sheet metal, or whose flat is not worked out for this state of it
/// (`flats_ready` first).
pub(crate) fn published_flat(
    e: &Engine,
    d: &Doc,
    body: &cad_features::Body,
) -> Option<cad_protocol::methods::drawing::PublishedFlat> {
    laid_out(body, &flat_of(e, d, body)?.result)
}

/// The flats of bodies of configurations that are not showing, by the body's version and its bends' own rules: each
/// worked out once for a state of its body, for a save to keep
/// (`configurations/<id>/<body>.flat`) and a drawing of that configuration
/// to lay out. The one showing's are the engine's (`flats_ready`).
#[derive(Default)]
pub(crate) struct FlatsAs(
    std::sync::Mutex<
        std::collections::BTreeMap<
            (String, u64),
            Option<Arc<cad_protocol::methods::drawing::PublishedFlat>>,
        >,
    >,
);

impl FlatsAs {
    /// The flat of `body`, a sheet body of `doc` (the document as one of its
    /// configurations) in the state `version` names; none for a body that is
    /// not sheet metal.
    pub(crate) fn of(
        &self,
        doc: &cad_model::Document<Feature>,
        body: &cad_features::Body,
        version: &str,
    ) -> Option<Arc<cad_protocol::methods::drawing::PublishedFlat>> {
        body.sheet.as_ref()?;
        let own = own_rules(doc);
        let key = (version.to_owned(), rules_key(&own, body));
        if let Some(kept) = self.0.lock().ok()?.get(&key) {
            return kept.clone();
        }
        let never = cad_occt::Cancel::default();
        let result: FlatOrWhy = match unfold(body, &|bend| own.get(&bend).cloned(), &never) {
            Ok(flat) => Ok(flat),
            Err(Unfold::Refused { message, at }) => Err((message, at)),
            Err(Unfold::Cancelled) => return None,
        };
        let flat = laid_out(body, &result).map(Arc::new);
        let mut kept = self.0.lock().ok()?;
        // states long gone: a part edited through many builds
        if kept.len() > 512 {
            kept.clear();
        }
        kept.insert(key, flat.clone());
        flat
    }
}

/// [`published_flat`] of a flat worked out, or of why there is none.
fn laid_out(
    body: &cad_features::Body,
    result: &FlatOrWhy,
) -> Option<cad_protocol::methods::drawing::PublishedFlat> {
    use cad_features::FlatEntity;
    use cad_protocol::methods::drawing as pd;
    let thickness = body.sheet.as_ref()?.thickness;
    let refused = |why: cad_words::Text| pd::PublishedFlat {
        refused: Some(why),
        thickness,
        ..Default::default()
    };
    let flat = match result {
        Ok(flat) => flat,
        Err((why, _)) => return Some(refused(why.clone())),
    };
    let laid = match cad_features::flat_layout(flat) {
        Ok(laid) => laid,
        Err(err) => return Some(refused(cad_words::Text::verbatim(err.to_string()))),
    };
    let outline = laid
        .cut
        .iter()
        .map(|c| match *c {
            FlatEntity::Line { a, b, .. } => pd::Curve2::Line { start: a, end: b },
            FlatEntity::Circle { centre, radius, .. } => pd::Curve2::Circle {
                center: centre,
                radius,
            },
            // anticlockwise in degrees, as DXF has it; the protocol's sweep
            // runs from start to an end past it
            FlatEntity::Arc {
                centre,
                radius,
                from,
                to,
                ..
            } => {
                let start = from.to_radians();
                let mut end = to.to_radians();
                while end <= start {
                    end += std::f64::consts::TAU;
                }
                pd::Curve2::Arc {
                    center: centre,
                    radius,
                    start,
                    end,
                }
            }
        })
        .collect();
    let bends = laid
        .bends
        .iter()
        .filter_map(|l| {
            let b = flat.bends.get(l.index)?;
            Some(pd::FlatBendLine {
                bend: b.bend,
                from: l.a,
                to: l.b,
                up: l.toward_reader,
                angle: b.angle,
                radius: b.radius,
                allowance: b.allowance,
                deduction: b.deduction,
                k: b.k,
            })
        })
        .collect();
    let corners = laid
        .corners
        .iter()
        .map(|c| pd::FlatCorner {
            at: c.at,
            vertices: c.vertices.clone(),
        })
        .collect();
    Some(pd::PublishedFlat {
        refused: None,
        thickness,
        outline,
        bends,
        edges: laid.cut_edges,
        corners,
    })
}

/// Part `part.flat`: what each sheet body comes to flat.
pub fn flat(e: &mut Engine, p: ppart::FlatParams) -> Answer {
    flats_ready(e, p.doc)?;
    let d = e.doc(p.doc)?;
    let bodies = d.bodies(Upto::Bar);
    let mut out = ppart::FlatResult::default();
    for b in bodies.iter().filter(|b| b.sheet.is_some()) {
        let name: ObjectName = crate::part::body_name(&d.model.doc, bodies.iter(), b);
        let Some(kept) = flat_of(e, d, b) else {
            continue;
        };
        out.bodies.push(match &*kept.result {
            Err((why, at)) => ppart::FlatBody {
                body: name,
                refused: Some(why.clone()),
                at: *at,
                ..Default::default()
            },
            Ok(flat) => {
                let (low, high) = cad_features::box_of_shape(&flat.shape);
                ppart::FlatBody {
                    body: name,
                    refused: None,
                    at: None,
                    low,
                    high,
                    thickness: b.sheet.as_ref().map_or(0.0, |s| s.thickness),
                    bends: flat
                        .bends
                        .iter()
                        .map(|l| ppart::FlatBendInfo {
                            bend: l.bend,
                            from: l.from,
                            to: l.to,
                            up: l.up,
                            angle: l.angle,
                            radius: l.radius,
                            allowance: l.allowance,
                            deduction: l.deduction,
                            k: l.k,
                        })
                        .collect(),
                }
            }
        });
    }
    plain(
        serde_json::to_value(out)
            .map_err(|err| crate::refuse(cad_words::Text::verbatim(err.to_string())))?,
    )
}

/// Part `part.bends`: every bend of each sheet body at the bar, whether or not it lies
/// flat.
pub fn bends(e: &mut Engine, p: ppart::BendsParams) -> Answer {
    let d = e.doc(p.doc)?;
    let bodies = d.bodies(Upto::Bar);
    let own = own_rules(&d.model.doc);
    let mut out = ppart::BendsResult::default();
    for b in bodies.iter() {
        let Some(sheet) = b.sheet.as_deref() else {
            continue;
        };
        let faces = cad_features::bend_faces(b);
        let rows = sheet
            .bends
            .iter()
            .map(|x| {
                let mine = own.get(&x.id);
                let length = sheet.length_of(x, mine);
                ppart::BendInfo {
                    id: x.id,
                    made_by: d.label_of(ObjectId(x.made_by)),
                    angle: x.angle,
                    radius: x.radius,
                    own: mine.cloned(),
                    problem: length.as_ref().err().map(|e| e.text()),
                    length: length.ok(),
                    faces: faces
                        .get(&x.id)
                        .into_iter()
                        .flatten()
                        .filter_map(|f| {
                            let all = bodies.index_in_all(b.id, Kind::Face, *f)?;
                            Some(cad_core::ids::ElementName(format!("Face{all}")))
                        })
                        .collect(),
                }
            })
            .collect();
        out.bodies.push(ppart::SheetBends {
            body: crate::part::body_name(&d.model.doc, bodies.iter(), b),
            thickness: sheet.thickness,
            rule: sheet.rule.clone(),
            rule_on: base_flange_of(d, b).map(|id| d.name_of(id)),
            bends: rows,
        });
    }
    plain(
        serde_json::to_value(out)
            .map_err(|err| crate::refuse(cad_words::Text::verbatim(err.to_string())))?,
    )
}

/// `part.sheet_checks`: what would come back wrong from the shop, on each sheet body at
/// the bar. A sheet with no flat outline at all says why, and the rest are still read.
pub fn checks(e: &mut Engine, p: ppart::SheetChecksParams) -> Answer {
    use cad_features::FindingKind;
    let cancel = e.cancel.clone();
    // where each flat lies among the others, which a finding is drawn over
    flats_ready(e, p.doc)?;
    let e = &*e;
    let d = e.doc(p.doc)?;
    let bodies = d.bodies(Upto::Bar);
    let own = own_rules(&d.model.doc);
    let limits = limits_of(&d.model.doc);
    let mut out = ppart::SheetChecksResult {
        limits,
        bodies: vec![],
    };
    for b in bodies.iter() {
        let Some(sheet) = b.sheet.as_deref() else {
            continue;
        };
        let body = crate::part::body_name(&d.model.doc, bodies.iter(), b);
        let thickness = sheet.thickness;
        let checked =
            cad_features::sheet_checks(b, &|bend| own.get(&bend).cloned(), &limits, &cancel);
        let by = flat_of(e, d, b).map_or([0.0; 3], |k| k.shift);
        out.bodies.push(match checked {
            Err(Unfold::Cancelled) => {
                return Err(crate::fail(
                    cad_protocol::envelope::ErrorCode::Stopped,
                    cad_words::engine::lib::STOPPED,
                ));
            }
            Err(Unfold::Refused { message, .. }) => ppart::SheetCheckBody {
                body,
                thickness,
                refused: Some(message),
                bends: sheet.bends.len() as u32,
                ..Default::default()
            },
            Ok(c) => ppart::SheetCheckBody {
                body,
                thickness,
                refused: None,
                holes: c.holes,
                bends: c.bends,
                used: ppart::LimitsUsed {
                    hole_to_bend: c.used.hole_to_bend,
                    flange: c.used.flange,
                    relief_width: c.used.relief_width,
                    relief_depth: c.used.relief_depth,
                },
                findings: c
                    .findings
                    .into_iter()
                    .map(|f| ppart::SheetFinding {
                        kind: match f.kind {
                            FindingKind::Overlap => ppart::SheetCheck::Overlap,
                            FindingKind::HoleNearBend => ppart::SheetCheck::HoleNearBend,
                            FindingKind::ShortFlange => ppart::SheetCheck::ShortFlange,
                            FindingKind::SmallRelief => ppart::SheetCheck::SmallRelief,
                            FindingKind::RadiusOffTable => ppart::SheetCheck::RadiusOffTable,
                        },
                        message: f.message,
                        bend: f.bend,
                        faces: f
                            .faces
                            .iter()
                            .filter_map(|face| {
                                let all = bodies.index_in_all(b.id, Kind::Face, *face)?;
                                Some(cad_core::ids::ElementName(format!("Face{all}")))
                            })
                            .collect(),
                        line: f
                            .line
                            .map(|ends| ends.map(|p| [0, 1, 2].map(|k| p[k] + by[k]))),
                    })
                    .collect(),
            },
        });
    }
    plain(
        serde_json::to_value(out)
            .map_err(|err| crate::refuse(cad_words::Text::verbatim(err.to_string())))?,
    )
}

/// `part.set_sheet_limits`: what the checks hold the part's sheets to. One step, and
/// nothing rebuilds: no feature's shape depends on them.
pub fn set_limits(e: &mut Engine, p: ppart::SetSheetLimitsParams) -> Answer {
    let d = e.doc_mut(p.doc)?;
    p.limits.check().map_err(refuse)?;
    if limits_of(&d.model.doc) == p.limits {
        return plain(crate::tree::tree(d));
    }
    let value = (p.limits != cad_core::sheet_metal::SheetLimits::default())
        .then(|| {
            serde_json::to_value(p.limits)
                .map_err(|err| refuse(cad_words::Text::verbatim(err.to_string())))
        })
        .transpose()?;
    d.step("Set Sheet Limits", |m| {
        m.set_attr(LIMITS, value);
        Ok(())
    })?;
    plain(crate::tree::tree(d))
}

/// The Base Flange a body's rule is kept on: the one that made it, else the only one
/// with its thickness and rule (a piece of a Cut's).
fn base_flange_of(d: &Doc, body: &cad_features::Body) -> Option<ObjectId> {
    let sheet = body.sheet.as_deref()?;
    let maker = cad_features::maker_of(body.id);
    if matches!(
        d.model.doc.get(maker).map(|o| &o.data),
        Some(Feature::BaseFlange(_))
    ) {
        return Some(maker);
    }
    let mut alike = d.model.doc.order().iter().copied().filter(|id| {
        matches!(
            d.model.doc.get(*id).map(|o| &o.data),
            Some(Feature::BaseFlange(x))
                if x.thickness == sheet.thickness && x.rule == sheet.rule
        )
    });
    let first = alike.next()?;
    alike.next().is_none().then_some(first)
}

/// `part.set_bend`: one bend's own rule, or none. One step, and no rebuild unless a cut
/// placed in the flat depends on it: those keep a copy, so changing it rebuilds them.
pub fn set_bend(e: &mut Engine, p: ppart::SetBendParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    let found = {
        let bodies = d.bodies(Upto::Bar);
        bodies.iter().find_map(|b| {
            let s = b.sheet.as_deref()?;
            let x = s.bends.iter().find(|x| x.id == p.bend)?;
            Some((s.clone(), x.clone()))
        })
    };
    let (sheet, bend) = found.ok_or_else(|| refuse(words::THAT_BEND_IS_NO_LONGER_IN))?;
    if let Some(rule) = &p.rule {
        sheet
            .length_of(&bend, Some(rule))
            .map_err(|err| refuse(err.text()))?;
    }
    let was = own_rules(&d.model.doc);
    let mut own = was.clone();
    match p.rule {
        Some(rule) => {
            own.insert(p.bend, rule);
        }
        None => {
            own.remove(&p.bend);
        }
    }
    if own == was {
        return plain(crate::tree::tree(d));
    }
    let name = if own.contains_key(&p.bend) {
        "Set Bend Rule"
    } else {
        "Remove Bend Rule"
    };
    let value = (!own.is_empty())
        .then(|| {
            serde_json::to_value(&own)
                .map_err(|err| refuse(cad_words::Text::verbatim(err.to_string())))
        })
        .transpose()?;
    let cuts: Vec<ObjectId> = d
        .model
        .doc
        .order()
        .iter()
        .copied()
        .filter(|id| {
            matches!(
                d.model.doc.get(*id).map(|o| &o.data),
                Some(
                    Feature::NormalCut(_)
                        | Feature::CornerRelief(_)
                        | Feature::BendNotch(_)
                        | Feature::SketchedBend(_)
                        | Feature::Jog(_)
                )
            )
        })
        .collect();
    if cuts.is_empty() {
        d.step(name, |m| {
            m.set_attr(OWN_RULES, value);
            Ok(())
        })?;
    } else {
        d.step_built(
            name,
            &cancel,
            |m| {
                m.set_attr(OWN_RULES, value);
                for id in cuts {
                    m.set(id, |o| match &mut o.data {
                        Feature::NormalCut(x) => x.own.clone_from(&own),
                        Feature::CornerRelief(x) => x.own.clone_from(&own),
                        Feature::BendNotch(x) => x.own.clone_from(&own),
                        Feature::SketchedBend(x) => x.own.clone_from(&own),
                        Feature::Jog(x) => x.own.clone_from(&own),
                        _ => {}
                    })
                    .map_err(|err| refuse(err.text()))?;
                }
                Ok(())
            },
            |_, _| {},
        )?;
    }
    plain(crate::tree::tree(d))
}

/// `part.set_sheet_rule`: what a sheet body's bends follow, on its Base Flange. The
/// folded shape does not depend on it but a cut placed in the flat does, and it is that
/// feature's input, so it rebuilds as any edit of it does.
pub fn set_sheet_rule(e: &mut Engine, p: ppart::SetSheetRuleParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    let base = {
        let bodies = d.bodies(Upto::Bar);
        let names = crate::part::body_names(&d.model.doc, &bodies);
        let body = names
            .iter()
            .zip(bodies.iter())
            .find(|(n, _)| **n == p.body)
            .map(|(_, b)| b)
            .ok_or_else(|| refuse(words::THAT_BODY_IS_NO_LONGER_IN))?;
        let sheet = body
            .sheet
            .as_deref()
            .ok_or_else(|| refuse(words::THAT_BODY_IS_NOT_SHEET_METAL))?;
        // a bend with a rule of its own does not follow the sheet's, so cannot refuse it
        let own = own_rules(&d.model.doc);
        for x in sheet.bends.iter().filter(|x| !own.contains_key(&x.id)) {
            sheet
                .length_of(x, Some(&p.rule))
                .map_err(|err| refuse(err.text()))?;
        }
        cad_core::sheet_metal::BendShape::new(90.0, sheet.radius, sheet.thickness)
            .and_then(|s| s.length(&p.rule))
            .map_err(|err| refuse(err.text()))?;
        base_flange_of(d, body).ok_or_else(|| refuse(words::THAT_BODYS_BENDS_FOLLOW_THE_BASE))?
    };
    d.step_built(
        "Set Sheet Bend Rule",
        &cancel,
        |m| {
            m.set(base, |o| {
                if let Feature::BaseFlange(x) = &mut o.data {
                    x.rule = p.rule;
                }
            })
            .map_err(|err| refuse(err.text()))
        },
        |_, _| {},
    )?;
    plain(crate::tree::tree(d))
}
