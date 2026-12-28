//! Tool calls: a feature
//! read from its tool's call by input, param and option id, and written
//! back as one for `feature.get`. One shape for every tool: what a pick
//! means is `cad-features`' `resolve`, what a call holds the
//! contract's (`cad_tools`). Every tool is read so: a call is the only way a feature is asked for.

use crate::Doc;
use crate::doc::PART;
use crate::features::{
    bodies_of, body_named, body_or_pattern, edge_ref, face_ref, faces_picked, flat_frame,
    guide_pick, operation_of, pick_of, profile_from, ref_of, sketch_of,
};
use crate::part::Upto;
use crate::refuse;
use cad_core::ids::ElementKind;
use cad_core::ids::ObjectName;
use cad_features::{
    BodyMotion, Chamfer, CircularPattern, Combine, CombineOp, DeleteBody, Direction, Draft, End,
    Extrude, Feature, Fillet, Hole, HoleAt, HoleEnd, HoleFit, HoleKind, Knit, LinearPattern, Loft,
    Mirror, MirrorOf, MoveBodies, Operation, Pick, ReliefKind, Revolve, RevolveEnd, ScaleAbout,
    ScaleBodies, Shell, Sweep, Taper, Thin, ThinSide, World,
};
use cad_model::ObjectId;
use cad_protocol::envelope::RpcError;
use cad_protocol::methods::feature as pf;
use cad_protocol::methods::feature::{OptValue, PickRef, ToolCall};
use cad_words::engine::calls as words;

/// The element a pick names, as the readers of picks take it.
pub(crate) fn element_ref(p: &PickRef) -> pf::ElementRef {
    pf::ElementRef {
        object: p.object.clone(),
        element: p.element.clone(),
    }
}

/// A pick of `r`, as a call carries it.
pub(crate) fn pick_ref(r: &pf::ElementRef) -> PickRef {
    PickRef {
        object: r.object.clone(),
        element: r.element.clone(),
        ..PickRef::default()
    }
}

/// A number the call must send.
fn needed(call: &ToolCall, id: &str) -> Result<f64, RpcError> {
    call.param(id)
        .ok_or_else(|| refuse(words::it_needs_its_id_type_one(id)))
}

/// `call` as `tool` is now, refused, naming it, where it carries what the
/// tool does not have (`ToolCall::current`).
pub(crate) fn current(call: ToolCall, tool: &cad_tools::Tool) -> Result<ToolCall, RpcError> {
    fn listed<'a>(ids: impl Iterator<Item = &'a str>) -> (u32, String) {
        let ids: Vec<&str> = ids.collect();
        (ids.len() as u32, ids.join(", "))
    }
    call.current(tool).map_err(|stray| {
        refuse(match stray {
            pf::Stray::Input(id) => {
                let (count, ids) = listed(tool.inputs.iter().map(|i| i.id));
                words::tool_has_no_input(count, id, ids, tool.title)
            }
            pf::Stray::Param(id) => {
                let (count, ids) = listed(tool.params.iter().map(|p| p.id));
                words::tool_has_no_number(count, id, ids, tool.title)
            }
            pf::Stray::Option(id) => {
                let (count, ids) = listed(tool.options.iter().map(|o| o.id));
                words::tool_has_no_option(count, id, ids, tool.title)
            }
            pf::Stray::Value(id, value) => {
                let ids = tool.options.iter().find(|o| o.id == id).map(|o| &o.kind);
                let ids = match ids {
                    Some(cad_tools::OptKind::OneOf { choices, .. }) => {
                        listed(choices.iter().map(|c| c.id)).1
                    }
                    Some(cad_tools::OptKind::Switch { .. }) => "true, false".to_owned(),
                    _ => String::new(),
                };
                words::tool_option_takes(id, ids, tool.title, value)
            }
        })
    })
}

/// [`current`] of a feature's tool; one no contract has is refused as it is
/// read.
pub(crate) fn current_feature(call: ToolCall) -> Result<ToolCall, RpcError> {
    match cad_tools::started_by(&call.tool) {
        Some(tool) => current(call, tool),
        None => Ok(call),
    }
}

/// The feature a call makes, for a feature at its timeline place
/// (`before`: the feature it replaces; `join`, the bodies a join there
/// builds on); none for a tool this engine does not build.
pub(crate) fn feature_of(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Option<Result<Feature, RpcError>> {
    Some(match call.tool.as_str() {
        "feature.fillet" => fillet(d, call, before, has_bodies, join),
        "feature.knit" => knit(d, call, before, join),
        "feature.delete_body" => delete_body(d, call, before, has_bodies, join),
        "feature.shell" => shell(d, call, before, has_bodies),
        "feature.draft" => draft(d, call, before, has_bodies),
        "feature.combine" => combine(d, call, before, has_bodies, join),
        "feature.mirror" => mirror(d, call, before, has_bodies, join),
        "feature.linear_pattern" => linear_pattern(d, call, before, has_bodies, join),
        "feature.circular_pattern" => circular_pattern(d, call, before, has_bodies, join),
        "feature.move_bodies" => move_bodies(d, call, before, has_bodies, join),
        "feature.scale" => scale(d, call, before, has_bodies, join),
        "feature.hole" => hole(d, call, before, has_bodies, join),
        "feature.extrude" => extrude(d, call, before, has_bodies, join),
        "feature.loft" => loft(d, call, before, has_bodies, join),
        "feature.revolve" => revolve(d, call, before, has_bodies, join),
        "feature.sweep" => sweep(d, call, before, has_bodies, join),
        // a reference plane, axis or point
        "feature.plane" | "feature.axis" | "feature.point" => datum(d, call, before),
        // Cut and the surface tools on bodies, sheet
        // metal
        _ => {
            return crate::surfaceops::feature_of_call(d, call, before, has_bodies, join)
                .or_else(|| crate::sheets::feature_of_call(d, call, before, join))
                .or_else(|| crate::surfaces::feature_of_call(d, call, before, has_bodies, join));
        }
    })
}

/// The bodies input `id` names, by the names the part before the feature
/// gives them (a body by its object), each once.
fn bodies(
    d: &Doc,
    call: &ToolCall,
    id: &str,
    before: Option<ObjectId>,
) -> Result<Vec<ObjectId>, RpcError> {
    let all = bodies_of(d, &ObjectName(PART.into()), before)?;
    let mut ids: Vec<ObjectId> = vec![];
    for p in call.input(id) {
        let b = body_named(d, &all, &p.object)?;
        if !ids.contains(&b) {
            ids.push(b);
        }
    }
    Ok(ids)
}

/// The bodies a call leaves alone (`ToolCall::apart`), by
/// the names the part before the feature gives them; a name no body has
/// there is passed over.
fn apart(d: &Doc, call: &ToolCall, before: Option<ObjectId>) -> Vec<ObjectId> {
    if call.apart.is_empty() {
        return vec![];
    }
    let Ok(all) = bodies_of(d, &ObjectName(PART.into()), before) else {
        return vec![];
    };
    call.apart
        .iter()
        .filter_map(|n| body_named(d, &all, n).ok())
        .collect()
}

/// The bodies a call is limited to (its input `only`),
/// by the names the part before the feature gives them. One the feature is
/// limited to already that is gone from there is kept, for its build to pass
/// over: left out, the last of them would let it reach every body.
pub(crate) fn only(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
) -> Result<Vec<ObjectId>, RpcError> {
    if call.input("only").is_empty() {
        return Ok(vec![]);
    }
    let all = bodies_of(d, &ObjectName(PART.into()), before)?;
    let doc = &d.model.doc;
    let kept = before
        .and_then(|id| doc.get(id))
        .map_or(&[][..], |o| o.data.only());
    let mut ids = vec![];
    for p in call.input("only") {
        let gone = || {
            let named = |b: &&ObjectId| crate::part::body_id_name(doc, **b) == p.object;
            kept.iter().find(named).copied()
        };
        let id = match body_named(d, &all, &p.object) {
            Ok(id) => id,
            Err(e) => gone().ok_or(e)?,
        };
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Knit Surface: surfaces joined into one body, a solid where they close
/// and its Result asks for one.
fn knit(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    if call.input("surfaces").is_empty() {
        return Err(refuse(words::PICK_THE_SURFACES_TO_KNIT));
    }
    Ok(Feature::Knit(Knit {
        bodies: bodies(d, call, "surfaces", before)?,
        solid: call.chosen(&cad_tools::KNIT, "knit_result") == Some("solid"),
        bases: join(),
    }))
}

/// Delete Body: the bodies taken out of the part, each named as it was
/// picked once it is gone.
fn delete_body(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    if !has_bodies {
        return Err(refuse(words::THERE_ARE_NO_BODIES_TO_DELETE));
    }
    let ids = bodies(d, call, "bodies", before)?;
    if ids.is_empty() {
        return Err(refuse(words::PICK_THE_BODIES_TO_DELETE));
    }
    let all = bodies_of(d, &ObjectName(PART.into()), before)?;
    // what each is called as picked: its name once it is gone
    let namer = crate::bodies::Namer::new(d);
    let labels = ids
        .iter()
        .map(|b| {
            all.get(*b)
                .map_or_else(|| crate::bodies::label_of(d, *b), |x| namer.label(x))
        })
        .collect();
    Ok(Feature::DeleteBody(DeleteBody {
        bases: join(),
        bodies: ids,
        labels,
    }))
}

/// A profile as a call picks it, before it is made lasting
/// (`features::profile_from`): a sketch whole or some of its regions (a
/// point inside each, sketch mm), a flat face, or a loft's curve row.
pub(crate) enum Picked<'a> {
    Sketch {
        sketch: ObjectName,
        regions: Vec<[f64; 2]>,
    },
    Face(&'a PickRef),
    Curve(&'a PickRef),
    /// Curves picked as one profile: its rows, read as
    /// chains as a loft's sections are.
    Curves(Vec<&'a PickRef>),
}

/// A profile input's picks as the profile they name: a sketch whole, its
/// regions (each by a point inside it), a flat face, or curves (a sketch's,
/// a 3D sketch's, a Projected Curve's, a body's edges).
pub(crate) fn profile<'a>(call: &'a ToolCall, id: &str) -> Option<Picked<'a>> {
    let picks = call.input(id);
    let first = picks.first()?;
    if first.element.as_str().is_empty() {
        return Some(Picked::Sketch {
            sketch: first.object.clone(),
            regions: vec![],
        });
    }
    if first.inside.is_some() {
        return Some(Picked::Sketch {
            sketch: first.object.clone(),
            regions: picks.iter().filter_map(|p| p.inside).collect(),
        });
    }
    // a face (one: the first); with curves beside it, each read as a curve,
    // the face refused as none
    let face = |p: &PickRef| p.element.kind() == Some(ElementKind::Face);
    if picks.iter().all(face) {
        return Some(Picked::Face(first));
    }
    Some(Picked::Curves(picks.iter().collect()))
}

/// Input `id`'s one direction, if it has one (an extrude of curves in no
/// plane).
fn direction(
    d: &Doc,
    call: &ToolCall,
    id: &str,
    before: Option<ObjectId>,
) -> Result<Option<Pick>, RpcError> {
    one(call, id).map(|r| pick_of(d, &r, before)).transpose()
}

/// A profile as what is made takes it: a surface takes a sketch's curves,
/// whole, the regions picked for a solid left out (as the app sent them).
fn as_made(p: Picked<'_>, surface: bool) -> Picked<'_> {
    match p {
        Picked::Sketch { sketch, .. } if surface => Picked::Sketch {
            sketch,
            regions: vec![],
        },
        p => p,
    }
}

/// A profile as a call's picks (`profile`, read back): a sketch whole, its
/// regions by a point inside each, a face as the part before feature `id`
/// names it (a curve, a loft's: its edge or sketch curve alone).
pub(crate) fn profile_picks(
    d: &Doc,
    id: ObjectId,
    base: Option<ObjectId>,
    p: &cad_features::Profile,
) -> Vec<PickRef> {
    use cad_features::Profile;
    match p {
        Profile::Sketch(s) => vec![PickRef::whole(d.name_of(*s))],
        // each where it is now, found again by the curves round it
        Profile::Regions {
            sketch,
            regions,
            bounds,
        } => crate::features::regions_held(d, *sketch, regions, bounds)
            .iter()
            .enumerate()
            .map(|(i, at)| PickRef {
                inside: Some(*at),
                ..PickRef::of(d.name_of(*sketch), &format!("Region{}", i + 1))
            })
            .collect(),
        Profile::Face { face } => vec![PickRef::from(&ref_of(d, id, base, face))],
        Profile::Curve(m) => vec![PickRef::from(&ref_of(d, id, base, &m.curve))],
        // each curve as its row, joined as it was said
        Profile::Curves { rows, .. } => rows
            .iter()
            .map(|m| crate::surfaces::row_pick(d, id, base, m))
            .collect(),
    }
}

/// Input `id`'s picks, as the readers of picks take them.
fn refs(call: &ToolCall, id: &str) -> Vec<pf::ElementRef> {
    call.input(id).iter().map(element_ref).collect()
}

/// What input `id`'s picks say of each and the one before it, one a pick
/// (`PickRef::joined`); empty where none says anything, as a
/// feature saved before keeps it.
pub(crate) fn joins_of(call: &ToolCall, id: &str) -> Vec<Option<bool>> {
    let joins: Vec<Option<bool>> = call.input(id).iter().map(|p| p.joined).collect();
    if joins.iter().all(Option::is_none) {
        vec![]
    } else {
        joins
    }
}

/// Input `id`'s picks with what each says of it and the one before it
/// (`joins_of`, read back).
pub(crate) fn with_joins(
    picks: impl IntoIterator<Item = PickRef>,
    joins: &[Option<bool>],
) -> Vec<PickRef> {
    picks
        .into_iter()
        .enumerate()
        .map(|(k, p)| PickRef {
            joined: joins.get(k).copied().flatten(),
            ..p
        })
        .collect()
}

/// Input `id`'s one pick, if it has one.
fn one(call: &ToolCall, id: &str) -> Option<pf::ElementRef> {
    call.input(id).first().map(element_ref)
}

/// Shell: a solid hollowed to walls `thickness` thick, its `faces` left
/// open, the walls inward or outward (`walls`).
fn shell(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
) -> Result<Feature, RpcError> {
    if !has_bodies {
        return Err(refuse(words::THERE_IS_NO_SOLID_TO_SHELL));
    }
    let (faces, base) = faces_picked(d, &refs(call, "faces"), before, words::TO_OPEN)?;
    // the faces kept solid, and those the walls follow: on
    // the body it opens, each pick refused by its own place
    let more = |input: &str, what| -> Result<Vec<cad_features::Target>, RpcError> {
        let picked = refs(call, input);
        let mut out: Vec<cad_features::Target> = vec![];
        for (k, r) in picked.iter().enumerate() {
            let (t, _) = face_ref(d, r, before, what).map_err(|e| crate::of_pick(e, input, k))?;
            if t.body != faces[0].body {
                return Err(crate::of_pick(
                    refuse(words::PICK_FACES_OF_THE_BODY_IT_OPENS),
                    input,
                    k,
                ));
            }
            if !out.contains(&t) {
                out.push(t);
            }
        }
        Ok(out)
    };
    let solid = more("solid", words::TO_KEEP_SOLID)?;
    let follow = more("follow", words::FOR_THE_WALLS_TO_FOLLOW)?;
    Ok(Feature::Shell(Shell {
        base,
        faces,
        thickness: needed(call, "thickness")?,
        outward: call.chosen(&cad_tools::SHELL, "walls") == Some("outward"),
        solid,
        follow,
    }))
}

/// Draft: faces leant by `angle` from where they meet the `neutral`
/// plane; a negative angle leans them the other way (Reverse, the
/// contract's way for it).
fn draft(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
) -> Result<Feature, RpcError> {
    if !has_bodies {
        return Err(refuse(words::THERE_IS_NO_SOLID_TO_DRAFT));
    }
    let (faces, base) = faces_picked(d, &refs(call, "faces"), before, words::TO_DRAFT)?;
    let neutral = one(call, "neutral").ok_or_else(|| refuse(words::PICK_THE_NEUTRAL_PLANE))?;
    let neutral = match pick_of(d, &neutral, before)? {
        // a face of the draft's own preview: the face it was
        Pick::Element { .. } if neutral.object == d.name_of(before.unwrap_or(ObjectId(0))) => {
            Pick::Element {
                target: face_ref(d, &neutral, before, words::FOR_THE_NEUTRAL_PLANE)?.0,
            }
        }
        p => p,
    };
    let angle = needed(call, "angle")?;
    Ok(Feature::Draft(Draft {
        base,
        faces,
        neutral,
        angle: angle.abs(),
        reversed: angle < 0.0,
        // a neutral face of another body: rechain finds what left it
        neutral_base: None,
    }))
}

/// Combine: bodies added to, subtracted from or held in common with its
/// main body.
fn combine(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    if !has_bodies {
        return Err(refuse(words::THERE_ARE_NO_BODIES_TO_COMBINE));
    }
    let all = bodies_of(d, &ObjectName(PART.into()), before)?;
    let main = call
        .input("main")
        .first()
        .ok_or_else(|| refuse(words::PICK_THE_MAIN_BODY))?;
    let main = Pick::Body {
        // a pattern here is refused by the build, saying so
        body: body_or_pattern(d, &all, &main.object)?,
    };
    let bodies = call
        .input("bodies")
        .iter()
        .map(|b| body_or_pattern(d, &all, &b.object).map(|body| Pick::Body { body }))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Feature::Combine(Combine {
        bases: join(),
        operation: match call.chosen(&cad_tools::COMBINE, "combine") {
            Some("subtract") => CombineOp::Subtract,
            Some("common") => CombineOp::Common,
            _ => CombineOp::Add,
        },
        main,
        bodies,
    }))
}

/// Mirror: features or bodies (`of`) copied about a plane, bodies merged
/// into what they touch or not.
fn mirror(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    if !has_bodies {
        return Err(refuse(words::THERE_IS_NOTHING_TO_MIRROR));
    }
    let of = copies_of(d, call, &cad_tools::MIRROR, before)?;
    let plane = one(call, "plane").ok_or_else(|| refuse(words::PICK_THE_PLANE_TO_MIRROR_ABOUT))?;
    Ok(Feature::Mirror(Mirror {
        bases: join(),
        of,
        plane: pick_of(d, &plane, before)?,
        merge: call.is_on(&cad_tools::MIRROR, "merge"),
        only: only(d, call, before)?,
    }))
}

/// What a mirror or a pattern copies (`of`): its features, or its bodies.
fn copies_of(
    d: &Doc,
    call: &ToolCall,
    tool: &cad_tools::Tool,
    before: Option<ObjectId>,
) -> Result<MirrorOf, RpcError> {
    Ok(match call.chosen(tool, "of") {
        Some("bodies") => {
            let all = bodies_of(d, &ObjectName(PART.into()), before)?;
            MirrorOf::Bodies {
                bodies: call
                    .input("bodies")
                    .iter()
                    .map(|b| body_or_pattern(d, &all, &b.object).map(|body| Pick::Body { body }))
                    .collect::<Result<Vec<_>, _>>()?,
            }
        }
        _ => MirrorOf::Features {
            features: call
                .input("features")
                .iter()
                .map(|f| d.object_id(&f.object))
                .collect::<Result<Vec<_>, _>>()?,
        },
    })
}

/// A count a call sends, a whole number (one too few is the build's to
/// refuse, in its words); `none` where it sends none.
fn count(call: &ToolCall, id: &str, none: u32) -> u32 {
    call.param(id).map_or(none, |v| v.round().max(0.0) as u32)
}

/// The copies a pattern leaves out (`skip`, each by its place along each
/// direction, "i,j"), those it has (`n`) and never the original.
fn skipped(call: &ToolCall, n: [u32; 2]) -> Vec<[u32; 2]> {
    call.input("skip")
        .iter()
        .filter_map(|p| {
            let (i, j) = p.element.as_str().split_once(',')?;
            Some([i.parse().ok()?, j.parse().ok()?])
        })
        .filter(|&[i, j]| i < n[0] && j < n[1] && [i, j] != [0, 0])
        .collect()
}

/// Linear Pattern: copies along a direction, `spacing` apart (its sign
/// the way), and along Direction 2 where it is on.
fn linear_pattern(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    if !has_bodies {
        return Err(refuse(words::THERE_IS_NOTHING_TO_COPY));
    }
    let tool = &cad_tools::LINEAR_PATTERN;
    let direction = |input: &str, spacing: &str, n: &str, why: cad_words::Msg| {
        let r = one(call, input).ok_or_else(|| refuse(why))?;
        let s = needed(call, spacing)?;
        Ok::<_, RpcError>(Direction {
            direction: pick_of(d, &r, before)?,
            spacing: s.abs(),
            count: count(call, n, 1),
            reversed: s < 0.0,
        })
    };
    let first = direction("direction", "spacing", "count", words::PICK_THE_DIRECTION)?;
    let second = if call.is_on(tool, "second") {
        Some(direction(
            "direction2",
            "spacing2",
            "count2",
            words::PICK_DIRECTION_2,
        )?)
    } else {
        None
    };
    let n = [first.count, second.as_ref().map_or(1, |s| s.count)];
    Ok(Feature::LinearPattern(LinearPattern {
        bases: join(),
        of: copies_of(d, call, tool, before)?,
        first,
        second,
        skip: skipped(call, n),
        only: only(d, call, before)?,
    }))
}

/// Circular Pattern: `count` copies round an axis over `angle` (its sign
/// the way), shared out or between neighbours (`equal`).
fn circular_pattern(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    if !has_bodies {
        return Err(refuse(words::THERE_IS_NOTHING_TO_COPY));
    }
    let tool = &cad_tools::CIRCULAR_PATTERN;
    let axis = one(call, "axis").ok_or_else(|| refuse(words::PICK_THE_AXIS))?;
    let n = count(call, "count", 2);
    let angle = call.param("angle").unwrap_or(360.0);
    Ok(Feature::CircularPattern(CircularPattern {
        bases: join(),
        of: copies_of(d, call, tool, before)?,
        axis: pick_of(d, &axis, before)?,
        count: n,
        angle: angle.abs(),
        equal: call.is_on(tool, "equal"),
        reversed: angle < 0.0,
        skip: skipped(call, [n, 1]).iter().map(|s| s[0]).collect(),
        only: only(d, call, before)?,
    }))
}

/// A line's two points as a call gives them (`from_x` to `to_z`, mm):
/// Freestyle Rotate's and Scale's clicks.
fn line_of_call(call: &ToolCall) -> [[f64; 3]; 2] {
    let n = |id: &str| call.param(id).unwrap_or(0.0);
    [
        [n("from_x"), n("from_y"), n("from_z")],
        [n("to_x"), n("to_y"), n("to_z")],
    ]
}

/// Move/Copy Bodies: bodies moved (or copied, `count` times) by ΔX, ΔY
/// and ΔZ (then turned, where it says), along a direction, from one point
/// to another, or round an axis.
fn move_bodies(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    if !has_bodies {
        return Err(refuse(words::THERE_ARE_NO_BODIES_TO_MOVE));
    }
    let tool = &cad_tools::MOVE_BODIES;
    // faces and edges of one body moved on it
    let faces = if call.is_on(tool, "move_faces") {
        face_targets(d, call, before, words::THE_FACES_AND_EDGES_TO_MOVE)?
    } else {
        vec![]
    };
    let all = bodies_of(d, &ObjectName(PART.into()), before)?;
    let bodies = if faces.is_empty() {
        call.input("bodies")
            .iter()
            .map(|b| body_or_pattern(d, &all, &b.object).map(|body| Pick::Body { body }))
            .collect::<Result<Vec<_>, _>>()?
    } else {
        vec![]
    };
    if bodies.is_empty() && faces.is_empty() {
        return Err(refuse(words::PICK_THE_BODIES_TO_MOVE_OR));
    }
    let pick = |id: &str, why: cad_words::Msg| -> Result<Pick, RpcError> {
        match one(call, id) {
            Some(r) => pick_of(d, &r, before),
            None => Err(refuse(why)),
        }
    };
    let some = |id: &str| one(call, id).map(|r| pick_of(d, &r, before)).transpose();
    let number = |id: &str| call.param(id).unwrap_or(0.0);
    // Orientation Plane: the plane picked's X, Y and normal
    let frame = if call.chosen(tool, "orientation") == Some("plane") {
        some("frame")?
    } else {
        None
    };
    let motion = match call.chosen(tool, "how") {
        Some("along") => BodyMotion::Along {
            along: pick("along", words::PICK_WHAT_IT_MOVES_ALONG_AN)?,
            distance: number("distance"),
        },
        Some("point_to_point") => BodyMotion::PointToPoint {
            from: pick("from", words::PICK_THE_POINT_IT_MOVES_FROM)?,
            to: pick("to", words::PICK_THE_POINT_IT_MOVES_TO)?,
        },
        Some("rotate") => {
            let about = call.chosen(tool, "about");
            BodyMotion::Rotate {
                axis: if about == Some("axis") {
                    some("axis")?
                } else {
                    None
                },
                about: match about {
                    Some("x") => World::X,
                    Some("y") => World::Y,
                    _ => World::Z,
                },
                centre: if about == Some("axis") {
                    None
                } else {
                    some("centre")?
                },
                angle: number("angle"),
                frame: frame.clone(),
                // where it turns among the bodies; the origin as before
                pivot: match call.chosen(tool, "pivot") {
                    Some("origin") => None,
                    Some("median") => Some(cad_features::Pivot::Median),
                    Some("active") => Some(cad_features::Pivot::Active),
                    _ => Some(cad_features::Pivot::Bbox),
                },
                // the line through two points clicked (Freestyle Rotate)
                line: (about == Some("line")).then(|| line_of_call(call)),
            }
        }
        _ => {
            let turns = call.is_on(tool, "turn_after");
            BodyMotion::Translate {
                by: [number("dx"), number("dy"), number("dz")],
                axis: if turns { some("turn_axis")? } else { None },
                angle: if turns { number("turn") } else { 0.0 },
                frame,
            }
        }
    };
    let copy = call.is_on(tool, "copy") && faces.is_empty();
    Ok(Feature::MoveBodies(MoveBodies {
        bases: join(),
        bodies,
        faces,
        motion,
        copy,
        count: if copy { count(call, "count", 1) } else { 1 },
    }))
}

/// The faces and edges a Move/Copy or a Scale moves on their body, as the part before it has them: all on one body.
fn face_targets(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    what: cad_words::Msg,
) -> Result<Vec<cad_features::Target>, RpcError> {
    let mut out: Vec<cad_features::Target> = vec![];
    for p in call.input("faces") {
        let r = pf::ElementRef {
            object: p.object.clone(),
            element: p.element.clone(),
        };
        let (t, _) = crate::surfaceops::element_before(
            d,
            &r,
            before,
            &[cad_topo::Kind::Face, cad_topo::Kind::Edge],
            what,
        )?;
        if out.first().is_some_and(|o| o.body != t.body) {
            return Err(refuse(words::PICK_FACES_AND_EDGES_OF_ONE));
        }
        if !out.contains(&t) {
            out.push(t);
        }
    }
    if out.is_empty() {
        return Err(refuse(words::pick_what(what)));
    }
    Ok(out)
}

/// Scale: the bodies, what they scale about, and by
/// what: one factor every way, or X, Y and Z apart.
fn scale(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    if !has_bodies {
        return Err(refuse(words::THERE_ARE_NO_BODIES_TO_SCALE));
    }
    let tool = &cad_tools::SCALE;
    // faces and edges of one body scaled on it
    let faces = if call.is_on(tool, "move_faces") {
        face_targets(d, call, before, words::THE_FACES_AND_EDGES_TO_SCALE)?
    } else {
        vec![]
    };
    let all = bodies_of(d, &ObjectName(PART.into()), before)?;
    let bodies = if faces.is_empty() {
        call.input("bodies")
            .iter()
            .map(|b| body_or_pattern(d, &all, &b.object).map(|body| Pick::Body { body }))
            .collect::<Result<Vec<_>, _>>()?
    } else {
        vec![]
    };
    if bodies.is_empty() && faces.is_empty() {
        return Err(refuse(words::PICK_THE_BODIES_TO_SCALE));
    }
    let about = match call.chosen(tool, "scale_about") {
        Some("origin") => ScaleAbout::Origin,
        Some("bbox") => ScaleAbout::Bbox,
        Some("median") => ScaleAbout::Median,
        Some("active") => ScaleAbout::Active,
        Some("point") => match one(call, "point") {
            Some(r) => ScaleAbout::Point {
                point: pick_of(d, &r, before)?,
            },
            None => return Err(refuse(words::PICK_THE_POINT_IT_SCALES_ABOUT)),
        },
        // Freestyle Scale's two points
        Some("line") => {
            let [from, to] = line_of_call(call);
            ScaleAbout::Line { from, to }
        }
        _ => ScaleAbout::Centroid,
    };
    let uniform = call.is_on(tool, "uniform");
    // X, Y and Z along the plane picked
    let frame = match one(call, "frame") {
        Some(r) if !uniform && call.chosen(tool, "orientation") == Some("plane") => {
            Some(pick_of(d, &r, before)?)
        }
        _ => None,
    };
    let factors = if uniform {
        [needed(call, "factor")?, 1.0, 1.0]
    } else {
        [needed(call, "x")?, needed(call, "y")?, needed(call, "z")?]
    };
    Ok(Feature::Scale(ScaleBodies {
        bases: join(),
        bodies,
        faces,
        about,
        uniform,
        factors,
        frame,
    }))
}

/// What a solid tool makes, as its Result, wall, Operation and Merge
/// result say (Extrude, Revolve, Sweep, Loft): whether a surface, its thin
/// wall, its operation (none chosen: Auto) and whether it merges.
struct Makes {
    surface: bool,
    thin: Option<Thin>,
    operation: pf::Operation,
    merge: bool,
}

fn makes(call: &ToolCall, tool: &cad_tools::Tool) -> Result<Makes, RpcError> {
    let result = call.chosen(tool, "result");
    let thin = match result {
        Some("thin") => Some(Thin {
            thickness: needed(call, "thickness")?,
            side: match call.chosen(tool, "thin_side") {
                Some("inside") => ThinSide::Inside,
                Some("mid_plane") => ThinSide::MidPlane,
                _ => ThinSide::Outside,
            },
        }),
        _ => None,
    };
    Ok(Makes {
        surface: result == Some("surface"),
        thin,
        operation: match call.chosen(tool, "operation") {
            Some("add") => pf::Operation::Add,
            Some("cut") => pf::Operation::Cut,
            _ => pf::Operation::Auto,
        },
        merge: call.is_on(tool, "merge"),
    })
}

/// Extrude (its end conditions): a profile along
/// its normal to its end, Direction 2 the other way to its own, its sides
/// drafted, what it makes as its Result says.
fn extrude(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    let tool = &cad_tools::EXTRUDE;
    let m = makes(call, tool)?;
    let profile =
        profile(call, "profile").ok_or_else(|| refuse(words::PICK_THE_PROFILE_TO_EXTRUDE))?;
    let end = extrude_end(d, call, before, false)?;
    let second = if call.is_on(tool, "second") && !matches!(end, End::MidPlane { .. }) {
        Some(extrude_end(d, call, before, true)?)
    } else {
        None
    };
    let taper = |on: &str, angle: &str, outward: &str| {
        call.is_on(tool, on).then(|| Taper {
            angle: call.param(angle).unwrap_or(5.0).abs(),
            outward: call.is_on(tool, outward),
        })
    };
    let prompt = crate::surfaces::prompt_of(tool, call, "profile");
    let mut profile = profile_from(d, &as_made(profile, m.surface), before, prompt)?;
    // the way it goes, unless square to its profile: curves
    // keep theirs with them (they may lie in no plane), any other profile
    // its own
    let mut way = direction(d, call, "direction", before)?;
    if let cad_features::Profile::Curves { along, .. } = &mut profile {
        *along = way.take();
    }
    // where it starts
    let start = match call.chosen(tool, "start") {
        Some("offset") => cad_features::Start::Offset {
            distance: call.param("start_offset").unwrap_or(0.0),
        },
        Some("plane") => cad_features::Start::Plane {
            plane: pick_of(
                d,
                &one(call, "start_plane").ok_or_else(|| {
                    refuse(cad_words::Text::from(words::PICK_THE_PLANE_IT_STARTS_ON))
                })?,
                before,
            )?,
        },
        _ => cad_features::Start::Sketch,
    };
    let mut x = Extrude {
        apart: apart(d, call, before),
        only: only(d, call, before)?,
        profile,
        bases: vec![],
        operation: operation_of(m.operation),
        end,
        draft: taper("draft", "draft", "draft_outward"),
        second_draft: if second.is_some() {
            taper("draft2", "draft2", "draft2_outward")
        } else {
            None
        },
        second,
        thin: m.thin,
        merge: m.merge,
        surface: m.surface,
        flip: call.is_on(tool, "flip"),
        direction: way,
        start,
    };
    // merging into what it meets, cutting, deciding which, or ending at
    // what is there, it reads the whole part: a join; else a body of its
    // own (a surface always, reading the part only for where it ends or a
    // face it sweeps)
    let joins = if x.surface {
        x.operation = Operation::Add;
        x.needs_part()
    } else {
        m.merge || m.operation != pf::Operation::Add || x.needs_part()
    };
    if has_bodies && joins {
        x.bases = join();
    }
    Ok(Feature::Extrude(x))
}

/// An extrude's end as its call says it: Direction 1's distance (or
/// offset) signed the way it goes, the ends past a distance reading only
/// its sign; Direction 2's the other way, its sign not read; what an end
/// stops at picked.
fn extrude_end(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    second: bool,
) -> Result<End, RpcError> {
    let tool = &cad_tools::EXTRUDE;
    let [end, distance, offset, past, point, face, body] = if second {
        [
            "end2",
            "second",
            "second_offset",
            "offset_past2",
            "end2_point",
            "end2_face",
            "end2_body",
        ]
    } else {
        [
            "end",
            "distance",
            "offset",
            "offset_past",
            "end_point",
            "end_face",
            "end_body",
        ]
    };
    let word = call.chosen(tool, end).unwrap_or("blind");
    let way = call.param(if word == "offset_from_surface" {
        offset
    } else {
        distance
    });
    let reversed = !second && way.is_some_and(|v| v < 0.0);
    let picked = |id: &str, missing: cad_words::Msg| one(call, id).ok_or_else(|| refuse(missing));
    Ok(match word {
        "mid_plane" if !second => End::MidPlane {
            length: needed(call, distance)?,
        },
        "through_all" => End::ThroughAll { reversed },
        "up_to_next" => End::UpToNext { reversed },
        "up_to_vertex" => End::UpToVertex {
            vertex: pick_of(
                d,
                &picked(point, words::PICK_THE_VERTEX_IT_ENDS_AT)?,
                before,
            )?,
            reversed,
        },
        "up_to_surface" => End::UpToSurface {
            face: pick_of(d, &picked(face, words::PICK_THE_FACE_IT_ENDS_AT)?, before)?,
            reversed,
        },
        "offset_from_surface" => End::OffsetFromSurface {
            face: pick_of(d, &picked(face, words::PICK_THE_FACE_IT_ENDS_AT)?, before)?,
            offset: way.unwrap_or(5.0).abs(),
            past: call.is_on(tool, past),
            reversed,
        },
        "up_to_body" => {
            let named = picked(body, words::PICK_THE_BODY_IT_ENDS_AT)?.object;
            let bodies = bodies_of(d, &ObjectName(PART.into()), before)?;
            End::UpToBody {
                body: Pick::Body {
                    body: body_named(d, &bodies, &named)?,
                },
                reversed,
            }
        }
        _ => {
            let length = needed(call, distance)?;
            End::Blind {
                length: if second { length.abs() } else { length },
            }
        }
    })
}

/// An extrude's end as its call's choice, params and picks (`extrude_end`,
/// read back), what it stops at as the part before feature `id` names it:
/// a way past a distance as the distance's sign.
pub(crate) fn extrude_end_call(
    c: ToolCall,
    e: &End,
    second: bool,
    pick: &dyn Fn(&Pick) -> pf::ElementRef,
) -> ToolCall {
    let ids = |first: &'static str, other: &'static str| if second { other } else { first };
    let end = ids("end", "end2");
    let distance = ids("distance", "second");
    let way = |reversed: bool| if reversed && !second { -10.0 } else { 10.0 };
    // the ends past a distance: their way the distance's sign
    let past_a_distance = |c: ToolCall, word: &str, reversed: bool| {
        let c = c.with_choice(end, word);
        if second {
            c
        } else {
            c.with_param(distance, way(reversed))
        }
    };
    match e {
        End::Blind { length } => c.with_choice(end, "blind").with_param(distance, *length),
        End::MidPlane { length } => c
            .with_choice(end, "mid_plane")
            .with_param(distance, *length),
        End::ThroughAll { reversed } => past_a_distance(c, "through_all", *reversed),
        End::UpToNext { reversed } => past_a_distance(c, "up_to_next", *reversed),
        End::UpToVertex { vertex, reversed } => past_a_distance(c, "up_to_vertex", *reversed)
            .with_picks(
                ids("end_point", "end2_point"),
                [PickRef::from(&pick(vertex))],
            ),
        End::UpToSurface { face, reversed } => past_a_distance(c, "up_to_surface", *reversed)
            .with_picks(ids("end_face", "end2_face"), [PickRef::from(&pick(face))]),
        End::UpToBody { body, reversed } => past_a_distance(c, "up_to_body", *reversed).with_picks(
            ids("end_body", "end2_body"),
            [PickRef::whole(pick(body).object)],
        ),
        End::OffsetFromSurface {
            face,
            offset,
            past,
            reversed,
        } => c
            .with_choice(end, "offset_from_surface")
            .with_param(
                ids("offset", "second_offset"),
                offset.abs() * if *reversed && !second { -1.0 } else { 1.0 },
            )
            .with_switch(ids("offset_past", "offset_past2"), *past)
            .with_picks(ids("end_face", "end2_face"), [PickRef::from(&pick(face))]),
    }
}

/// Loft: through its sections in order, guided by curves, what it makes as
/// its Result says; a surface's ends meet at their tension (Velarium's
/// skin: a call's surface is always Velarium's, an older one keeping its
/// build until it is edited).
fn loft(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    let tool = &cad_tools::LOFT;
    let m = makes(call, tool)?;
    let mut l = Loft {
        apart: apart(d, call, before),
        only: only(d, call, before)?,
        profiles: sections(call, "profiles")
            .iter()
            .map(|p| {
                profile_from(
                    d,
                    p,
                    before,
                    crate::surfaces::prompt_of(tool, call, "profiles"),
                )
            })
            .collect::<Result<Vec<_>, _>>()?,
        bases: vec![],
        // Auto adds (the kernel's `build_loft`)
        operation: match m.operation {
            pf::Operation::Cut if !m.surface => Operation::Cut,
            _ => Operation::Add,
        },
        surface: m.surface,
        ruled: call.is_on(tool, "ruled"),
        closed: call.is_on(tool, "closed"),
        thin: m.thin,
        guides: refs(call, "guides")
            .iter()
            .map(|g| guide_pick(d, g, before))
            .collect::<Result<Vec<_>, _>>()?,
        guide_joins: joins_of(call, "guides"),
        merge: m.merge,
        skin: m.surface.then(|| crate::surfaces::skin_of(call, tool)),
    };
    let joins = if l.surface {
        l.needs_part()
    } else {
        m.merge || l.operation == Operation::Cut || l.needs_part()
    };
    if has_bodies && joins {
        l.bases = join();
    }
    Ok(Feature::Loft(l))
}

/// Input `id`'s picks as sections, in order: a sketch whole, its regions
/// (one section of all a sketch's regions picked, by a point inside each),
/// a face, or a curve (an edge or a sketch curve: its rows running on from
/// one another, each meeting as its pick says).
fn sections<'a>(call: &'a ToolCall, id: &str) -> Vec<Picked<'a>> {
    let mut out: Vec<Picked<'a>> = vec![];
    for p in call.input(id) {
        if let Some(at) = p.inside {
            match out
                .iter_mut()
                .find(|x| matches!(x, Picked::Sketch { sketch, .. } if *sketch == p.object))
            {
                Some(Picked::Sketch { regions, .. }) => regions.push(at),
                _ => out.push(Picked::Sketch {
                    sketch: p.object.clone(),
                    regions: vec![at],
                }),
            }
        } else if p.element.as_str().is_empty() {
            out.push(Picked::Sketch {
                sketch: p.object.clone(),
                regions: vec![],
            });
        } else if p.element.kind() == Some(ElementKind::Face) {
            out.push(Picked::Face(p));
        } else {
            out.push(Picked::Curve(p));
        }
    }
    out
}

/// A section as its picks (`sections`, read back): a curve as its row.
pub(crate) fn section_picks(
    d: &Doc,
    id: ObjectId,
    base: Option<ObjectId>,
    p: &cad_features::Profile,
) -> Vec<PickRef> {
    match p {
        cad_features::Profile::Curve(m) => vec![crate::surfaces::row_pick(d, id, base, m)],
        p => profile_picks(d, id, base, p),
    }
}

/// Revolve: a profile turned about an axis, one way, both ways half the
/// angle, or two ways each its own angle.
fn revolve(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    let tool = &cad_tools::REVOLVE;
    let m = makes(call, tool)?;
    let profile =
        profile(call, "profile").ok_or_else(|| refuse(words::PICK_THE_PROFILE_TO_TURN))?;
    let prompt = crate::surfaces::prompt_of(tool, call, "profile");
    let profile = profile_from(d, &as_made(profile, m.surface), before, prompt)?;
    let angle = needed(call, "angle")?;
    let end = match call.chosen(tool, "end") {
        Some("mid_plane") => RevolveEnd::MidPlane { angle },
        Some("two_directions") => RevolveEnd::TwoDirections {
            angle,
            second: needed(call, "second")?,
        },
        _ => RevolveEnd::Blind { angle },
    };
    // a surface is a body of its own, reading the part only for a face
    // whose edges it turns; an axis on a body (an edge, a face: the
    // kernel's line_of) reads the part too, Merge off or not
    let axis = one(call, "axis").ok_or_else(|| refuse(words::PICK_THE_AXIS_TO_TURN_ABOUT))?;
    let axis = pick_of(d, &axis, before)?;
    let reads = profile.reads_bodies() || matches!(axis, Pick::Element { .. });
    let joins = has_bodies
        && if m.surface {
            reads
        } else {
            m.merge || m.operation != pf::Operation::Add || reads
        };
    Ok(Feature::Revolve(Revolve {
        apart: apart(d, call, before),
        only: only(d, call, before)?,
        profile,
        bases: if joins { join() } else { vec![] },
        axis,
        operation: if m.surface {
            Operation::Add
        } else {
            operation_of(m.operation)
        },
        end,
        thin: m.thin,
        merge: m.merge,
        surface: m.surface,
    }))
}

/// Sweep: a profile carried along a path, square to it or turning as it
/// turns (`twist`).
fn sweep(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    let tool = &cad_tools::SWEEP;
    let m = makes(call, tool)?;
    let profile =
        profile(call, "profile").ok_or_else(|| refuse(words::PICK_THE_PROFILE_TO_SWEEP))?;
    let mut x = Sweep {
        apart: apart(d, call, before),
        only: only(d, call, before)?,
        profile: profile_from(
            d,
            &as_made(profile, m.surface),
            before,
            crate::surfaces::prompt_of(tool, call, "profile"),
        )?,
        path: refs(call, "path")
            .iter()
            .map(|p| guide_pick(d, p, before))
            .collect::<Result<Vec<_>, _>>()?,
        bases: vec![],
        frenet: call.chosen(tool, "twist") == Some("natural"),
        // Auto adds (the kernel's `build_sweep`)
        operation: match m.operation {
            pf::Operation::Cut if !m.surface => Operation::Cut,
            _ => Operation::Add,
        },
        thin: m.thin,
        surface: m.surface,
        merge: m.merge,
    };
    let joins = if x.surface {
        x.needs_part()
    } else {
        m.merge || x.operation == Operation::Cut || x.needs_part()
    };
    if has_bodies && joins {
        x.bases = join();
    }
    Ok(Feature::Sweep(x))
}

/// A reference plane, axis or point: placed by its method (an option, or
/// what its first pick inferred) on its method's references; a plane's
/// offset or angle.
fn datum(d: &Doc, call: &ToolCall, before: Option<ObjectId>) -> Result<Feature, RpcError> {
    use cad_features::attach::Method;
    let (method, input, value) = match call.tool.as_str() {
        "feature.plane" => {
            let m: cad_features::PlaneMethod =
                word(call.chosen(&cad_tools::REF_PLANE, "plane_method"))
                    .unwrap_or(cad_features::PlaneMethod::Offset);
            // (none sent: 0, its references refused first where they do not
            // fit)
            let value = match m {
                cad_features::PlaneMethod::Offset => call.param("offset").unwrap_or(0.0),
                cad_features::PlaneMethod::Angle => call.param("angle").unwrap_or(0.0),
                _ => 0.0,
            };
            (Method::Plane(m), "refs", value)
        }
        "feature.axis" => {
            let m: cad_features::AxisMethod =
                word(call.chosen(&cad_tools::REF_AXIS, "axis_method"))
                    .unwrap_or(cad_features::AxisMethod::Line);
            let input = match m {
                cad_features::AxisMethod::Line => "line",
                cad_features::AxisMethod::TwoPlanes => "planes",
                cad_features::AxisMethod::Cylinder => "round",
                cad_features::AxisMethod::TwoPoints => "points",
            };
            (Method::Axis(m), input, 0.0)
        }
        _ => {
            let m: cad_features::PointMethod =
                word(call.chosen(&cad_tools::REF_POINT, "point_method"))
                    .unwrap_or(cad_features::PointMethod::Vertex);
            let input = match m {
                cad_features::PointMethod::Vertex => "vertex",
                cad_features::PointMethod::ArcCentre => "arc",
                cad_features::PointMethod::FaceCentre => "face",
            };
            (Method::Point(m), input, 0.0)
        }
    };
    crate::refgeom::datum_of(d, method, &refs(call, input), value, before)
}

/// The face a hole's places are on, where they are on one (a hole's
/// positions planned on it, `hole_positions::plan`).
pub(crate) fn hole_face(call: &ToolCall) -> Option<pf::ElementRef> {
    (call.tool == cad_tools::HOLE.id)
        .then(|| call.input("positions").first())
        .flatten()
        .filter(|p| !p.element.as_str().is_empty())
        .map(element_ref)
}

/// A word of a call as one of the engine's named values (its serde name:
/// a reference plane's, axis's or point's method).
fn word<T: serde::de::DeserializeOwned>(w: Option<&str>) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(w?.to_owned())).ok()
}

/// Hole Wizard: holes of an ISO metric size at a sketch's points or at
/// places on one flat face, blind (`depth`) or through all.
fn hole(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    if !has_bodies {
        return Err(refuse(words::NO_SOLID_BODY_IS_UNDER_THE));
    }
    let tool = &cad_tools::HOLE;
    let size = call.chosen(tool, "size").unwrap_or("M6");
    if cad_features::thread(size).is_none() {
        return Err(refuse(words::size_is_not_an_iso_metric(size)));
    }
    let upto = match before {
        Some(f) => Upto::Before(f),
        None => Upto::Bar,
    };
    let positions = call.input("positions");
    let at = match positions.first() {
        None => return Err(refuse(words::CLICK_ON_THE_FACE_WHERE_EACH)),
        Some(p) if p.element.as_str().is_empty() => HoleAt::Sketch {
            sketch: sketch_of(d, &p.object)?.0,
        },
        Some(first) => {
            let face = element_ref(first);
            if !matches!(face.element.parse(), Some((ElementKind::Face, _))) {
                return Err(refuse(words::PICK_THE_FACE_THE_HOLES_GO));
            }
            let points: Vec<[f64; 3]> = positions.iter().filter_map(|p| p.at).collect();
            if points.is_empty() {
                return Err(refuse(words::CLICK_ON_THE_FACE_WHERE_EACH));
            }
            // picked on the part, or on the hole's own preview (the face it
            // was)
            let (face, _) = face_ref(d, &face, before, words::THE_HOLES_GO_ON)?;
            let frame =
                flat_frame(d, &face, upto).ok_or_else(|| refuse(words::HOLES_GO_ON_A_FLAT_FACE))?;
            HoleAt::Face {
                face,
                points: points
                    .iter()
                    .map(|p| cad_features::in_frame(&frame, *p))
                    .collect(),
            }
        }
    };
    Ok(Feature::Hole(Hole {
        bases: join(),
        at,
        kind: match call.chosen(tool, "hole") {
            Some("counterbore") => HoleKind::Counterbore,
            Some("countersink") => HoleKind::Countersink,
            Some("tapped") => HoleKind::Tapped,
            _ => HoleKind::Simple,
        },
        size: size.to_owned(),
        fit: match call.chosen(tool, "fit") {
            Some("close") => HoleFit::Close,
            Some("loose") => HoleFit::Loose,
            _ => HoleFit::Normal,
        },
        end: match call.chosen(tool, "end") {
            Some("blind") => HoleEnd::Blind {
                depth: needed(call, "depth")?,
            },
            _ => HoleEnd::ThroughAll,
        },
        only: only(d, call, before)?,
    }))
}

/// What a mirror or a pattern copies, as its call carries it: bodies as the
/// part before it names them (`pick`), features by their objects.
pub(crate) fn copies_call(
    c: ToolCall,
    d: &Doc,
    of: &MirrorOf,
    pick: &dyn Fn(&Pick) -> pf::ElementRef,
) -> ToolCall {
    match of {
        MirrorOf::Bodies { bodies } => c.with_choice("of", "bodies").with_picks(
            "bodies",
            bodies.iter().map(|b| PickRef::whole(pick(b).object)),
        ),
        MirrorOf::Features { features } => c.with_choice("of", "features").with_picks(
            "features",
            features.iter().map(|f| PickRef::whole(d.name_of(*f))),
        ),
    }
}

/// A named value as its word (`serde`'s, a choice's id).
pub(crate) fn said(v: serde_json::Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

/// What a solid tool makes, as its call's Result, wall, Operation and
/// Merge result (`makes`, read back).
pub(crate) fn makes_call(
    c: ToolCall,
    surface: bool,
    thin: &Option<Thin>,
    operation: pf::Operation,
    merge: bool,
) -> ToolCall {
    let result = match (surface, thin) {
        (true, _) => "surface",
        (false, Some(_)) => "thin",
        (false, None) => "solid",
    };
    let c = c.with_choice("result", result).with_switch("merge", merge);
    let c = match operation {
        pf::Operation::Add => c.with_choice("operation", "add"),
        pf::Operation::Cut => c.with_choice("operation", "cut"),
        pf::Operation::Auto => c,
    };
    match thin {
        Some(w) => c.with_param("thickness", w.thickness).with_choice(
            "thin_side",
            match w.side {
                ThinSide::Outside => "outside",
                ThinSide::Inside => "inside",
                ThinSide::MidPlane => "mid_plane",
            },
        ),
        None => c,
    }
}

/// A relief's kind as its choice's id.
pub(crate) fn relief_word(r: ReliefKind) -> &'static str {
    match r {
        ReliefKind::Rectangular => "rectangular",
        ReliefKind::Obround => "obround",
        ReliefKind::Tear => "tear",
    }
}

/// A copy a pattern leaves out, by its place along each direction.
pub(crate) fn instance(i: u32, j: u32) -> PickRef {
    PickRef::of(ObjectName(String::new()), &format!("{i},{j}"))
}

/// Fillet and Chamfer (one contract, its `type` choosing): edges of one
/// body, rounded by `radius` or bevelled by `size`, a chamfer's second
/// distance (`second`) or its angle (`angle`).
fn fillet(
    d: &Doc,
    call: &ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    let chamfer = call.chosen(&cad_tools::FILLET, "type") == Some("chamfer");
    let edges = call.input("edges");
    if !has_bodies {
        return Err(refuse(if chamfer {
            words::THERE_IS_NO_SOLID_TO_CHAMFER
        } else {
            words::THERE_IS_NO_SOLID_TO_ROUND
        }));
    }
    if edges.is_empty() {
        return Err(refuse(if chamfer {
            words::IT_CHAMFERS_NO_EDGES_PICK_SOME
        } else {
            words::IT_ROUNDS_NO_EDGES_PICK_SOME
        }));
    }
    let picked = edges
        .iter()
        .map(|p| edge_ref(d, &element_ref(p), before))
        .collect::<Result<Vec<_>, _>>()?;
    // edges on several bodies: each rounded on its own, the feature a join
    // built on the whole part before it
    let (base, bases) = match picked.iter().any(|(e, _)| e.body != picked[0].0.body) {
        false => (picked[0].1, vec![]),
        true => {
            let bases = join();
            let Some(&last) = bases.last() else {
                return Err(refuse(words::THE_PART_HAS_NOTHING_BUILT_YET));
            };
            (last, bases)
        }
    };
    let edges = picked.into_iter().map(|(e, _)| e).collect();
    if !chamfer {
        return Ok(Feature::Fillet(Fillet {
            base,
            bases,
            edges,
            radius: needed(call, "radius")?,
            radii: vec![],
        }));
    }
    let (second, angle) = match call.chosen(&cad_tools::FILLET, "chamfer_type") {
        Some("two_distances") => (Some(needed(call, "second")?), false),
        Some("angle") => (Some(needed(call, "angle")?), true),
        _ => (None, false),
    };
    Ok(Feature::Chamfer(Chamfer {
        base,
        bases,
        edges,
        size: needed(call, "size")?,
        second,
        angle,
    }))
}

/// A feature as its tool's call, for `feature.get`: its picks as `refs`
/// names them now (on the part before it). None for a tool not moved yet.
pub(crate) fn call_of(f: &Feature, refs: &[pf::PlacedRef]) -> Option<ToolCall> {
    let edges = || refs.iter().map(|r| pick_ref(&r.element)).collect();
    Some(match f {
        Feature::Fillet(x) => {
            let mut c = ToolCall::of(&cad_tools::FILLET);
            c.inputs.insert("edges".into(), edges());
            c.options
                .insert("type".into(), OptValue::Choice("fillet".into()));
            c.params.insert("radius".into(), x.radius);
            c
        }
        Feature::Chamfer(x) => {
            let mut c = ToolCall::of(&cad_tools::FILLET);
            c.inputs.insert("edges".into(), edges());
            c.options
                .insert("type".into(), OptValue::Choice("chamfer".into()));
            c.params.insert("size".into(), x.size);
            let kind = match (x.second, x.angle) {
                (Some(a), true) => {
                    c.params.insert("angle".into(), a);
                    "angle"
                }
                (Some(s), false) => {
                    c.params.insert("second".into(), s);
                    "two_distances"
                }
                (None, _) => "equal",
            };
            c.options
                .insert("chamfer_type".into(), OptValue::Choice(kind.into()));
            c
        }
        _ => return None,
    })
}

/// A feature's expressions, by the feature's paths, as its call's param
/// ids (what `feature.get` answers with a call).
pub(crate) fn params_of(
    f: &Feature,
    expressions: &pf::Expressions,
    call: &ToolCall,
) -> pf::Expressions {
    call.params
        .keys()
        .filter_map(|param| {
            let text = expressions.get(f.path_of(param)?)?;
            Some((param.clone(), text.clone()))
        })
        .collect()
}

/// A call's expressions, by param id, as the paths of the feature it makes
/// (`Model::bind` takes those). Which number a param is, the feature says
/// (`Feature::path_of`): nothing here lists them.
pub(crate) fn paths(
    f: &Feature,
    call: &ToolCall,
    expressions: &pf::Expressions,
) -> Result<pf::Expressions, RpcError> {
    expressions
        .iter()
        // of a distance under an end that is none, only the way it goes is
        // read: there is nothing for a variable to drive
        .filter(|(param, _)| !f.only_a_way(param))
        .map(|(param, text)| match f.path_of(param) {
            Some(path) => Ok((path.to_owned(), text.clone())),
            None => Err(refuse(words::its_param_cannot_follow_a_variable(
                // as its panel names it, never by its id
                cad_tools::ALL
                    .iter()
                    .find(|t| t.id == call.tool)
                    .and_then(|t| t.params.iter().find(|p| p.id == param))
                    .map_or_else(
                        || cad_words::Text::verbatim(param.clone()),
                        |p| p.label.into(),
                    ),
            ))),
        })
        .collect()
}

/// Each of input `id`'s picks' place in the feature `call` makes: a loft's
/// regions of one sketch are one section, where the first of them is
/// (`sections`); else where the call has it.
pub(crate) fn places(call: &ToolCall, id: &str) -> Vec<usize> {
    let picks = call.input(id);
    let mut order: Vec<usize> = (0..picks.len()).collect();
    if call.tool == cad_tools::LOFT.id && id == "profiles" {
        order.sort_by_key(|&k| {
            let of_it = |p: &PickRef| p.inside.is_some() && p.object == picks[k].object;
            let section = picks[k]
                .inside
                .and_then(|_| picks.iter().position(of_it))
                .unwrap_or(k);
            (section, k)
        });
    }
    let mut places = vec![0; picks.len()];
    for (place, k) in order.into_iter().enumerate() {
        places[k] = place;
    }
    places
}

/// What the engine says of each pick of `call`: per input, a verdict a pick in the call's
/// order. Lost where the part before the feature no longer has it
/// (`lost`, `feature.get`'s); refused where the build could not use it
/// (`refused`, the failed build's, by input and place; else a reference's
/// problem, by what it names); else used.
pub(crate) fn verdicts(
    call: &ToolCall,
    refs: &[pf::PlacedRef],
    lost: &[pf::PlacedRef],
    refused: &[cad_model::Refused],
    changed: &[pf::ElementRef],
) -> pf::Verdicts {
    use cad_tools::{Verdict, messages};
    call.inputs
        .iter()
        .map(|(id, picks)| {
            let said = picks
                .iter()
                .zip(places(call, id))
                .map(|(p, k)| {
                    let at = element_ref(p);
                    if let Some(l) = lost.iter().find(|l| l.element == at) {
                        // the protocol's word, "deleted" or "missing"
                        let deleted = l
                            .problem
                            .as_ref()
                            .is_some_and(|p| p.english() == pf::LOST_DELETED);
                        let reason = if deleted {
                            messages::DELETED
                        } else {
                            messages::LOST
                        };
                        return Verdict::Lost {
                            reason: reason.into(),
                        };
                    }
                    if let Some(r) = refused.iter().find(|r| r.input == *id && r.index == k) {
                        return Verdict::Refused {
                            reason: r.reason.clone(),
                        };
                    }
                    match refs
                        .iter()
                        .find(|r| r.element == at)
                        .and_then(|r| r.problem.clone())
                    {
                        // (a Delete Body's body gone upstream too: refused,
                        // as an update that still names it is, until its ×)
                        Some(reason) => Verdict::Refused { reason },
                        // found, but another kind of thing now: built on,
                        // with a note
                        None if changed.contains(&at) => Verdict::Changed,
                        None => Verdict::Ok,
                    }
                })
                .collect();
            (id.clone(), said)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_tools::Verdict;

    /// A verdict a pick, in the call's order: the
    /// failed build's refused picks by input and place, a reference's
    /// problem by what it names, a lost reference lost, one its build found
    /// changed noted, the rest used.
    #[test]
    fn each_pick_gets_its_verdict_in_the_calls_order() {
        let call = ToolCall::of(&cad_tools::SWEEP)
            .with_picks("profile", [PickRef::whole("Sketch1")])
            .with_picks(
                "path",
                [
                    PickRef::of("Part", "Edge1"),
                    PickRef::of("Part", "Edge2"),
                    PickRef::of("Part", "Edge3"),
                    PickRef::of("Part", "Edge4"),
                ],
            );
        let placed = |element: &str, problem: Option<&str>| pf::PlacedRef {
            element: pf::ElementRef {
                object: "Part".into(),
                element: cad_core::ids::ElementName(element.into()),
            },
            points: vec![],
            problem: problem.map(|p| cad_words::Text::verbatim(p.to_owned())),
            label: None,
            body: None,
            met: None,
            joined: false,
            section: None,
            tension: None,
        };
        let refused = [cad_model::Refused {
            input: "path".into(),
            index: 2,
            reason: cad_words::Text::verbatim("It does not join the curve before it"),
        }];
        let said = verdicts(
            &call,
            &[placed("Edge1", Some("does not fit"))],
            &[placed("Edge2", Some(pf::LOST_DELETED))],
            &refused,
            &[placed("Edge4", None).element],
        );
        assert_eq!(said["profile"], [Verdict::Ok]);
        assert_eq!(
            said["path"],
            [
                Verdict::Refused {
                    reason: cad_words::Text::verbatim("does not fit")
                },
                Verdict::Lost {
                    reason: cad_tools::messages::DELETED.into()
                },
                Verdict::Refused {
                    reason: cad_words::Text::verbatim("It does not join the curve before it")
                },
                Verdict::Changed,
            ]
        );
    }
}
