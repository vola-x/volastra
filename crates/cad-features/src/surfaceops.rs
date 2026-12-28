//! The surface tools on bodies, as the app's kernel builds them (`surfaceops.py` over
//! `surfacegeom.py`):
//!
//! - **Thicken**: surface bodies made solids `thickness` thick (FreeCAD's
//!   Part::Offset with its fill), Side 1 along the surface's normal, Side 2
//!   against it, Both half each way (an offset without fill half way back
//!   first); each a new body, or merged into the solids it touches (a new
//!   body each that touches none), or cut from the solids it cuts into. The
//!   surfaces are used up. Refused past the surface's tightest curve (OCCT
//!   turns it inside out there and says done: `lands`).
//! - **Offset Surface**: faces of any bodies carried a distance along their
//!   normals (against them, negative; 0 copies them), sharp where they
//!   meet; a new surface body a connected set; the bodies stay.
//! - **Delete Face**: faces of one body taken out of it: Delete (open: a
//!   solid becomes a surface), Patch (the faces round them grown to close
//!   the gap: OCCT's defeaturing) or Fill (a new surface in the gap, a plane
//!   where it lies in one, a solid again when it closes); the body's new
//!   state.
//! - **Extend Surface**: surface bodies grown past their open edges (a
//!   face: all its open edges), Same Surface (its own surface carried on; a
//!   freeform face exactly as itself; past a trimmed edge, the face grown in
//!   its own surface) or Linear (straight on along its
//!   tangent), refined into the faces it carries on; each body's new state,
//!   a join where it grows several.
//! - **Repair Surface** (a delete of a cut's
//!   edges; Freeform's X on them, and its own tool in Features mode): the cuts in the surface bodies that its edges picked
//!   bound put back, a hole inside a face, a notch or a corner cut off its
//!   edge or a hole across where faces meet, each face as its surface was
//!   before; each body's new state, a join where it repairs several.
//! - **Split Surface** (Split Line by projection): a sketch's curves, swept
//!   square to its plane, split the faces of one body they cross, solid or
//!   surface; the body's new state, one body with more faces, for what takes
//!   faces after it (Delete Face, Offset Surface, a loft from the new edges).
//!   A face no curve splits, or a curve that stops inside a face, fails it;
//!   Extend carries such an end straight on to the edge of the faces, and
//!   fails where it would run into a curve first (one curving back round).

use crate::apart::apart;
use crate::bodies::{
    Bodies, Body, Loose, boolean_named, boolean_unchecked, box_of, kept_apart, made_body,
    naming_failure, refined, touches,
};
use crate::cut::body_mark;
use crate::resolve::{Cx, Pick, bodies_each, faces_of_body, one, profile_of, refusals};
use crate::target::{Target, refused};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Boolean, Cancel, Kind, OcctError, Shape};
use cad_topo::{NamedShape, name};
use cad_words::features::surfaceops as words;
use serde::{Deserialize, Serialize};

/// Which side of a surface a Thicken goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThickenSide {
    #[default]
    Side1,
    Side2,
    Both,
}

/// What a Thicken makes of its solids.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThickenResult {
    #[default]
    NewBody,
    Add,
    Cut,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Thicken {
    /// The features whose bodies make the part at its place (a join).
    pub bases: Vec<ObjectId>,
    /// The surface bodies, by their lasting ids.
    pub bodies: Vec<ObjectId>,
    pub thickness: f64,
    #[serde(default)]
    pub side: ThickenSide,
    #[serde(default)]
    pub result: ThickenResult,
    /// The bodies it may cut or merge into, and no others (a script's): every one it meets where none are named. What it
    /// picks (a face it ends at) may be on any body.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<ObjectId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OffsetSurface {
    /// The features whose bodies make the part at its place (a join).
    pub bases: Vec<ObjectId>,
    pub faces: Vec<Target>,
    pub distance: f64,
}

/// What Delete Face does where the faces were.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteFaceOption {
    #[default]
    Delete,
    Patch,
    Fill,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeleteFace {
    /// The feature that left its body as it is here.
    pub base: ObjectId,
    pub faces: Vec<Target>,
    #[serde(default)]
    pub option: DeleteFaceOption,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tangent: bool,
}

/// How Extend Surface carries a surface on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceExtension {
    #[default]
    SameSurface,
    Linear,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtendSurface {
    /// The feature that left its body as it is here; with `bases`, the
    /// last of them.
    pub base: ObjectId,
    /// Its open edges, or faces (all their open edges).
    pub edges: Vec<Target>,
    pub distance: f64,
    #[serde(default)]
    pub extension: SurfaceExtension,
    /// The features it builds on when its edges are on more than one
    /// surface: a join's, the whole part before it, as Repair Surface's; empty, it changes one surface, built on `base`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<ObjectId>,
}

impl ExtendSurface {
    /// What it builds on: `bases` where its edges are on several surfaces,
    /// else `base`.
    pub fn builds_on(&self) -> Vec<ObjectId> {
        if self.bases.is_empty() {
            vec![self.base]
        } else {
            self.bases.clone()
        }
    }
}

/// Repair Surface (a delete of a cut's edges): the cuts the edges picked
/// bound put back, each face as its surface was before the cut. Edges on
/// several surfaces repair each of them, one feature: it is then a join,
/// built on the whole part before it (`bases`, as a fillet across bodies
/// is).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepairSurface {
    /// The feature that left its body as it is here; with `bases`, the
    /// last of them.
    pub base: ObjectId,
    /// An edge of each cut (any one names the whole cut).
    pub edges: Vec<Target>,
    /// The features it builds on when its edges are on more than one
    /// surface: a join's, the whole part before it; empty, it changes one
    /// surface, built on `base`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<ObjectId>,
}

impl RepairSurface {
    /// What it builds on: `bases` where its edges are on several surfaces,
    /// else `base`.
    pub fn builds_on(&self) -> Vec<ObjectId> {
        if self.bases.is_empty() {
            vec![self.base]
        } else {
            self.bases.clone()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplitSurface {
    /// The feature that left its body as it is here.
    pub base: ObjectId,
    /// The sketch whose curves split the faces.
    pub sketch: ObjectId,
    pub faces: Vec<Target>,
    /// A curve that stops inside a face carried on straight to its edge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extend: bool,
}

/// A failure of the bridge's: the kernel's own words where it said them
/// (`cad: ...`), else `fallback`, OCCT's words behind Details.
pub(crate) fn failed(e: OcctError, fallback: impl Into<cad_words::Text>) -> BuildError {
    let fallback = fallback.into();
    if cad_occt::unsound(&e) {
        return crate::bodies::occt_failure(e, words::THE_GEOMETRY_WOULD_NOT_BUILD, fallback);
    }
    match e {
        OcctError::Cancelled => BuildError::cancelled(),
        OcctError::Failed(raw) => {
            let words: cad_words::Text =
                cad_occt::surfaces::said(&OcctError::Failed(raw.clone())).unwrap_or(fallback);
            BuildError::new(words::THE_GEOMETRY_WOULD_NOT_BUILD, words).detail(raw)
        }
    }
}

/// Whether a shape is a closed surface: shells, every one closed (Knit
/// makes it a solid).
fn closed_surface(s: &NamedShape) -> bool {
    s.topology.shells > 0 && cad_occt::surfaces::open_edges(&s.shape).is_ok_and(|e| e.is_empty())
}

// ------------------------------------------------------------- Thicken

/// A body's shape OCCT may write into, of its own: the offset's fill lofts
/// the surface's own free edges (ThruSections writes its curves into what
/// it lofts), Delete Face's patch and fill and Extend's strips build on the
/// body's own edges, and the body is the model's, read by other threads
/// (meshing) meanwhile. The copy's elements have the original's names.
fn own_copy(n: &NamedShape) -> NamedShape {
    crate::profile::private_copy(n).unwrap_or_else(|| n.clone())
}

/// OCCT's offset run apart (`crate::apart`). OCCT 8.0.1's
/// asks its progress between its phases (43 times on a block's face), but
/// never while it trims each offset edge to its neighbours (`TrimEdges`, an
/// edge's `BRepLib::SameParameter` at a time): on several freeform faces
/// of a real part that ran on long after the tool was cancelled, and the
/// next build waited behind it. The app's OCCT asks there and while it
/// intersects two faces (patch 0052), but one pair of faces
/// can still run a second without asking. Apart, a stop answers at once and the
/// abandoned call's result is dropped when it comes. It goes on writing
/// into what it offsets after the build has moved on, so `work` offsets a
/// shape no one else has. `fails` says why when no result comes back
/// without a stop.
fn offset_apart(
    cancel: &Cancel,
    fails: cad_words::Msg,
    work: impl FnOnce(&Cancel) -> cad_occt::Result<cad_occt::Operation> + Send + 'static,
) -> Result<cad_occt::Result<cad_occt::Operation>, BuildError> {
    let asks = cancel.clone();
    match apart(cancel, "OCCT's offset", move || work(&asks)) {
        Some(made) => Ok(made),
        None if cancel.is_cancelled() => Err(BuildError::cancelled()),
        None => Err(BuildError::new(words::THE_GEOMETRY_WOULD_NOT_BUILD, fails)),
    }
}

/// `n` made fit for OCCT's offset (`cad_occt::surfaces::offsettable`),
/// and which of its faces each of `n`'s became (1-based, by `n`'s order):
/// none where `n` is fit as it is.
pub(crate) fn offsettable(
    feature: u64,
    op: &str,
    n: &NamedShape,
) -> Result<Option<(NamedShape, Vec<Vec<u32>>)>, BuildError> {
    if !cad_occt::surfaces::has_c0(&n.shape) {
        return Ok(None);
    }
    let made = cad_occt::surfaces::offsettable(&n.shape)
        .map_err(|e| failed(e, words::ITS_SURFACES_DO_NOT_OFFSET))?;
    let mut pieces = vec![vec![]; n.faces.len()];
    for l in &made.links {
        let face = cad_occt::Kind::Face as u8;
        if l.from_kind == face
            && l.to_kind == face
            && let Some(p) = pieces.get_mut((l.from as usize).wrapping_sub(1))
            && !p.contains(&l.to)
        {
            p.push(l.to);
        }
    }
    let named = name(feature, op, &[n], made).map_err(naming_failure)?;
    Ok(Some((named, pieces)))
}

/// One surface thickened: its solid.
fn thickened(
    feature: u64,
    surface: &NamedShape,
    t: &Thicken,
    k: usize,
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    // its own copy, which OCCT's offset writes into (`own_copy`); `ours`
    // false where the copy did not come out element for element and the
    // body's shape is offset itself: never apart, so nothing writes into
    // the model's after the build has moved on
    let (own, ours) = match offsettable(feature, &format!("thicken.smooth.{k}"), surface)? {
        Some((fit, _)) => (fit, true),
        None => match crate::profile::private_copy(surface) {
            Some(copy) => (copy, true),
            None => (surface.clone(), false),
        },
    };
    let surface = &own;
    let too_far = || {
        BuildError::new(
            words::THE_GEOMETRY_WOULD_NOT_BUILD,
            words::thickness_mm_is_thicker_than_the(trimmed(t.thickness)),
        )
    };
    // `own`: `source` is no one else's (the surface's copy, or what an
    // offset made of it), so the offset runs apart (`offset_apart`)
    let offset = |source: &NamedShape, own: bool, value: f64, fill: bool, op: &str| {
        let made = if own {
            let shape = source.shape.clone();
            offset_apart(cancel, words::ITS_SURFACES_DO_NOT_OFFSET, move |asks| {
                cad_occt::surfaces::offset(&shape, value, fill, asks)
            })?
        } else {
            cad_occt::surfaces::offset(&source.shape, value, fill, cancel)
        };
        let made = made.map_err(|e| {
            // no thickness thickens it there; the
            // bridge says so by its id
            let point = cad_occt::surfaces::said(&e).is_some_and(|t| {
                t.id() == Some(cad_words::occt::surfaces::A_FACE_COMES_TO_A_POINT.id())
            });
            match e {
                OcctError::Cancelled => BuildError::cancelled(),
                OcctError::Failed(raw) if point => {
                    BuildError::new(words::COMES_TO_A_POINT, words::THE_SURFACE_COMES_TO_A_POINT)
                        .detail(raw)
                }
                OcctError::Failed(raw) => too_far().detail(raw),
            }
        })?;
        name(feature, &format!("{op}.{k}"), &[source], made).map_err(naming_failure)
    };
    let half = t.thickness / 2.0;
    let ends: &[f64] = match t.side {
        ThickenSide::Side1 => &[t.thickness],
        ThickenSide::Side2 => &[-t.thickness],
        ThickenSide::Both => &[half, -half],
    };
    // OCCT thickens past a curve's centre into a shape turned inside out
    // rather than failing (the kernel's `_reaches`)
    let sound = |solid: &NamedShape| {
        solid.shape.solids() > 0
            && solid.shape.is_valid().unwrap_or(false)
            && ends
                .iter()
                .all(|d| cad_occt::surfaces::lands(&surface.shape, &solid.shape, *d, true))
    };
    let made = match t.side {
        ThickenSide::Side1 => offset(surface, ours, t.thickness, true, "thicken"),
        ThickenSide::Side2 => offset(surface, ours, -t.thickness, true, "thicken"),
        ThickenSide::Both => offset(surface, ours, -half, false, "thicken.moved")
            .and_then(|moved| offset(&moved, true, t.thickness, true, "thicken")),
    };
    let failure = match made {
        Ok(solid) if sound(&solid) => return Ok(solid),
        Ok(solid) => {
            // refused only for how its sides' edges run
            let op = format!("thicken.paced.{k}");
            match crate::bodies::paced(feature, &op, &solid) {
                Some(p) if sound(&p) => return Ok(p),
                _ => too_far(),
            }
        }
        Err(e) if cancel.is_cancelled() => return Err(e),
        Err(e) => e,
    };
    // OCCT's offset does not always take its own offset's surfaces: each
    // side of the surface by itself then, one solid of the two
    if t.side == ThickenSide::Both {
        let sides = offset(surface, ours, half, true, "thicken.one")
            .and_then(|one| Ok((one, offset(surface, ours, -half, true, "thicken.other")?)))
            .and_then(|(one, other)| {
                boolean_named(
                    feature,
                    Boolean::Fuse,
                    words::THICKENED_SIDES,
                    &[&one],
                    &[&other],
                    cancel,
                )
            });
        match sides {
            Ok(solid) if sound(&solid) => return Ok(solid),
            Err(e) if cancel.is_cancelled() => return Err(e),
            _ => {}
        }
    }
    Err(failure)
}

/// A length as Python's `:g` writes it (the kernel's words).
fn trimmed(x: f64) -> String {
    let s = format!("{x}");
    if s.contains('e') {
        return s;
    }
    let short = format!("{:.6}", x);
    let short = short.trim_end_matches('0').trim_end_matches('.');
    if short.len() < s.len() {
        short.into()
    } else {
        s
    }
}

/// What a Thicken did, besides its bodies: added (merged into solids it
/// touches) or cut; none when every solid is a new body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joined {
    Add,
    Cut,
}

/// Builds a Thicken on the bodies before it: the part after it, its
/// solids (its own shape), and whether it added or cut.
pub fn thicken(
    feature: u64,
    t: &Thicken,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, NamedShape, Option<Joined>), BuildError> {
    let before = cx.bodies;
    if !t.thickness.is_finite() || t.thickness < 1e-6 {
        return Err(BuildError::new(words::NO_THICKNESS, words::TYPE_HOW_THICK));
    }
    // the surface bodies, each once, in order
    let mut picked: Vec<ObjectId> = vec![];
    let mut refused_picks = vec![];
    for (k, b) in t.bodies.iter().enumerate() {
        // a pattern stands for every body it made
        let each = match bodies_each(cx, &Pick::Body { body: *b }) {
            Ok(each) => each,
            Err(r) => {
                refused_picks.push(("bodies", k, r));
                continue;
            }
        };
        for id in each {
            {
                let s = &before.get(id).expect("found by bodies_of").shape;
                if s.shape.solids() > 0 {
                    return Err(BuildError::new(
                        words::NOT_A_SURFACE,
                        words::id_is_a_solid_thicken_takes(body_mark(id)),
                    ));
                }
                if closed_surface(s) {
                    return Err(BuildError::new(
                        words::A_CLOSED_SURFACE,
                        words::THAT_SURFACE_IS_CLOSED_KNIT_IT,
                    ));
                }
                if !picked.contains(&id) {
                    picked.push(id);
                }
            }
        }
    }
    if !refused_picks.is_empty() {
        return Err(refusals(&refused_picks));
    }
    if picked.is_empty() {
        return Err(BuildError::new(
            words::NOTHING_TO_THICKEN,
            words::PICK_THE_SURFACES_TO_THICKEN,
        ));
    }
    let mut thick: Vec<NamedShape> = vec![];
    for (k, id) in picked.iter().enumerate() {
        let s = &before.get(*id).expect("found above").shape;
        // the surface is one of its sides, with its own ids, and the thicken's
        // all the same: it opens the thicken, not the surface's old sketch
        thick.push(thickened(feature, s, t, k, cancel)?.faces_owned_by(feature));
    }
    // its own shape: the solids together
    let refs: Vec<&Shape> = thick.iter().map(|x| &x.shape).collect();
    let all: Vec<&NamedShape> = thick.iter().collect();
    let own = cad_occt::compound_of(&refs, &[])
        .map_err(|e| failed(e, words::IT_DOES_NOT_BUILD))
        .and_then(|m| name(feature, "thicken.own", &all, m).map_err(naming_failure))?;
    let only = crate::bodies::limit(&t.only, t.result == ThickenResult::NewBody);
    let reached = before.reached(only)?;
    let solids: Vec<&Body> = reached
        .solids()
        .filter(|b| !picked.contains(&b.id))
        .collect();
    // which thickened solids change a solid, and which solids
    let mut joined: Vec<usize> = vec![];
    let mut hits: Vec<&Body> = vec![];
    match t.result {
        ThickenResult::NewBody => {}
        ThickenResult::Add => {
            let mut touched: Vec<ObjectId> = vec![];
            for (k, x) in thick.iter().enumerate() {
                let these: Vec<ObjectId> = solids
                    .iter()
                    .filter(|b| touches(x, &b.shape))
                    .map(|b| b.id)
                    .collect();
                if !these.is_empty() {
                    joined.push(k);
                    touched.extend(these);
                }
            }
            hits = solids
                .iter()
                .copied()
                .filter(|b| touched.contains(&b.id))
                .collect();
        }
        ThickenResult::Cut => {
            hits = solids
                .iter()
                .copied()
                .filter(|b| crate::bodies::cuts_into(&own, &b.shape, cancel))
                .collect();
            if hits.is_empty() {
                return Err(BuildError::new(
                    words::DOES_NOT_TOUCH,
                    words::IT_CUTS_INTO_NO_SOLID_THICKEN,
                ));
            }
            joined = (0..thick.len()).collect();
        }
    }
    let joins = !joined.is_empty();
    let mut out = Bodies(
        before
            .iter()
            .filter(|b| !picked.contains(&b.id))
            .cloned()
            .collect(),
    );
    let mut how = None;
    if joins {
        // the solids it joins, fused first when several (one tool)
        let tool = if joined.len() == 1 {
            thick[joined[0]].clone()
        } else {
            let first = &thick[joined[0]];
            let rest: Vec<&NamedShape> = joined[1..].iter().map(|k| &thick[*k]).collect();
            boolean_named(
                feature,
                Boolean::Fuse,
                words::THICKENED_SOLIDS,
                &[first],
                &rest,
                cancel,
            )?
        };
        match t.result {
            ThickenResult::Add => {
                let head = hits[0];
                let mut tools: Vec<&NamedShape> = hits[1..].iter().map(|b| &b.shape).collect();
                tools.push(&tool);
                let fused = boolean_named(
                    feature,
                    Boolean::Fuse,
                    words::MERGE,
                    &[&head.shape],
                    &tools,
                    cancel,
                )
                .map_err(|e| {
                    if e.cancelled {
                        e
                    } else {
                        BuildError::new(
                            words::THE_GEOMETRY_WOULD_NOT_BUILD,
                            words::IT_DOES_NOT_MERGE_WITH_THE,
                        )
                        .detail(e.detail)
                    }
                })?;
                // each solid the body it holds, where surfaces thickened
                // onto bodies apart leave several
                let kept = if cx.keeps {
                    kept_apart(feature, &out, &hits, &fused, Loose::Lead)?
                } else {
                    None
                };
                if let Some(kept) = kept {
                    out = kept;
                } else {
                    let consumed: Vec<ObjectId> = hits[1..].iter().map(|b| b.id).collect();
                    out = out.with(head.id, feature, fused);
                    out.0.retain(|b| !consumed.contains(&b.id));
                }
                how = Some(Joined::Add);
            }
            ThickenResult::Cut => {
                for hit in &hits {
                    let made = boolean_unchecked(
                        feature,
                        Boolean::Cut,
                        "cut",
                        words::CUT,
                        &[&hit.shape],
                        &[&tool],
                        cancel,
                    )
                    .and_then(|c| refined(feature, "cut.refine", &c, words::CUT))
                    .map_err(|e| {
                        if e.cancelled {
                            e
                        } else {
                            BuildError::new(
                                words::THE_GEOMETRY_WOULD_NOT_BUILD,
                                words::IT_DOES_NOT_CUT_THE_SOLIDS,
                            )
                            .detail(e.detail)
                        }
                    })?;
                    out = out.with(hit.id, feature, made);
                }
                how = Some(Joined::Cut);
            }
            ThickenResult::NewBody => unreachable!("joins only to add or cut"),
        }
    }
    // the rest a body each
    for (k, x) in thick.into_iter().enumerate() {
        if joined.contains(&k) {
            continue;
        }
        out.0.push(Body {
            id: made_body(feature, picked[k], 0),
            changed_by: ObjectId(feature),
            // a surface thickened: a solid made from it
            from: Some(picked[k]),
            shape: x,
            sheet: None,
        });
    }
    Ok((out, own, how))
}

// ------------------------------------------------------- Offset Surface

/// Builds an Offset Surface on the bodies before it: the part after it
/// (its surface bodies after the rest) and its own shape (them together).
pub fn offset_surface(
    feature: u64,
    o: &OffsetSurface,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, NamedShape), BuildError> {
    if o.faces.is_empty() {
        return Err(BuildError::new(
            words::NO_FACES,
            words::PICK_THE_FACES_TO_OFFSET,
        ));
    }
    if !o.distance.is_finite() {
        return Err(BuildError::new(
            words::NO_DISTANCE,
            words::ITS_DISTANCE_IS_NOT_A_NUMBER,
        ));
    }
    // each face found again, a body's together, the bodies in the order
    // first picked
    let mut picks = vec![];
    let mut groups: Vec<(&Body, Vec<u32>)> = vec![];
    for (k, f) in o.faces.iter().enumerate() {
        let (mut pick, at) =
            cx.as_last(f)
                .pick(cx.bodies, "faces", k, words::THE_FACE_IT_OFFSETS, true);
        cx.refresh(f, at.as_ref().map(|(b, _)| *b), &pick.verdict);
        cx.verdicts
            .borrow_mut()
            .push((f.clone(), pick.verdict.clone()));
        match at {
            Some((body, found)) => {
                let g = match groups.iter().position(|(b, _)| b.id == body.id) {
                    Some(i) => i,
                    None => {
                        groups.push((body, vec![]));
                        groups.len() - 1
                    }
                };
                for i in found {
                    if !groups[g].1.contains(&i) {
                        groups[g].1.push(i);
                    }
                }
            }
            None => {
                if pick.problem.is_none() {
                    pick.problem = Some(words::THE_FACE_IT_OFFSETS_IS_GONE.into());
                }
            }
        }
        picks.push(pick);
    }
    if let Some(e) = refused(&picks) {
        return Err(e);
    }
    let shapes: Vec<Shape> = groups.iter().map(|(b, _)| b.shape.shape.clone()).collect();
    let pairs: Vec<(u32, u32)> = groups
        .iter()
        .enumerate()
        .flat_map(|(g, (_, faces))| faces.iter().map(move |f| (g as u32, *f)))
        .collect();
    // apart (`offset_apart`): the bridge offsets a copy of each shell it
    // makes of the faces, never the bodies' own
    let distance = o.distance;
    let made = offset_apart(cancel, words::THESE_FACES_DO_NOT_OFFSET, move |asks| {
        let shapes: Vec<&Shape> = shapes.iter().collect();
        cad_occt::surfaces::offset_faces(&shapes, &pairs, distance, asks)
    })?
    .map_err(|e| failed(e, words::THESE_FACES_DO_NOT_OFFSET))?;
    let inputs: Vec<&NamedShape> = groups.iter().map(|(b, _)| &b.shape).collect();
    // at 0 its faces are the very faces it copies, and the offset's all the
    // same
    let whole = name(feature, "offset", &inputs, made)
        .map_err(naming_failure)?
        .faces_owned_by(feature);
    let children = whole
        .shape
        .children()
        .map_err(|e| failed(e, words::THESE_FACES_DO_NOT_OFFSET))?;
    let lists = cad_occt::surfaces::child_elements(&whole.shape)
        .map_err(|e| failed(e, words::THESE_FACES_DO_NOT_OFFSET))?;
    // sets apart are a body each once it is built, told by the faces picked
    // (`bodies::each_solid_a_body`)
    let shape = match (children.as_slice(), lists.as_slice()) {
        ([one], [[f, e, v]]) => whole.piece(one.clone(), f, e, v).map_err(naming_failure)?,
        _ => whole.clone(),
    };
    let mut out = cx.bodies.clone();
    out.0.push(Body {
        id: ObjectId(feature),
        changed_by: ObjectId(feature),
        from: None,
        shape,
        sheet: None,
    });
    Ok((out, whole))
}

// ---------------------------------------------------------- Delete Face

/// Builds a Delete Face on its body's state before it.
pub fn delete_face(
    feature: u64,
    d: &DeleteFace,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    if d.faces.is_empty() {
        return Err(BuildError::new(
            words::NO_FACES,
            words::PICK_THE_FACES_TO_DELETE,
        ));
    }
    let (picks, body, found) = faces_of_body(cx, &d.faces, words::THE_FACE_IT_DELETES);
    if let Some(e) = refused(&picks) {
        return Err(e);
    }
    let Some(body) = body else {
        return Err(BuildError::new(
            words::MISSING_GEOMETRY,
            words::A_FACE_IT_WAS_GIVEN_IS,
        ));
    };
    crate::bodies::not_on_sheet(body, words::DELETE_FACE)?;
    // the faces in the order given, as the kernel lists them
    let mut found = found;
    found.sort_by_key(|(k, i)| (*k, *i));
    let mut faces: Vec<u32> = vec![];
    for (_, i) in &found {
        if !faces.contains(i) {
            faces.push(*i);
        }
    }
    // a delete only leaves faces out; a patch and a fill build on the
    // body's edges: on a copy of it
    let source = match d.option {
        DeleteFaceOption::Delete => body.shape.clone(),
        _ => own_copy(&body.shape),
    };
    let made = match d.option {
        DeleteFaceOption::Delete => cad_occt::surfaces::delete_faces(&source.shape, &faces)
            .map_err(|e| failed(e, words::THESE_FACES_DO_NOT_DELETE))?,
        DeleteFaceOption::Patch => cad_occt::surfaces::patch_faces(&source.shape, &faces, cancel)
            .map_err(|e| failed(e, words::THE_FACES_ROUND_IT_CANNOT_GROW))?,
        DeleteFaceOption::Fill => cad_occt::surfaces::fill_faces(&source.shape, &faces, d.tangent)
            .map_err(|e| failed(e, words::THE_GAP_DOES_NOT_FILL))?,
    };
    let op = match d.option {
        DeleteFaceOption::Delete => "delete",
        DeleteFaceOption::Patch => "patch",
        DeleteFaceOption::Fill => "fill",
    };
    let named = name(feature, op, &[&source], made).map_err(naming_failure)?;
    Ok(cx.bodies.with(body.id, feature, named))
}

// ------------------------------------------------------- Repair Surface

/// Builds a Repair Surface on the bodies before it (`cx`'s): the cuts in
/// each surface its edges bound put back, each face as its surface was
/// before. Edges on several surfaces repair each surface on its own.
pub fn repair_surface(feature: u64, x: &RepairSurface, cx: &Cx<'_>) -> Result<Bodies, BuildError> {
    if x.edges.is_empty() {
        return Err(BuildError::new(
            words::NO_EDGES,
            words::PICK_AN_EDGE_OF_EACH_CUT,
        ));
    }
    let mut picks = vec![];
    // each surface with what each pick found on it (the pick's place and its
    // edges), in the order the surfaces are first picked
    let mut on: Vec<(&Body, Vec<(usize, Vec<u32>)>)> = vec![];
    for (k, t) in x.edges.iter().enumerate() {
        let (pick, at) =
            cx.as_last(t)
                .pick(cx.bodies, "edges", k, words::THE_EDGE_OF_THE_CUT_IT, true);
        cx.refresh(t, at.as_ref().map(|(b, _)| *b), &pick.verdict);
        cx.verdicts
            .borrow_mut()
            .push((t.clone(), pick.verdict.clone()));
        if let Some((body, found)) = at {
            match on.iter_mut().find(|(b, _)| b.id == body.id) {
                Some((_, each)) => each.push((k, found)),
                None => on.push((body, vec![(k, found)])),
            }
        }
        picks.push(pick);
    }
    if let Some(e) = refused(&picks) {
        return Err(e);
    }
    if on.is_empty() {
        return Err(BuildError::new(
            words::MISSING_GEOMETRY,
            words::AN_EDGE_IT_WAS_GIVEN_IS,
        ));
    }
    let mut out = cx.bodies.clone();
    for (body, each) in on {
        let places: Vec<usize> = each.iter().map(|(k, _)| *k).collect();
        crate::bodies::not_on_sheet(body, words::REPAIR_SURFACE)
            .map_err(|e| refusing(e, &places))?;
        if body.shape.shape.solids() > 0 {
            let e = BuildError::new(
                words::NOT_A_SURFACE,
                words::REPAIR_SURFACE_FILLS_BACK_WHAT_WAS,
            );
            return Err(refusing(e, &places));
        }
        let mut chosen: Vec<u32> = vec![];
        for e in each.iter().flat_map(|(_, found)| found) {
            if !chosen.contains(e) {
                chosen.push(*e);
            }
        }
        // the face is built anew beside the old, which is left as it was
        let made = match cad_occt::surfaces::remove_holes(&body.shape.shape, &chosen) {
            Ok(made) => made,
            Err(e) => {
                let e = failed(e, words::THAT_HOLE_DOES_NOT_FILL_BACK);
                return Err(refused_cuts(e, body, &each));
            }
        };
        let named = name(feature, "repair", &[&body.shape], made).map_err(naming_failure)?;
        out = out.with(body.id, feature, named);
    }
    Ok(out)
}

/// `e` with the picks at `places` refused for its reason, so the box lights
/// them: with several surfaces picked, the
/// user sees which one failed.
fn refusing(e: BuildError, places: &[usize]) -> BuildError {
    let refused = places
        .iter()
        .map(|k| cad_model::Refused {
            input: "edges".into(),
            index: *k,
            reason: e.message.clone(),
        })
        .collect();
    e.refused(refused)
}

/// A surface's cuts that did not fill back together: the picks that fail
/// alone, each refused for its own reason, else (they fail only together)
/// every pick on that surface. Only on a failure, one try a pick.
fn refused_cuts(e: BuildError, body: &Body, each: &[(usize, Vec<u32>)]) -> BuildError {
    if e.cancelled || each.len() < 2 {
        let places: Vec<usize> = each.iter().map(|(k, _)| *k).collect();
        return refusing(e, &places);
    }
    let alone: Vec<cad_model::Refused> = each
        .iter()
        .filter_map(|(k, found)| {
            let fail = cad_occt::surfaces::remove_holes(&body.shape.shape, found).err()?;
            Some(cad_model::Refused {
                input: "edges".into(),
                index: *k,
                reason: failed(fail, words::THAT_HOLE_DOES_NOT_FILL_BACK).message,
            })
        })
        .collect();
    match alone.first() {
        Some(first) => {
            let message = first.reason.clone();
            BuildError { message, ..e }.refused(alone)
        }
        None => {
            let places: Vec<usize> = each.iter().map(|(k, _)| *k).collect();
            refusing(e, &places)
        }
    }
}

// -------------------------------------------------------- Split Surface

/// Builds a Split Surface on its body's state before it.
pub fn split_surface(
    feature: u64,
    x: &SplitSurface,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    if x.faces.is_empty() {
        return Err(BuildError::new(
            words::NO_FACES,
            words::PICK_THE_FACES_TO_SPLIT,
        ));
    }
    let pick = Pick::Sketch { sketch: x.sketch };
    if (cx.sketch)(x.sketch).is_some_and(|s| s.state.space.is_some()) {
        return Err(refusals(&[(
            "sketch",
            0,
            crate::resolve::refusal(&pick, words::A_3D_SKETCH_HAS_NO_PLANE),
        )]));
    }
    let (plane, wires) = one(
        "sketch",
        profile_of(cx, &pick).map_err(|r| crate::Refusal {
            reason: words::THAT_SKETCH_HAS_NO_CURVES_TO.into(),
            ..r
        }),
    )?;
    let (picks, body, found) = faces_of_body(cx, &x.faces, words::THE_FACE_IT_SPLITS);
    if let Some(e) = refused(&picks) {
        return Err(e);
    }
    let Some(body) = body else {
        return Err(BuildError::new(
            words::MISSING_GEOMETRY,
            words::A_FACE_IT_WAS_GIVEN_IS,
        ));
    };
    if body.sheet.is_some() {
        return Err(BuildError::new(
            words::SHEET_METAL,
            words::SPLIT_SURFACE_DOES_NOT_WORK_ON,
        ));
    }
    let mut faces: Vec<u32> = vec![];
    for (_, i) in &found {
        if !faces.contains(i) {
            faces.push(*i);
        }
    }
    faces.sort_unstable();
    // a copy of its own: OCCT writes into the curves it sweeps
    let curves = own_copy(&wires);
    let made = cad_occt::surfaces::split_faces(
        &body.shape.shape,
        &faces,
        &curves.shape,
        plane.normal,
        x.extend,
        cancel,
    )
    .map_err(|e| failed(e, words::THE_CURVES_DO_NOT_SPLIT_THE))?;
    let named = name(feature, "split", &[&body.shape, &curves], made).map_err(naming_failure)?;
    Ok(cx.bodies.with(body.id, feature, named))
}

// ------------------------------------------------------- Extend Surface

/// Builds an Extend Surface on the bodies before it (`cx`'s): each surface
/// its edges are on grown past them; edges on several surfaces grow each
/// surface on its own.
pub fn extend_surface(
    feature: u64,
    x: &ExtendSurface,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    if !x.distance.is_finite() || x.distance < 1e-6 {
        return Err(BuildError::new(
            words::NO_DISTANCE,
            words::TYPE_HOW_FAR_IT_EXTENDS,
        ));
    }
    if x.edges.is_empty() {
        return Err(BuildError::new(
            words::NO_EDGES,
            words::PICK_THE_EDGES_TO_EXTEND,
        ));
    }
    let mut picks = vec![];
    // each surface with the places of its picks and what they chose on it,
    // in the order the surfaces are first picked
    let mut on: Vec<(&Body, Vec<usize>, Vec<(Kind, u32)>)> = vec![];
    for (k, t) in x.edges.iter().enumerate() {
        let what = if t.kind() == Kind::Face {
            words::THE_FACE_IT_EXTENDS
        } else {
            words::THE_EDGE_IT_EXTENDS
        };
        let (pick, at) = cx.as_last(t).pick(cx.bodies, "edges", k, what, true);
        cx.refresh(t, at.as_ref().map(|(b, _)| *b), &pick.verdict);
        cx.verdicts
            .borrow_mut()
            .push((t.clone(), pick.verdict.clone()));
        if let Some((body, found)) = at {
            let at = match on.iter().position(|(b, _, _)| b.id == body.id) {
                Some(i) => i,
                None => {
                    on.push((body, vec![], vec![]));
                    on.len() - 1
                }
            };
            let (_, places, chosen) = &mut on[at];
            places.push(k);
            for i in found {
                // a rim a seam splits is picked whole by one of its edges
                let whole = if t.kind() == Kind::Edge {
                    cad_occt::sketch::rim_of(&body.shape.shape, i)
                } else {
                    vec![i]
                };
                for j in whole {
                    if !chosen.contains(&(t.kind(), j)) {
                        chosen.push((t.kind(), j));
                    }
                }
            }
        }
        picks.push(pick);
    }
    if let Some(e) = refused(&picks) {
        return Err(e);
    }
    if on.is_empty() {
        return Err(BuildError::new(
            words::MISSING_GEOMETRY,
            words::AN_EDGE_IT_WAS_GIVEN_IS,
        ));
    }
    let linear = x.extension == SurfaceExtension::Linear;
    let mut out = cx.bodies.clone();
    for (body, places, chosen) in on {
        if body.shape.shape.solids() > 0 {
            let e = BuildError::new(
                words::NOT_A_SURFACE,
                words::EXTEND_SURFACE_GROWS_A_SURFACE_THAT,
            );
            return Err(refusing(e, &places));
        }
        // its strips and the sewing build on the body's own edges: on a copy
        let source = own_copy(&body.shape);
        let made = cad_occt::surfaces::extend(&source.shape, &chosen, x.distance, linear)
            .map_err(|e| refusing(failed(e, words::IT_DOES_NOT_EXTEND_THAT_FAR), &places))?;
        let sewn = name(feature, "extend", &[&source], made).map_err(naming_failure)?;
        if cancel.is_cancelled() {
            return Err(BuildError::cancelled());
        }
        // made one face with the face it carries on where it is one surface
        // (the kernel's `removeSplitter`, kept where it is valid)
        let whole = match cad_occt::refine(&sewn.shape) {
            Ok(m) => {
                let r = name(feature, "extend.refine", &[&sewn], m).map_err(naming_failure)?;
                if r.shape.is_valid_parallel().unwrap_or(false) {
                    carried_on(feature, &sewn, r)
                } else {
                    sewn
                }
            }
            Err(_) => sewn,
        };
        let whole = joined_edges(feature, &source, &chosen, whole);
        out = out.with(body.id, feature, whole);
    }
    Ok(out)
}

/// `whole`, the surface `source` extended past `chosen`, with each edge that
/// ran out to the end of an extended edge made one with what was grown of it:
/// one line, picked and lit as one. Where the extension is not one face with
/// the face it carries on, the edge extended still ends there and they stay
/// two; so they do where one does not run on smoothly into the other.
fn joined_edges(
    feature: u64,
    source: &NamedShape,
    chosen: &[(Kind, u32)],
    whole: NamedShape,
) -> NamedShape {
    let mut ends: Vec<[f64; 3]> = vec![];
    for (i, e) in source.topology.edges.iter().enumerate() {
        let i = i as u32 + 1;
        let extended = chosen.contains(&(Kind::Edge, i))
            || source
                .topology
                .faces_of_edge(i)
                .iter()
                .any(|f| chosen.contains(&(Kind::Face, *f)));
        if extended && !e.degenerated {
            ends.extend([e.start, e.end]);
        }
    }
    // it writes to the curves it joins
    let own = own_copy(&whole);
    let joined = cad_occt::join_edges_at(&own.shape, &ends)
        .ok()
        .and_then(|m| name(feature, "extend.join", &[&whole], m).ok())
        .filter(|j| {
            j.topology.edges.len() < whole.topology.edges.len()
                && j.shape.is_valid_parallel().unwrap_or(false)
        });
    joined.unwrap_or(whole)
}

/// A face the refine made one with the face it carries on is that face,
/// grown, as FreeCAD's refine names it (after the first face it merges)
/// and the kernel credits it (`shape._made_by`: no generated step, the
/// oldest feature its history passes): made by what made the face it
/// carries on, so a running Extend tints its strips alone, not the whole
/// face it grows (the app's flow surface-extend). Its id stays the merge's.
fn carried_on(feature: u64, sewn: &NamedShape, mut refined: NamedShape) -> NamedShape {
    let maker: std::collections::HashMap<cad_topo::ElementId, u64> =
        sewn.faces.iter().map(|f| (f.id, f.made_by)).collect();
    let derivation = refined.derivation.clone();
    for f in std::sync::Arc::make_mut(&mut refined.faces).iter_mut() {
        let Some(d) = derivation.get(&f.id) else {
            continue;
        };
        if d.role != cad_topo::Role::Merged || d.feature != feature {
            continue;
        }
        if let Some(m) = d
            .sources
            .iter()
            .filter_map(|s| maker.get(s))
            .find(|m| **m != feature)
        {
            f.made_by = *m;
        }
    }
    refined
}

/// Where a Thicken's, an Offset's or a Delete Face's handle goes: the
/// first face's middle and its normal (the kernel's `face_arrow`).
pub fn face_arrow(shape: &NamedShape, face: u32) -> Option<([f64; 3], [f64; 3])> {
    cad_occt::surfaces::face_arrow(&shape.shape, face).ok()
}

/// Where an Extend's handle goes: its first open edge's middle and the
/// way out (the kernel's `handle`); none for an edge that is not open.
pub fn edge_handle(shape: &NamedShape, edge: u32) -> Option<([f64; 3], [f64; 3])> {
    cad_occt::surfaces::edge_handle(&shape.shape, edge).ok()
}

/// The box of a body (used by the engine for a feature without a handle).
pub fn centre_of(s: &NamedShape) -> [f64; 3] {
    let (lo, hi) = box_of(s);
    [
        0.5 * (lo[0] + hi[0]),
        0.5 * (lo[1] + hi[1]),
        0.5 * (lo[2] + hi[2]),
    ]
}
