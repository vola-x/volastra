//! The surface tools from curves on the engine: Boundary, Fill and Velar,
//! Knit and Projected Curve read from the protocol and given back
//! (`feature.get`); their names, kinds and undo steps; and the part's
//! curves (`Part.curves`), each a shape of its own whose edges are picked
//! as `EdgeN` of it.

use crate::doc::Doc;
use crate::features::{found, pick_of, point_now, ref_of, sketch_of, tool_centre};
use crate::part::Upto;
use crate::refuse;
use cad_core::document::RefCurve;
use cad_core::ids::{ElementKind, ElementName, ObjectName};
use cad_features::{
    Boundary, BoundaryFill, Bridge, BridgeEnd, Built, Contact, Feature, Fill, Meeting, Met, Pick,
    ProjectedCurve, SkinOpts,
};
use cad_model::ObjectId;
use cad_protocol::RpcError;
use cad_protocol::methods::feature as pf;
use cad_protocol::methods::feature::{PickRef, ToolCall};
use cad_topo::{Kind, Reference};
use cad_words::engine::surfaces as words;

/// Whether `id` is a Projected Curve.
pub(crate) fn is_curve(d: &Doc, id: ObjectId) -> bool {
    matches!(
        d.model.doc.get(id).map(|o| &o.data),
        Some(Feature::ProjectedCurve(_) | Feature::Bridge(_))
    )
}

/// A Projected Curve's own shape as built.
pub(crate) fn curve_shape(d: &Doc, id: ObjectId) -> Option<&cad_topo::NamedShape> {
    match d.results.ok(id).map(|b| &**b) {
        Some(Built::Solid { tool: Some(t), .. }) if is_curve(d, id) => Some(t),
        _ => None,
    }
}

/// A pick of a Projected Curve's edge (`EdgeN` of the curve) or of the
/// whole curve (no element), made lasting; none where `r` names no curve.
/// A curve made after the feature at `at` cannot be used by it.
pub(crate) fn curve3d(
    d: &Doc,
    r: &pf::ElementRef,
    at: Option<ObjectId>,
) -> Option<Result<Pick, RpcError>> {
    let o = d.model.doc.by_name(r.object.as_str())?;
    if !matches!(o.data, Feature::ProjectedCurve(_) | Feature::Bridge(_)) {
        return None;
    }
    let curve = o.id;
    let order = d.model.doc.order();
    let made = order.iter().position(|x| *x == curve);
    let before = match at {
        Some(f) => order.iter().position(|x| *x == f),
        None => Some(d.at_bar()),
    };
    if !matches!((made, before), (Some(m), Some(b)) if m < b) {
        return Some(Err(refuse(words::label_is_made_after_it_so(&o.label))));
    }
    if r.element.as_str().is_empty() {
        return Some(Ok(Pick::Curve3d { curve, edge: None }));
    }
    let Some((ElementKind::Edge, i)) = r.element.parse() else {
        // its ends are no elements of their own
        return Some(Err(refuse(words::pick_label_s_edge_label_edge1(&o.label))));
    };
    let Some(shape) = curve_shape(d, curve) else {
        return Some(Err(refuse(words::THAT_CURVE_DID_NOT_BUILD_FIX)));
    };
    Some(
        Reference::to(shape, Kind::Edge, i)
            .map(|reference| Pick::Curve3d {
                curve,
                edge: Some(reference),
            })
            .ok_or_else(|| refuse(words::THAT_EDGE_IS_NOT_ON_THE)),
    )
}

/// A Projected Curve's pick as the protocol names it now: the curve, its
/// edge at its index where it is now.
pub(crate) fn curve3d_ref(d: &Doc, curve: ObjectId, edge: &Option<Reference>) -> pf::ElementRef {
    let element = match edge {
        Some(r) => curve3d_edge(d, curve, r).map_or_else(
            // named as a lost one is (`features::lost_picks`)
            || ElementName("LostEdge".into()),
            |i| ElementName::new(ElementKind::Edge, i),
        ),
        None => ElementName(String::new()),
    };
    pf::ElementRef {
        object: d.name_of(curve),
        element,
    }
}

/// Which edge of a Projected or 3D curve `r` is now, if it still has it.
pub(crate) fn curve3d_edge(d: &Doc, curve: ObjectId, r: &Reference) -> Option<u32> {
    cad_topo::resolve(r, curve_shape(d, curve)?).one()
}

/// What input `id` of `tool` asks to be clicked as `call` has its options
/// (an Extrude's profile asks one thing of a solid and another of a
/// surface), as its contract says it (`Input::prompt`); nothing where it
/// has no such input.
pub(crate) fn prompt_of(
    tool: &cad_tools::Tool,
    call: &ToolCall,
    id: &str,
) -> Option<cad_words::Msg> {
    use cad_tools::When;
    let holds = |w: &When| match *w {
        When::Is(o, any) => call.chosen(tool, o).is_some_and(|c| any.contains(&c)),
        When::IsNot(o, none) => call.chosen(tool, o).is_none_or(|c| !none.contains(&c)),
        When::On(o) => call.is_on(tool, o),
        When::Off(o) => !call.is_on(tool, o),
    };
    let mut alike = tool.inputs.iter().filter(|i| i.id == id);
    let first = alike.clone().next();
    alike
        .find(|i| i.only.iter().all(holds))
        .or(first)
        .map(|i| i.prompt)
}

/// A pick that is no curve, refused in the words of the box it was put in
/// (`prompt`, its input's: [`prompt_of`]), never another tool's: Loft said
/// Velar's "pick the edges around the hole".
fn not_curve(prompt: Option<cad_words::Msg>) -> RpcError {
    match prompt {
        Some(ask) if !ask.is_empty() => refuse(words::that_is_not_a_curve_or_ask(ask)),
        _ => refuse(words::THAT_IS_NOT_A_CURVE_OR),
    }
}

/// A curve row of a Boundary, a Velar or a profile as the protocol names it,
/// made lasting (`builders._edge_refs`): a sketch's curve (`GeoN`), a body's
/// edge (`EdgeN` of the part or a feature), a Projected Curve's edge.
/// Refused in `prompt`'s words, its box's.
fn curve_pick(
    d: &Doc,
    r: &pf::ElementRef,
    at: Option<ObjectId>,
    prompt: Option<cad_words::Msg>,
) -> Result<Pick, RpcError> {
    if let Some(p) = curve3d(d, r, at) {
        return match p? {
            p @ Pick::Curve3d { edge: Some(_), .. } => Ok(p),
            _ => Err(not_curve(prompt)),
        };
    }
    let element = r.element.as_str();
    if !element.starts_with("Geo") && !element.starts_with("Edge") {
        return Err(not_curve(prompt));
    }
    match pick_of(d, r, at)? {
        p @ (Pick::Curve { .. } | Pick::Element { .. }) => Ok(p),
        _ => Err(not_curve(prompt)),
    }
}

/// A Fill's guide as the protocol names it, made lasting
/// (`builders._guide_refs`): a curve (a sketch's `GeoN`, an edge, a
/// Projected Curve's edge) or a point (a vertex, a sketch's `StartN`,
/// `EndN`, `MidN`).
fn guide_pick(d: &Doc, r: &pf::ElementRef, at: Option<ObjectId>) -> Result<Pick, RpcError> {
    let none = || refuse(words::A_GUIDE_IS_A_CURVE_OR);
    if let Some(p) = curve3d(d, r, at) {
        return match p? {
            p @ Pick::Curve3d { edge: Some(_), .. } => Ok(p),
            _ => Err(none()),
        };
    }
    if r.element.as_str().is_empty() {
        return Err(none());
    }
    match pick_of(d, r, at)? {
        p @ (Pick::Curve { .. } | Pick::SketchPoint { .. }) => Ok(p),
        Pick::Element { target } if target.kind() != Kind::Face => Ok(Pick::Element { target }),
        _ => Err(none()),
    }
}

/// A contact as its choice's id says it: Tangent, Curvature, else Contact.
pub(crate) fn contact_of(w: Option<&str>) -> Contact {
    match w {
        Some("tangent") => Contact::Tangent,
        Some("curvature") => Contact::Curvature,
        _ => Contact::Contact,
    }
}

/// A contact as its choice's id (`contact_of`, read back).
pub(crate) fn contact_word(c: Contact) -> &'static str {
    match c {
        Contact::Contact => "contact",
        Contact::Tangent => "tangent",
        Contact::Curvature => "curvature",
    }
}

/// Param `id` of a call, a tension: as sent, held to what its tool takes;
/// none sent, 1, a circular arc.
fn tension_of(call: &ToolCall, tool: &cad_tools::Tool, id: &str) -> f64 {
    let sent = call.param(id).filter(|t| t.is_finite()).unwrap_or(1.0);
    match tool.params.iter().find(|p| p.id == id) {
        Some(p) => p.held(sent),
        None => sent,
    }
}

/// A surface's ends' tensions, as its call's start and end tension say
/// them.
pub(crate) fn skin_of(call: &ToolCall, tool: &cad_tools::Tool) -> SkinOpts {
    SkinOpts {
        start_tension: tension_of(call, tool, "start_tension"),
        end_tension: tension_of(call, tool, "end_tension"),
    }
}

/// Whether it was built with tensions, through curves whose build says what
/// they can do: a surface Velarium solves.
pub(crate) fn has_tensions(f: &Feature) -> bool {
    match f {
        Feature::Boundary(b) => b.skin.is_some(),
        Feature::Fill(x) => x.skin.is_some(),
        Feature::Loft(l) => {
            l.skin.is_some()
                && l.profiles
                    .iter()
                    .any(|p| matches!(p, cad_features::Profile::Curve(_)))
        }
        _ => false,
    }
}

/// A call with a skin's ends' tensions (`skin_of`, read back); none, an
/// older build's, said not at all.
pub(crate) fn with_skin(c: ToolCall, skin: Option<SkinOpts>) -> ToolCall {
    match skin {
        Some(k) => c
            .with_param("start_tension", k.start_tension)
            .with_param("end_tension", k.end_tension),
        None => c,
    }
}

/// A curve row as its pick says it, made lasting: the curve, how it meets
/// (its own choice, else `all`, the one for them all, where a face is beside
/// it), whether it runs on into the next, a Tangent edge's other face.
/// `prompt`, what its box asks for, says why a pick that is no curve is
/// refused.
pub(crate) fn meeting_of(
    d: &Doc,
    p: &PickRef,
    all: Option<&str>,
    at: Option<ObjectId>,
    prompt: Option<cad_words::Msg>,
) -> Result<Meeting, RpcError> {
    let curve = curve_pick(d, &element_ref(p), at, prompt)?;
    // Meets the surfaces says how every edge meets the face beside it: a
    // curve beside none (a sketch's, a Projected Curve's) is left touching, not asked what it cannot do; only a choice
    // of its own asks it more
    let all = all.filter(|_| matches!(curve, Pick::Element { .. }));
    Ok(Meeting {
        curve,
        contact: contact_of(p.choice.as_deref().or(all)),
        joined: p.joined,
        other_face: p.other_face,
    })
}

/// A curve row as its pick now (`meeting_of`, read back), its curve as the
/// part before feature `id` names it: how it meets said only when not
/// Contact.
pub(crate) fn row_pick(d: &Doc, id: ObjectId, base: Option<ObjectId>, m: &Meeting) -> PickRef {
    PickRef {
        choice: (m.contact != Contact::Contact).then(|| contact_word(m.contact).to_owned()),
        joined: m.joined,
        other_face: m.other_face,
        ..PickRef::from(&ref_of(d, id, base, &m.curve))
    }
}

/// A pick of a call as the readers of picks take it.
fn element_ref(p: &pf::PickRef) -> pf::ElementRef {
    pf::ElementRef {
        object: p.object.clone(),
        element: p.element.clone(),
    }
}

/// The curves from curves (Projected Curve, Bridge Curve), Boundary Surface
/// and Velar as their calls make them; none for
/// another tool.
pub(crate) fn feature_of_call(
    d: &Doc,
    call: &pf::ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Option<Result<Feature, RpcError>> {
    Some(match call.tool.as_str() {
        // its curves in two directions, each meeting as its pick says; its
        // surface Velarium's
        "feature.boundary" => (|| {
            let tool = &cad_tools::BOUNDARY;
            let curves = |id: &str| {
                call.input(id)
                    .iter()
                    .map(|p| meeting_of(d, p, None, before, prompt_of(tool, call, id)))
                    .collect::<Result<Vec<_>, _>>()
            };
            let mut b = Boundary {
                first: curves("first")?,
                second: curves("second")?,
                fill: BoundaryFill::Curved,
                bases: vec![],
                skin: Some(skin_of(call, tool)),
                settled: true,
            };
            if has_bodies && b.needs_part() {
                b.bases = join();
            }
            Ok(Feature::Boundary(b))
        })(),
        // its edges round the hole, each meeting as its pick says (else as
        // Meets the surfaces says for all), through its guides; Velarium's
        "feature.velar" => (|| {
            let tool = &cad_tools::VELAR;
            let all = call.chosen(tool, "contact");
            let edges = call
                .input("edges")
                .iter()
                .map(|p| meeting_of(d, p, all, before, prompt_of(tool, call, "edges")))
                .collect::<Result<Vec<_>, _>>()?;
            let mut f = Fill {
                edges,
                velar: true,
                guides: call
                    .input("guides")
                    .iter()
                    .map(|g| guide_pick(d, &element_ref(g), before))
                    .collect::<Result<_, _>>()?,
                guide_joins: crate::calls::joins_of(call, "guides"),
                bases: vec![],
                preview: false,
                skin: Some(skin_of(call, tool)),
                // Relax's distance, the contract's where the call says none
                relax: call.switch("relax").then(|| {
                    let default = tool.params.iter().find(|p| p.id == "relax_within");
                    call.param("relax_within")
                        .or(default.map(|p| p.default))
                        .unwrap_or(0.5)
                        .abs()
                        .max(cad_features::LEAST_RELAX)
                }),
                settled: true,
            };
            if has_bodies && f.needs_part() {
                f.bases = join();
            }
            Ok(Feature::Fill(f))
        })(),
        "feature.projected_curve" => (|| {
            let sketches = call.input("sketches");
            if sketches.len() != 2 {
                return Err(refuse(words::A_PROJECTED_CURVE_TAKES_TWO_SKETCHES));
            }
            let mut ids = vec![];
            for s in sketches {
                let id = d.object_id(&s.object)?;
                let (id, _) = sketch_of(d, &d.name_of(id))
                    .map_err(|_| refuse(words::id_is_not_a_sketch(d.label_of(id))))?;
                ids.push(id);
            }
            if ids[0] == ids[1] {
                return Err(refuse(words::A_PROJECTED_CURVE_TAKES_TWO_DIFFERENT));
            }
            // an edit cannot take a sketch made after it
            if let Some(me) = before {
                let order = d.model.doc.order();
                let at = order.iter().position(|x| *x == me);
                for s in &ids {
                    if let (Some(at), Some(k)) = (at, order.iter().position(|x| x == s))
                        && k > at
                    {
                        return Err(refuse(words::label_of_comes_after_it(d.label_of(*s))));
                    }
                }
            }
            Ok(Feature::ProjectedCurve(ProjectedCurve { sketches: ids }))
        })(),
        "feature.bridge_curve" => (|| {
            let tool = &cad_tools::BRIDGE_CURVE;
            // an end: where it is, how it meets (its own choice), the face it
            // is tangent to, how far it runs on (its tension)
            let read_end = |at: &str, face: &str, tension: &str| -> Result<BridgeEnd, RpcError> {
                let p = call
                    .input(at)
                    .first()
                    .ok_or_else(|| refuse(words::PICK_WHERE_THE_CURVE_STARTS_AND))?;
                Ok(BridgeEnd {
                    at: guide_pick(d, &element_ref(p), before)?,
                    contact: contact_of(p.choice.as_deref()),
                    face: call
                        .input(face)
                        .first()
                        .map(|f| pick_of(d, &element_ref(f), before))
                        .transpose()?,
                    tension: tension_of(call, tool, tension),
                })
            };
            let mut b = Bridge {
                start: read_end("start", "start_face", "start_tension")?,
                end: read_end("end", "end_face", "end_tension")?,
                bases: vec![],
            };
            if has_bodies && b.needs_part() {
                b.bases = join();
            }
            Ok(Feature::Bridge(b))
        })(),
        _ => return None,
    })
}

/// Whether it is a surface saved before Velarium solved its kind, or before
/// its front was settled (`Fill::settled`), which keeps the build it had until
/// it is edited.
pub(crate) fn built_before(f: &Feature) -> bool {
    match f {
        Feature::Loft(l) => l.surface && l.skin.is_none(),
        Feature::Boundary(b) => b.skin.is_none() || !b.settled,
        Feature::Fill(x) => x.skin.is_none() || !x.settled,
        _ => false,
    }
}

/// A Velar made or edited for a tool's preview (the request's scope its
/// own) is solved coarse (`velarium.coarse`): marked so,
/// to be solved in full on commit ([`settle`]).
pub(crate) fn previewing(f: &mut Feature, scope: pf::Scope) {
    if let Feature::Fill(x) = f {
        x.preview = x.velar && scope == pf::Scope::Feature;
    }
}

/// The Velars a preview solved coarse, solved in full: their marks taken
/// off (in the transaction being committed, or as a file saved in one is
/// opened, `velarium.settle`); whether any was.
pub(crate) fn settle(m: &mut cad_model::Model<Feature>) -> bool {
    let marked: Vec<ObjectId> = m
        .doc
        .objects()
        .filter(|o| matches!(&o.data, Feature::Fill(x) if x.preview))
        .map(|o| o.id)
        .collect();
    for id in &marked {
        let _ = m.set(*id, |o| {
            if let Feature::Fill(x) = &mut o.data {
                x.preview = false;
            }
        });
    }
    !marked.is_empty()
}

/// What a feature of these kinds is called before its number, as the
/// kernel labels it (`builders.LABELS`, `curves.LABELS`).
pub(crate) fn label_base(f: &Feature) -> Option<&'static str> {
    Some(match f {
        Feature::Boundary(_) => "Boundary-Surface",
        Feature::Fill(x) if x.velar => "Velar",
        Feature::Fill(_) => "Surface-Fill",
        Feature::Knit(_) => "Surface-Knit",
        Feature::ProjectedCurve(_) => "Projected Curve",
        Feature::Bridge(_) => "Bridge Curve",
        _ => return None,
    })
}

/// Its object's name before its number, as the kernel names its lead.
pub(crate) fn object_name(f: &Feature) -> Option<&'static str> {
    Some(match f {
        Feature::Boundary(_) => "Boundary",
        Feature::Fill(x) if x.velar => "Velar",
        Feature::Fill(_) => "Fill",
        Feature::Knit(_) => "Knit",
        Feature::ProjectedCurve(_) => "ProjectedCurve",
        Feature::Bridge(_) => "BridgeCurve",
        _ => return None,
    })
}

/// Its undo step's name and its kind in a refusal (`_undo_name`).
pub(crate) fn kind_word(f: &Feature) -> Option<&'static str> {
    Some(match f {
        Feature::Boundary(_) => "Boundary Surface",
        Feature::Fill(x) if x.velar => "Velar",
        Feature::Fill(_) => "Fill Surface",
        Feature::Knit(_) => "Knit Surface",
        Feature::ProjectedCurve(_) => "Projected Curve",
        Feature::Bridge(_) => "Bridge Curve",
        _ => return None,
    })
}

/// Whether an edit may make `was` a `now` in place: a fill Velarium's and
/// back (`builders.kind_family`).
pub(crate) fn same_family(was: &str, now: &str) -> bool {
    matches!(
        (was, now),
        ("Fill Surface", "Velar") | ("Velar", "Fill Surface")
    )
}

/// The sketches it is made of, absorbed under it in the tree and hidden
/// (the kernel's `_sketches_of`: every sketch it links).
pub(crate) fn sketches(f: &Feature) -> Option<Vec<ObjectId>> {
    Some(match f {
        Feature::Boundary(b) => b.sketches(),
        Feature::Fill(x) => x.sketches(),
        Feature::ProjectedCurve(p) => p.sketches.clone(),
        Feature::Knit(_) | Feature::Bridge(_) => vec![],
        _ => return None,
    })
}

/// The rows it is built from (`part::uses`): its picks' bodies' and
/// sketches' rows, the bodies it knits.
pub(crate) fn uses(f: &Feature) -> Option<(Vec<ObjectId>, Vec<ObjectId>)> {
    // (bodies, other objects)
    let picks = |ps: Vec<&Pick>| {
        let mut bodies = vec![];
        let mut others = vec![];
        for p in ps {
            match p {
                Pick::Element { target } => bodies.push(target.body),
                p => others.extend(p.links()),
            }
        }
        (bodies, others)
    };
    Some(match f {
        Feature::Boundary(b) => picks(b.curves().map(|c| &c.curve).collect()),
        Feature::Fill(x) => picks(x.edges.iter().map(|e| &e.curve).chain(&x.guides).collect()),
        Feature::Knit(k) => (k.bodies.clone(), vec![]),
        Feature::ProjectedCurve(p) => (vec![], p.sketches.clone()),
        Feature::Bridge(b) => (vec![], b.sketches()),
        _ => return None,
    })
}

/// `{gap:.2g}`, as the kernel says how far a fill passes off a guide.
fn two_figures(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return format!("{x}");
    }
    let e = x.abs().log10().floor() as i32;
    if !(-5..2).contains(&e) {
        let m = x / 10f64.powi(e);
        let s = format!("{m:.1}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        return format!("{s}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs());
    }
    let decimals = (1 - e).max(0) as usize;
    let s = format!("{x:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

/// How far off a guide a Velar's fill may pass before the app says so,
/// mm (`handlers/feature.py` GUIDE_MISS).
const GUIDE_MISS: f64 = 1e-2;

/// An edge's points as a boundary's, a fill's or a knit's pick lights
/// (`features::lit_edge`).
fn lit(s: &cad_occt::Shape, e: u32) -> Vec<[f64; 3]> {
    crate::features::lit_edge(s, e)
}

/// What each body's edges read as (`seam_split_edges`), each asked once for all
/// a feature's picks.
pub(crate) type Rims = std::collections::HashMap<ObjectId, Vec<u32>>;

/// A pick's points where it is now, before feature `id`: its edge lit (a rim a
/// seam splits all of it, as the view draws it and the build takes it), or the
/// point it is.
pub(crate) fn points_of(d: &Doc, id: ObjectId, p: &Pick, rims: &mut Rims) -> Vec<[f64; 3]> {
    match p {
        Pick::Curve { sketch, tag } => match d.results.ok(*sketch).and_then(|b| b.wires()) {
            Some(w) => w
                .index_of(Kind::Edge, cad_features::curve_edge_id(sketch.0, *tag))
                .map(|e| lit(&w.shape, e))
                .unwrap_or_default(),
            None => vec![],
        },
        Pick::Element { target } if target.kind() == Kind::Edge => {
            let t = found(d, id, target);
            let bodies = d.bodies(Upto::Before(id));
            match bodies.get(t.body) {
                Some(b) => cad_topo::resolve(&t.reference, &b.shape)
                    .one()
                    .map(|e| {
                        let shape = &b.shape.shape;
                        let reads_as = rims.entry(b.id).or_insert_with(|| {
                            cad_occt::sketch::seam_split_edges(shape).unwrap_or_default()
                        });
                        let lead = reads_as.get(e as usize - 1);
                        let split = reads_as.iter().filter(|r| Some(*r) == lead).count() > 1;
                        split
                            .then(|| {
                                cad_features::drawn_edge(
                                    shape,
                                    e,
                                    reads_as,
                                    crate::features::DRAWN_DEFLECTION,
                                )
                            })
                            .flatten()
                            .unwrap_or_else(|| lit(shape, e))
                    })
                    .unwrap_or_default(),
                None => vec![],
            }
        }
        Pick::Curve3d {
            curve,
            edge: Some(r),
        } => match curve_shape(d, *curve) {
            Some(s) => cad_topo::resolve(r, s)
                .one()
                .map(|e| lit(&s.shape, e))
                .unwrap_or_default(),
            None => vec![],
        },
        p => point_now(d, id, p).into_iter().collect(),
    }
}

/// How near a surface must run to a curve it was asked to meet, mm: further
/// is a problem on its row.
const MET_WITHIN: f64 = 1e-2;

/// How far a surface asked to be Tangent or Curvature to the face beside a
/// curve may turn from it, degrees: further is a problem on its row.
const TANGENT_WITHIN: f64 = 1.0;

/// What a curve came to, as its row says it: the note under it, and what is
/// wrong with it where it came out far off what was asked,
/// with how far is allowed. "It" is the row's curve.
fn met_words(m: &Met) -> (Option<cad_words::Text>, Option<cad_words::Text>) {
    if m.between {
        return (Some(words::PASSED_THROUGH.into()), None);
    }
    // filled across where no edge is
    if let Some(f) = m.free {
        return (
            Some(words::runs_free_from_its_end(&match f {
                f if f >= 10.0 => format!("{f:.0}"),
                f => two_figures(f),
            })),
            None,
        );
    }
    if m.no_face {
        return (None, Some(words::NO_FACE_BESIDE_IT_IT_CAN.into()));
    }
    if m.gap > MET_WITHIN {
        return (
            None,
            Some(words::the_surface_misses_it_by_up(
                two_figures(m.gap),
                MET_WITHIN,
            )),
        );
    }
    let degrees = |a: f64| {
        if a < 0.01 {
            "0.01".to_owned()
        } else {
            two_figures(a)
        }
    };
    match (m.asked, m.angle) {
        (Contact::Contact, _) | (_, None) => (None, None),
        (Contact::Tangent | Contact::Curvature, Some(a)) if a > TANGENT_WITHIN => (
            None,
            Some(words::the_surface_turns_up_to_from(
                two_figures(a),
                TANGENT_WITHIN,
            )),
        ),
        (Contact::Tangent, Some(a)) => (Some(words::tangent_within_a(degrees(a))), None),
        (Contact::Curvature, Some(a)) => (
            Some(match m.curvature {
                Some(k) => words::tangent_within_a_curvature_within_max(
                    degrees(a),
                    two_figures(k.max(1e-5)),
                ),
                None => words::tangent_within_a(degrees(a)),
            }),
            None,
        ),
    }
}

/// A Boundary's curves or a Fill's edges and guides as the app names and
/// lights them (`_boundary_placed`): each pick in its spec's order, named
/// as it is now, with where it is; a Velar's guide it does not reach, or
/// passes off, saying so.
fn placed(d: &Doc, id: ObjectId, base: Option<ObjectId>, f: &Feature) -> Vec<pf::PlacedRef> {
    let (picks, guides): (Vec<&Pick>, Vec<&Pick>) = match f {
        Feature::Boundary(b) => (b.curves().map(|c| &c.curve).collect(), vec![]),
        Feature::Fill(x) => (
            x.edges.iter().map(|e| &e.curve).collect(),
            x.guides.iter().collect(),
        ),
        Feature::Loft(l) => (
            l.profiles
                .iter()
                .filter_map(|p| match p {
                    cad_features::Profile::Curve(m) => Some(&m.curve),
                    _ => None,
                })
                .collect(),
            vec![],
        ),
        _ => return vec![],
    };
    let (gaps, met): (&[Option<f64>], &[Met]) = match d.results.ok(id).map(|b| &**b) {
        Some(Built::Solid { gaps, met, .. }) => (gaps, met),
        _ => (&[], &[]),
    };
    // a Loft's rows are its profiles'; its curves the ones that have one
    let met_of: Vec<Option<&Met>> = match f {
        Feature::Loft(l) => l
            .profiles
            .iter()
            .enumerate()
            .filter(|(_, p)| matches!(p, cad_features::Profile::Curve(_)))
            .map(|(k, _)| met.get(k))
            .collect(),
        _ => (0..picks.len()).map(|k| met.get(k)).collect(),
    };
    let velar = matches!(f, Feature::Fill(x) if x.velar);
    // a preview is solved coarse: how far it passes off a guide is not
    // said of it (`_guide_problem`)
    let preview = matches!(f, Feature::Fill(x) if x.preview);
    // relaxed, a guide is passed near on purpose: how near
    // is said of it, never a problem
    let relaxed = match f {
        Feature::Fill(x) => x.relax,
        _ => None,
    };
    let mut out = vec![];
    let mut rims = Rims::new();
    for (k, p) in picks.iter().enumerate() {
        let told = met_of.get(k).copied().flatten();
        let (said, problem) = told.map_or((None, None), met_words);
        out.push(pf::PlacedRef {
            element: ref_of(d, id, base, p),
            points: points_of(d, id, p, &mut rims),
            problem,
            label: None,
            body: None,
            met: said,
            joined: told.is_some_and(|m| m.joined),
            section: told.and_then(|m| m.section),
            tension: told.and_then(|m| m.end).map(|e| pf::TensionAt {
                last: e.last,
                arrow: e.pull.map(|p| pf::TensionArrow {
                    at: p.at,
                    way: p.way,
                    reach: p.reach,
                }),
                no_face: e.no_face,
            }),
        });
    }
    // which guide each is part of, as the build read them, or reads them where
    // it failed
    let failed = match d.results.ok(id) {
        Some(_) => vec![],
        None if velar => crate::features::guides_read(d, id, f),
        None => vec![],
    };
    for (k, p) in guides.iter().enumerate() {
        let read = match d.results.ok(id) {
            Some(_) => met.get(picks.len() + k),
            None => failed.get(k),
        };
        let (problem, met) = if velar && k < gaps.len() {
            match gaps[k] {
                None => (Some(words::OUT_OF_REACH.into()), None),
                // further than Relax's distance: the guides cannot all come
                // that near, and it says so
                Some(g)
                    if !preview && relaxed.is_some_and(|w| g > w + (0.05 * w).max(GUIDE_MISS)) =>
                {
                    let w = relaxed.unwrap_or_default();
                    (
                        Some(words::passes_within_g_mm_not_w(
                            two_figures(g),
                            two_figures(w),
                        )),
                        None,
                    )
                }
                Some(g) if g > GUIDE_MISS && !preview && relaxed.is_some() => {
                    (None, Some(words::passes_within_g_mm(two_figures(g))))
                }
                Some(g) if g > GUIDE_MISS && !preview => {
                    (Some(words::missed_by_g_mm(two_figures(g))), None)
                }
                Some(_) => (None, None),
            }
        } else {
            (None, None)
        };
        out.push(pf::PlacedRef {
            element: ref_of(d, id, base, p),
            points: points_of(d, id, p, &mut rims),
            problem,
            label: None,
            body: None,
            met,
            joined: read.is_some_and(|m| m.joined),
            section: read.and_then(|m| m.section),
            tension: None,
        });
    }
    out
}

/// A surface Loft's curve rows as the app names and lights them, what each came
/// to.
pub(crate) fn loft_rows(d: &Doc, id: ObjectId, f: &Feature) -> Vec<pf::PlacedRef> {
    placed(d, id, f.base(), f)
}

/// A knit's open edges, where its surfaces do not meet, with where they
/// are (`builders.knit_open_edges`): none when they close a volume.
fn open_edges(d: &Doc, id: ObjectId) -> Vec<pf::PlacedRef> {
    let Some(Built::Solid { tool: Some(t), .. }) = d.results.ok(id).map(|b| &**b) else {
        return vec![];
    };
    cad_features::open_edges(t)
        .into_iter()
        .map(|e| pf::PlacedRef {
            element: pf::ElementRef {
                object: d.name_of(id),
                element: ElementName::new(ElementKind::Edge, e),
            },
            points: lit(&t.shape, e),
            problem: None,
            label: None,
            body: None,
            met: None,
            joined: false,
            section: None,
            tension: None,
        })
        .collect()
}

/// A feature's handle (where, and which way), and what it was given as
/// the app lights it.
pub(crate) type Lit = (Option<[f64; 3]>, Option<[f64; 3]>, Vec<pf::PlacedRef>);

/// What these features give the app of each build and edit: where their
/// handle is (the middle of what they made, a Projected Curve's first
/// edge's middle and its way there), what they were given as the app
/// lights it, a knit's open edges.
pub(crate) fn handle(d: &Doc, id: ObjectId, f: &Feature) -> Option<Lit> {
    let base = f.base();
    Some(match f {
        Feature::Boundary(_) | Feature::Fill(_) => (
            tool_centre(d, id),
            Some([0.0, 0.0, 1.0]),
            placed(d, id, base, f),
        ),

        Feature::Knit(_) => (tool_centre(d, id), Some([0.0, 0.0, 1.0]), open_edges(d, id)),
        Feature::ProjectedCurve(_) | Feature::Bridge(_) => {
            // its first edge's middle and its way there (`curves.describe`:
            // the tangent at the middle, here across the middle's
            // neighbours a hundredth of the edge each side)
            let first = curve_shape(d, id).and_then(|c| {
                let pts = c.shape.edge_points(1, 101).ok()?;
                let mid = *pts.get(50)?;
                let (a, b) = (pts.get(49)?, pts.get(51)?);
                let along = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let n = (along[0].powi(2) + along[1].powi(2) + along[2].powi(2)).sqrt();
                Some((mid, (n > 1e-12).then(|| along.map(|x| x / n))))
            });
            match first {
                Some((mid, axis)) => (Some(mid), axis.or(Some([0.0, 0.0, 1.0])), vec![]),
                None => (Some([0.0; 3]), Some([0.0, 0.0, 1.0]), vec![]),
            }
        }
        _ => return None,
    })
}

/// Its call as it makes it again now (`feature.get`): each pick as the
/// part before it names it.
pub(crate) fn call_from(d: &Doc, id: ObjectId, f: &Feature) -> Option<pf::ToolCall> {
    let base = f.base();
    let rows = |ms: &[Meeting]| {
        ms.iter()
            .map(|m| row_pick(d, id, base, m))
            .collect::<Vec<_>>()
    };
    Some(match f {
        Feature::Boundary(b) => with_skin(
            ToolCall::of(&cad_tools::BOUNDARY)
                .with_picks("first", rows(&b.first))
                .with_picks("second", rows(&b.second)),
            b.skin,
        ),
        Feature::Fill(x) => {
            let c = ToolCall::of(&cad_tools::VELAR)
                .with_picks("edges", rows(&x.edges))
                .with_picks(
                    "guides",
                    crate::calls::with_joins(
                        x.guides
                            .iter()
                            .map(|g| PickRef::from(&ref_of(d, id, base, g))),
                        &x.guide_joins,
                    ),
                );
            // said only when on, so a Velar made before reads as it did
            let c = match x.relax {
                Some(within) => c
                    .with_switch("relax", true)
                    .with_param("relax_within", within),
                None => c,
            };
            with_skin(c, x.skin)
        }
        Feature::Knit(k) => {
            // each by the name the part before it gives it
            let before = d.bodies(Upto::Before(id));
            let bodies: Vec<ObjectName> = k
                .bodies
                .iter()
                .map(|b| match before.get(*b) {
                    Some(body) => crate::part::body_name(&d.model.doc, before.iter(), body),
                    None => crate::part::body_id_name(&d.model.doc, *b),
                })
                .collect();
            ToolCall::of(&cad_tools::KNIT)
                .with_picks("surfaces", bodies.into_iter().map(PickRef::whole))
                .with_choice("knit_result", if k.solid { "solid" } else { "surface" })
        }
        Feature::ProjectedCurve(p) => ToolCall::of(&cad_tools::PROJECTED_CURVE).with_picks(
            "sketches",
            p.sketches.iter().map(|s| PickRef::whole(d.name_of(*s))),
        ),
        Feature::Bridge(b) => {
            // an end: where it is, how it meets as its own choice
            let at = |e: &BridgeEnd| {
                [PickRef {
                    choice: Some(contact_word(e.contact).to_owned()),
                    ..PickRef::from(&ref_of(d, id, base, &e.at))
                }]
            };
            let face = |e: &BridgeEnd| {
                e.face
                    .iter()
                    .map(|f| PickRef::from(&ref_of(d, id, base, f)))
                    .collect::<Vec<_>>()
            };
            ToolCall::of(&cad_tools::BRIDGE_CURVE)
                .with_picks("start", at(&b.start))
                .with_picks("start_face", face(&b.start))
                .with_param("start_tension", b.start.tension)
                .with_picks("end", at(&b.end))
                .with_picks("end_face", face(&b.end))
                .with_param("end_tension", b.end.tension)
        }
        _ => return None,
    })
}

/// The part's curves no body holds, before the bar (`Part.curves`): each
/// Projected Curve built, shown or hidden as the engine keeps it.
pub(crate) fn curves(d: &Doc) -> Vec<RefCurve> {
    let order = d.model.doc.order();
    order[..d.at_bar().min(order.len())]
        .iter()
        .filter(|id| curve_shape(d, **id).is_some())
        .filter_map(|id| d.model.doc.get(*id))
        .map(|o| RefCurve {
            name: ObjectName(o.name.clone()),
            label: o.label.clone(),
            visible: o.visible,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::two_figures;

    #[test]
    fn gaps_are_said_to_two_figures_as_python_says_them() {
        for (x, want) in [
            (0.05, "0.05"),
            (0.012345, "0.012"),
            (1.5, "1.5"),
            (26.4, "26"),
            (0.1, "0.1"),
            (123.4, "1.2e+02"),
            (2.0, "2"),
        ] {
            assert_eq!(two_figures(x), want, "{x}");
        }
    }
}
