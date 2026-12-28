//! Shell and Draft: features that change the faces of one body, as a
//! fillet does (the body's new state built on its state before it), as
//! the app's kernel builds them (`dressups.build_shell`,
//! `dressups.build_draft`).
//!
//! - **Shell**: FreeCAD's `Part::Thickness`
//!   (PartFeatures.cpp:431, `makeElementThickSolid`,
//!   TopoShapeExpansion.cpp:3078) over `BRepOffsetAPI_MakeThickSolid`:
//!   the picked faces opened, walls `thickness` thick inside the body, or
//!   outside it (`outward`), a skin, sharp where they meet (Join
//!   Intersection), no intersection, no self-intersection; refused when
//!   OCCT makes something that is no solid, nothing, or (inward) no less
//!   than the body.
//! - **Draft** (Neutral Plane draft):
//!   FreeCAD's `PartDesign::Draft` (FeatureDraft.cpp, `makeElementDraft`
//!   TopoShapeExpansion.cpp:4930) over `BRepOffsetAPI_DraftAngle`: the
//!   picked faces tapered by `angle` about where they meet the neutral
//!   plane (a plane, or a flat face: its surface's plane, FreeCAD's
//!   `BRepAdaptor_Surface::Plane`), pulled along its normal, `reversed`
//!   the other way; the first solid of what it makes.
//!
//! Not carried: FreeCAD drops a face it cannot draft and builds the rest
//! when the draft is reversed (FeatureDraft.cpp:318 passes `Reversed` as
//! `makeElementDraft`'s `retry`, TopoShapeExpansion.cpp:4955), so a
//! reversed draft can leave some of its faces as they were, silently.
//! The engine refuses it, naming the face.

use crate::apart::apart;
use crate::bodies::{Bodies, naming_failure, occt_failure};
use crate::resolve::{Cx, Pick, faces_of_body, one};
use crate::target::{Target, refused};
use cad_model::{BuildError, ObjectId};
use cad_occt::Cancel;
use cad_topo::{NamedShape, name};
use cad_words::features::shell as words;
use serde::{Deserialize, Serialize};

/// Shell: `faces` of one body opened, walls `thickness` thick.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shell {
    /// The feature it builds on: its body's state before it.
    pub base: ObjectId,
    pub faces: Vec<Target>,
    /// mm.
    pub thickness: f64,
    /// The walls outside the body.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outward: bool,
    /// Faces of what stays solid inside the walls, an appendage's (a fin, a
    /// wing's root): the walls run under them as if they were not there.
    /// Walls inward only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub solid: Vec<Target>,
    /// The faces the walls follow: every other face of the body but those
    /// opened stays solid, as if it were in `solid`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follow: Vec<Target>,
}

/// Draft: `faces` of one body tapered about `neutral`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub base: ObjectId,
    pub faces: Vec<Target>,
    /// A plane, or a flat face (`resolve::neutral_of`).
    pub neutral: Pick,
    /// Degrees; a negative one leans the other way, as `reversed`.
    pub angle: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reversed: bool,
    /// Where the neutral face is a face of another body: the feature that
    /// left that body as the draft reads it (the last that made or changed
    /// it before the draft, as `base` is its own body's), so the face is
    /// read there and an edit of that body rebuilds the draft. Set where `base` is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neutral_base: Option<ObjectId>,
}

impl Draft {
    pub fn links(&self) -> Vec<ObjectId> {
        let mut v = vec![self.base];
        for l in [self.neutral.links(), self.neutral_base]
            .into_iter()
            .flatten()
        {
            if !v.contains(&l) {
                v.push(l);
            }
        }
        v
    }

    /// The body its neutral face is on, where that is not the drafted body.
    pub fn neutral_body(&self) -> Option<ObjectId> {
        match &self.neutral {
            Pick::Element { target }
                if self.faces.first().is_none_or(|f| f.body != target.body) =>
            {
                Some(target.body)
            }
            _ => None,
        }
    }
}

/// The body faces `faces` are on and their indices there, and each pick's
/// verdict; refused with every unusable pick's reason.
fn faces_on_one_body<'a>(
    faces: &[Target],
    cx: &Cx<'a>,
    what: cad_words::Msg,
    none: impl Into<cad_words::Text>,
) -> Result<(&'a crate::Body, Vec<u32>, crate::Resolved), BuildError> {
    if faces.is_empty() {
        return Err(BuildError::new(words::NO_FACES, none));
    }
    let (picks, body, found) = faces_of_body(cx, faces, what);
    if let Some(e) = refused(&picks) {
        return Err(e);
    }
    let body = body.ok_or_else(|| {
        BuildError::new(
            words::MISSING_GEOMETRY,
            words::SOMETHING_IT_WAS_GIVEN_IS_GONE,
        )
    })?;
    let verdicts = faces
        .iter()
        .cloned()
        .zip(picks.into_iter().map(|p| p.verdict))
        .collect();
    let faces = found.iter().map(|(_, i)| *i).collect();
    Ok((body, faces, verdicts))
}

/// Runs `work` apart (OCCT's draft never asks the cancel token: none of
/// a draft of nine bosses' sides), its failure in the app's words.
fn run_apart(
    cancel: &Cancel,
    name: &'static str,
    words: impl Into<cad_words::Text>,
    work: impl FnOnce() -> cad_occt::Result<cad_occt::Operation> + Send + 'static,
) -> Result<cad_occt::Result<cad_occt::Operation>, BuildError> {
    match apart(cancel, name, work) {
        Some(r) => Ok(r),
        None if cancel.is_cancelled() => Err(BuildError::cancelled()),
        None => Err(BuildError::new(words::DOES_NOT_BUILD, words)),
    }
}

/// Hollows a shell's body (`cx`'s bodies before it).
pub fn shell(
    feature: u64,
    s: &Shell,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, crate::Resolved), BuildError> {
    let before = cx.bodies;
    let t = s.thickness.abs();
    if !t.is_finite() || t < 1e-6 {
        return Err(BuildError::new(
            words::NO_THICKNESS,
            words::A_SHELL_NEEDS_A_THICKNESS,
        ));
    }
    let (body, faces, verdicts) = faces_on_one_body(
        &s.faces,
        cx,
        words::THE_FACE_IT_OPENS,
        words::PICK_THE_FACES_TO_OPEN,
    )?;
    crate::bodies::not_on_sheet(body, words::A_SHELL)?;
    if body.shape.topology.solids != 1 {
        return Err(BuildError::new(
            words::NOT_A_SOLID,
            words::SHELL_WORKS_ON_A_SOLID_BODY,
        ));
    }
    let (kept, verdicts) = kept_solid(s, cx, body, &faces, verdicts)?;
    let (mut named, opened) = if !kept.is_empty() {
        under_solid(feature, s, &body.shape, &faces, &kept, cancel)?
    } else {
        match without_rounds(feature, s, &body.shape, &faces, cancel)? {
            Some(made) => made,
            None => walls(feature, s, &body.shape, &faces, cancel)?,
        }
    };
    // a face it opens leaves the rim, which keeps that face's id: the rim is
    // the shell's, as a face a draft turns is the draft's
    for f in std::sync::Arc::make_mut(&mut named.faces).iter_mut() {
        if opened.contains(&f.id) {
            f.made_by = feature;
        }
    }
    Ok((before.with(body.id, feature, named), verdicts))
}

/// The faces of `body` (1-based) that stay solid inside the walls, from a
/// shell's `solid` and `follow` picks, and every pick's verdict after
/// `verdicts` (those of the faces opened); none where it keeps none solid.
/// A pick on another body, or a face picked in two boxes, is refused.
fn kept_solid(
    s: &Shell,
    cx: &Cx<'_>,
    body: &crate::Body,
    opened: &[u32],
    mut verdicts: crate::Resolved,
) -> Result<(Vec<u32>, crate::Resolved), BuildError> {
    if s.solid.is_empty() && s.follow.is_empty() {
        return Ok((vec![], verdicts));
    }
    if s.outward {
        return Err(BuildError::new(
            words::NOT_OUTWARD,
            words::FACES_KEPT_SOLID_NEED_WALLS_INWARD,
        ));
    }
    let mut picked: Vec<(Vec<u32>, Vec<crate::target::PickVerdict>)> = vec![];
    for (targets, role, what) in [
        (&s.solid, "solid", words::THE_FACE_IT_KEEPS_SOLID),
        (&s.follow, "follow", words::THE_FACE_THE_WALLS_FOLLOW),
    ] {
        let (mut picks, on, found) = crate::resolve::faces_of_body_in(cx, targets, role, what);
        let mut faces: Vec<u32> = vec![];
        for (k, i) in &found {
            if on.is_some_and(|b| b.id != body.id) {
                picks[*k].problem = Some(words::ON_ANOTHER_BODY_THAN_THE.into());
            } else if opened.contains(i) || picked.iter().any(|(f, _)| f.contains(i)) {
                picks[*k].problem = Some(words::IT_IS_PICKED_IN_ANOTHER_BOX.into());
            } else {
                faces.push(*i);
            }
        }
        picked.push((faces, picks));
    }
    let all: Vec<crate::target::PickVerdict> =
        picked.iter().flat_map(|(_, p)| p.iter().cloned()).collect();
    if let Some(e) = refused(&all) {
        return Err(e);
    }
    verdicts.extend(
        s.solid
            .iter()
            .chain(&s.follow)
            .cloned()
            .zip(all.into_iter().map(|p| p.verdict)),
    );
    let (solid, follow) = (&picked[0].0, &picked[1].0);
    let count = body.shape.topology.faces.len() as u32;
    let kept = (1..=count)
        .filter(|f| {
            solid.contains(f) || (!follow.is_empty() && !follow.contains(f) && !opened.contains(f))
        })
        .collect();
    Ok((kept, verdicts))
}

/// The walls of `body` with `faces` (1-based) opened, running under the
/// faces `kept` as if they were not there, which stay solid: the faces round
/// `kept` grown to close over them in a copy (Delete Face's Patch), the copy
/// shelled as a body is, and the hollow it leaves (the copy less its walls)
/// cut from the body. Tried first without a copy, since faces that share no
/// edge under what stays solid do not grow to close over it:
/// only the faces the walls follow offset, and the body cut by them
/// ([`by_sets`]). The faces the copy keeps keep their ids, so the walls
/// are named as the body's would be.
fn under_solid(
    feature: u64,
    s: &Shell,
    body: &NamedShape,
    faces: &[u32],
    kept: &[u32],
    cancel: &Cancel,
) -> Result<(NamedShape, Vec<cad_topo::ElementId>), BuildError> {
    let t = s.thickness.abs();
    if let Some(made) = by_sets(feature, body, faces, kept, t, cancel)? {
        let opened = faces
            .iter()
            .filter_map(|i| body.faces.get(*i as usize - 1).map(|f| f.id))
            .collect();
        return Ok((made, opened));
    }
    let cannot_close = || {
        // walls thicker than a face they follow curves: that is why
        let aside: Vec<u32> = faces.iter().chain(kept).copied().collect();
        too_tight(&body.shape, &aside, t).unwrap_or_else(|| {
            BuildError::new(
                words::THE_GEOMETRY_WOULD_NOT_BUILD,
                words::THE_FACES_ROUND_WHAT_STAYS_SOLID,
            )
        })
    };
    let copy = cad_occt::surfaces::patch_faces(&body.shape, kept, cancel).map_err(|e| match e {
        cad_occt::OcctError::Cancelled => BuildError::cancelled(),
        cad_occt::OcctError::Failed(why) => cannot_close().detail(why),
    })?;
    let copy = name(feature, "shell.solid", &[body], copy).map_err(naming_failure)?;
    if copy.shape.solids() != 1 {
        return Err(cannot_close());
    }
    // the faces opened, as the copy has them
    let open: Vec<u32> = faces
        .iter()
        .filter_map(|i| {
            let id = body.faces.get(*i as usize - 1)?.id;
            let at = copy.faces.iter().position(|f| f.id == id)?;
            Some(at as u32 + 1)
        })
        .collect();
    if open.len() != faces.len() {
        return Err(BuildError::new(
            words::THE_GEOMETRY_WOULD_NOT_BUILD,
            words::A_FACE_IT_OPENS_IS_GROWN,
        ));
    }
    let (made, opened) = match without_rounds(feature, s, &copy, &open, cancel)? {
        Some(made) => made,
        None => walls(feature, s, &copy, &open, cancel)?,
    };
    let hollow = crate::bodies::boolean_unchecked(
        feature,
        cad_occt::Boolean::Cut,
        "shell.hollow",
        words::SHELL,
        &[&copy],
        &[&made],
        cancel,
    )?;
    let kept = crate::bodies::boolean_unchecked(
        feature,
        cad_occt::Boolean::Cut,
        "shell.kept",
        words::SHELL,
        &[body],
        &[&hollow],
        cancel,
    )?;
    let volume = kept.shape.volume().unwrap_or(0.0);
    if kept.shape.solids() != 1 || volume < 1e-9 || !kept.shape.is_valid().unwrap_or(false) {
        return Err(BuildError::new(
            words::THE_GEOMETRY_WOULD_NOT_BUILD,
            words::THE_WALLS_DO_NOT_MAKE_ONE,
        ));
    }
    Ok((kept, opened))
}

/// The walls of `body` with its `faces` (1-based) opened, and the ids of
/// the faces opened, as OCCT's thick solid makes them, else as
/// [`by_its_skin`], [`by_its_edges`] or [`by_sets`] does, the first that comes
/// to walls; as [`by_its_edges`] does first where a crease fades or closes to a
/// knife's edge.
fn walls(
    feature: u64,
    s: &Shell,
    body: &NamedShape,
    faces: &[u32],
    cancel: &Cancel,
) -> Result<(NamedShape, Vec<cad_topo::ElementId>), BuildError> {
    let t = s.thickness.abs();
    let opened_by = |source: &NamedShape, faces: &[u32]| -> Vec<cad_topo::ElementId> {
        faces
            .iter()
            .filter_map(|i| source.faces.get(*i as usize - 1).map(|f| f.id))
            .collect()
    };
    let too_thick = || {
        BuildError::new(
            words::DOES_NOT_FIT,
            words::walls_fmt_mm_thick_do_not(fmt(t)),
        )
    };
    // not known to be too thick: nothing here makes them. No remedy is
    // offered: on a body of knitted freeform faces thinner walls fail alike,
    // and so does an Offset Surface of those faces, OCCT's same offset
    let not_made = || {
        BuildError::new(
            words::THE_GEOMETRY_WOULD_NOT_BUILD,
            words::shell_could_not_make_walls_fmt(fmt(t)),
        )
    };
    // OCCT's offset refuses a surface with a corner in it, a skin of arcs
    // joined smoothly with one by its parameters alone among them, and joins
    // the pieces of one badly, saying done: walls inside such a body are made
    // of its skin, outside it of the pieces, looked at before they are kept
    let corners = cad_occt::surfaces::has_c0(&body.shape);
    let freeform = is_freeform(body);
    // where a crease fades to nothing, or closes to a knife's edge, OCCT's
    // offsets do not join, or join wrong, which it takes many seconds to come
    // to: not asked first there
    let lost = freeform && !s.outward && cad_occt::surfaces::crease_lost(&body.shape, faces);
    if lost && let Some(made) = by_its_edges(feature, body, faces, t, cancel)? {
        return Ok((made, opened_by(body, faces)));
    }
    // each way that joins the skin's offsets itself, the edges' where it has
    // not been tried
    let apart_from_occt = || -> Result<Option<NamedShape>, BuildError> {
        // what they make of faces that offset exactly is held to it exactly
        let fits = |made: &NamedShape| freeform || no_nearer(made, body, faces, t);
        if let Some(made) = by_its_skin(feature, body, faces, t, cancel)? {
            return Ok(Some(made).filter(fits));
        }
        if !lost && let Some(made) = by_its_edges(feature, body, faces, t, cancel)? {
            return Ok(Some(made).filter(fits));
        }
        Ok(by_sets(feature, body, faces, &[], t, cancel)?.filter(fits))
    };
    Ok(if corners && !s.outward {
        let made = apart_from_occt()?.ok_or_else(not_made)?;
        (made, opened_by(body, faces))
    } else {
        let fit = crate::surfaceops::offsettable(feature, "shell.smooth", body)?;
        let (source, open): (&NamedShape, Vec<u32>) = match &fit {
            Some((n, pieces)) => (
                n,
                faces
                    .iter()
                    .flat_map(|i| pieces[*i as usize - 1].iter().copied())
                    .collect(),
            ),
            None => (body, faces.to_vec()),
        };
        match thick(feature, source, body, &open, s, cancel) {
            Ok(Walls::Made(n))
                if fit.is_none()
                    || cad_occt::surfaces::delete_faces(&source.shape, &open).is_ok_and(
                        |kept| {
                            cad_occt::surfaces::lands(&kept.shape, &n.shape, t, true)
                                && n.shape.is_valid().unwrap_or(false)
                        },
                    ) =>
            {
                (n, opened_by(source, &open))
            }
            Ok(Walls::Met) if !corners => return Err(too_thick()),
            // OCCT made nothing of them, or not what was asked
            answer => {
                let by_skin = if s.outward || cancel.is_cancelled() {
                    None
                } else {
                    apart_from_occt()?
                };
                match (by_skin, answer) {
                    (Some(n), _) => (n, opened_by(body, faces)),
                    (None, Ok(_)) if freeform => return Err(not_made()),
                    // OCCT's thick solid says nothing of why it failed on
                    // freeform faces ("command not done"): not that the walls
                    // do not fit, which thinner ones then fail alike
                    (None, Err(e)) if freeform && !e.cancelled => {
                        return Err(not_made().detail(e.detail));
                    }
                    (None, Err(e)) => return Err(e),
                    (None, Ok(_)) => return Err(too_thick()),
                }
            }
        }
    })
}

/// The walls of a body with rounds tighter than the walls are thick, round
/// away from the material inward (a round of 1.5 on an outside edge, walls 2
/// inside) or into it outward: the offset of such a round is turned inside
/// out past its axis, and OCCT's thick solid keeps it and says done, the
/// walls crossing themselves where it is (the floor running out through the
/// wall). There the walls are made in a copy of the body with
/// those rounds taken off (Delete Face's Patch: the faces round them grown to
/// meet), whose walls are what the body's are inside, sharp where a round is
/// tighter than them; the body's outside is put back by keeping what of them
/// is inside the body (outward, outside it). The faces the copy keeps keep
/// their ids, so the walls are named as the body's would be. None where the
/// body has no such round, or a step of it does not come to one valid solid:
/// the walls are then made as before.
fn without_rounds(
    feature: u64,
    s: &Shell,
    body: &NamedShape,
    faces: &[u32],
    cancel: &Cancel,
) -> Result<Option<(NamedShape, Vec<cad_topo::ElementId>)>, BuildError> {
    let t = s.thickness.abs();
    let stopped = || {
        if cancel.is_cancelled() {
            Err(BuildError::cancelled())
        } else {
            Ok(None)
        }
    };
    // a round as tight as the walls are thick offsets to an edge, which OCCT
    // makes: only one tighter (by more than its numbers' noise) is taken off
    let tight: Vec<u32> =
        cad_occt::solids::faces_tighter_than(&body.shape, t * (1.0 - 1e-7), !s.outward)
            .into_iter()
            .filter(|f| !faces.contains(f))
            .collect();
    // rounds: cylinders, cones, spheres and tori, and the freeform patches
    // where they meet (a corner of rounds of three radii) among them; a
    // freeform face alone is no round, and taking it off would grow its
    // neighbours over a part of the body that is not one
    let topology = &body.topology;
    let round = |f: u32| {
        topology
            .faces
            .get(f as usize - 1)
            .is_some_and(|i| (1..=4).contains(&i.surface))
    };
    let tight: Vec<u32> = tight
        .iter()
        .copied()
        .filter(|&f| {
            round(f)
                || topology.edges_of_face(f).iter().any(|&e| {
                    topology
                        .faces_of_edge(e)
                        .iter()
                        .any(|&g| g != f && round(g) && tight.contains(&g))
                })
        })
        .collect();
    if tight.is_empty() {
        return Ok(None);
    }
    let Ok(sharp) = cad_occt::surfaces::patch_faces(&body.shape, &tight, cancel) else {
        return stopped();
    };
    let Ok(sharp) = name(feature, "shell.sharp", &[body], sharp) else {
        return Ok(None);
    };
    if sharp.shape.solids() != 1 {
        return Ok(None);
    }
    // a round taken off adds the corner it rounded (inward; outward, a round
    // into the material takes it away): the copy holds the body (outward,
    // lies inside it). A tight face that is no round, a boss as small as
    // the walls inward or a hole outward, taken off breaks that, and the
    // walls kept would lose the boss or the hole's pillar: such a body is
    // left to the walls made as before
    let within = |inner: &NamedShape, outer: &NamedShape| {
        let whole = inner.shape.volume().unwrap_or(0.0);
        crate::bodies::met(cad_occt::Boolean::Common, &[inner], &[outer], cancel)
            .ok()
            .and_then(|both| both.shape.volume().ok())
            .is_some_and(|v| whole > 1e-9 && (v - whole).abs() <= 1e-6 * whole.max(1.0))
    };
    let held = if s.outward {
        within(&sharp, body)
    } else {
        within(body, &sharp)
    };
    if !held {
        return stopped();
    }
    // the faces opened, as the copy has them
    let open: Vec<u32> = faces
        .iter()
        .filter_map(|i| {
            let id = body.faces.get(*i as usize - 1)?.id;
            let at = sharp.faces.iter().position(|f| f.id == id)?;
            Some(at as u32 + 1)
        })
        .collect();
    if open.len() != faces.len() {
        return Ok(None);
    }
    let Ok((made, opened)) = walls(feature, s, &sharp, &open, cancel) else {
        return stopped();
    };
    let op = if s.outward {
        cad_occt::Boolean::Cut
    } else {
        cad_occt::Boolean::Common
    };
    let Ok(kept) = crate::bodies::boolean_unchecked(
        feature,
        op,
        "shell.rounds",
        words::SHELL,
        &[&made],
        &[body],
        cancel,
    ) else {
        return stopped();
    };
    let volume = kept.shape.volume().unwrap_or(0.0);
    if kept.shape.solids() != 1 || volume < 1e-9 || !kept.shape.is_valid().unwrap_or(false) {
        return Ok(None);
    }
    Ok(Some((kept, opened)))
}

/// Whether a face of `n` is freeform, or built on a curve.
pub(crate) fn is_freeform(n: &NamedShape) -> bool {
    // OCCT's surface types from Bezier on (`FaceInfo::surface`)
    n.topology.faces.iter().any(|f| f.surface >= 5)
}

/// What OCCT's thick solid came to.
enum Walls {
    Made(NamedShape),
    /// The walls met where the body is thinnest ([`walls_met`]).
    Met,
    /// Nothing thinner than the body.
    Nothing,
}

/// OCCT's thick solid of `source` (`body`, or the pieces of it) with its
/// faces `open` (1-based) opened.
fn thick(
    feature: u64,
    source: &NamedShape,
    body: &NamedShape,
    open: &[u32],
    s: &Shell,
    cancel: &Cancel,
) -> Result<Walls, BuildError> {
    let t = s.thickness.abs();
    let offset = if s.outward { t } else { -t };
    let words = words::THE_WALLS_DO_NOT_FIT_IN;
    // it asks its progress between the pairs it intersects (642 times on a
    // plate of nine bosses): stopped from inside, it runs here. One pair of
    // freeform faces of many spans takes it long: apart then, so Stop ends
    // the wait, and on a copy, which it writes to for as long as it runs on
    let copy = is_freeform(source)
        .then(|| crate::profile::private_copy(source))
        .flatten();
    let made = match &copy {
        Some(own) => {
            let (shape, faces, asks) = (own.shape.clone(), open.to_vec(), cancel.clone());
            run_apart(cancel, "OCCT's thick solid", words, move || {
                cad_occt::solids::thick_solid(&shape, &faces, offset, true, &asks)
            })?
        }
        None => cad_occt::solids::thick_solid(&source.shape, open, offset, true, cancel),
    }
    .map_err(|e| occt_failure(e, words::DOES_NOT_FIT, words))?;
    let source = copy.as_ref().unwrap_or(source);
    let named = name(feature, "shell", &[source], made).map_err(naming_failure)?;
    // OCCT makes something of walls thicker than the body, but no solid:
    // a solid, of some volume, and inward less than the body; or gives
    // the body back as it was. The volume is measured only where the
    // walls added no faces (where they did, the shell has its inside
    // walls): measuring a frustum's or a torus's walls was a sixth of a
    // shell's time, more than FreeCAD's whole Part::Thickness spends past
    // OCCT's thick solid
    let fits = named.shape.solids() > 0
        && (named.faces.len() > source.faces.len() || {
            // the body's volume kept with its state: each build of the
            // shell (a drag's every step) reads the same one
            let volume = named.shape.volume().unwrap_or(0.0);
            let before = body.shape.volume().unwrap_or(0.0);
            volume > 1e-9 && (s.outward || volume < before - 1e-9)
        });
    Ok(if !fits {
        Walls::Nothing
    } else if walls_met(&named, source) {
        Walls::Met
    } else {
        Walls::Made(named)
    })
}

/// Walls `t` thick inside `body` made without OCCT's thick solid, with
/// `opened` (1-based) opened: its other faces offset
/// together, as Offset Surface offsets them, that skin carried straight on
/// past the faces opened, the body cut along it, and what is outside it
/// kept. None where a step of it does not come to that.
/// The radius of the tightest curve of `shape`'s faces but `opened`
/// (1-based), round away from its material, where it is tighter than `t`,
/// to a hundredth of a millimetre: None where none is.
fn tightest(shape: &cad_occt::Shape, opened: &[u32], t: f64) -> Option<f64> {
    let tighter = |r: f64| {
        cad_occt::solids::faces_tighter_than(shape, r, true)
            .iter()
            .any(|f| !opened.contains(f))
    };
    if !tighter(t * (1.0 - 1e-7)) {
        return None;
    }
    // (each ask a grid of points over every face: some milliseconds)
    let (mut lo, mut hi) = (0.0, t);
    while hi - lo > 1e-4 {
        let mid = 0.5 * (lo + hi);
        if tighter(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Some((lo * 100.0).round() / 100.0)
}

/// What to say of walls `t` thick where they are thicker than a face of
/// `shape` but `aside` (1-based) curves; None where none is.
fn too_tight(shape: &cad_occt::Shape, aside: &[u32], t: f64) -> Option<BuildError> {
    let radius = tightest(shape, aside, t)?;
    let tight = cad_occt::solids::faces_tighter_than(shape, t * (1.0 - 1e-7), true)
        .into_iter()
        .filter(|f| !aside.contains(f))
        .count();
    Some(BuildError::new(
        words::DOES_NOT_FIT,
        words::shell_could_not_make_walls_tight(tight, fmt(radius), fmt(t)),
    ))
}

fn by_its_skin(
    feature: u64,
    body: &NamedShape,
    opened: &[u32],
    t: f64,
    cancel: &Cancel,
) -> Result<Option<NamedShape>, BuildError> {
    use cad_occt::{Kind, surfaces};
    // what a step says of itself is nothing to say of the shell
    let stopped = || {
        if cancel.is_cancelled() {
            Err(BuildError::cancelled())
        } else {
            Ok(None)
        }
    };
    let kept: Vec<(u32, u32)> = (1..=body.faces.len() as u32)
        .filter(|i| !opened.contains(i))
        .map(|i| (0, i))
        .collect();
    let Ok(walls) = surfaces::delete_faces(&body.shape, opened) else {
        return Ok(None);
    };
    // a face kept that curves as tightly as the walls are thick, or more,
    // offsets inside out (a round of that radius to a line), and OCCT's
    // offset of the skin then runs long on a freeform body before it
    // fails: known at once. Only a round `without_rounds` takes off; a
    // freeform face is none
    if let Some(e) = too_tight(&body.shape, opened, t) {
        return Err(e);
    }
    // apart, and on a copy, as the thick solid is
    let own = crate::profile::private_copy(body).unwrap_or_else(|| body.clone());
    let (shape, asks) = (own.shape.clone(), cancel.clone());
    let Some(Ok(skin)) = apart(cancel, "OCCT's offset", move || {
        surfaces::offset_faces(&[&shape], &kept, -t, &asks)
    }) else {
        return stopped();
    };
    let skin = name(feature, "shell.skin", &[body], skin).map_err(naming_failure)?;
    // faces that meet smoothly, but not quite, offset to faces that miss each
    // other: no skin
    let met = walls
        .shape
        .describe()
        .is_ok_and(|w| joined_sets(&w) >= joined_sets(&skin.topology));
    if !met {
        return Ok(None);
    }
    let Ok(rims) = surfaces::open_edges(&skin.shape) else {
        return Ok(None);
    };
    let rims: Vec<(Kind, u32)> = rims.into_iter().map(|e| (Kind::Edge, e)).collect();
    if rims.is_empty() {
        return Ok(None);
    }
    let before = body.shape.volume().unwrap_or(0.0);
    // a wall that leans at the face it opens puts the skin's rim further
    // inside it than it is thick
    for reach in [2.0 * t, 6.0 * t] {
        let Ok(longer) = surfaces::extend(&skin.shape, &rims, reach, true) else {
            continue;
        };
        let tool = name(feature, "shell.reach", &[&skin], longer).map_err(naming_failure)?;
        let Ok(pieces) = crate::cut::sliced(feature, body, &[&tool], false, false, cancel) else {
            if cancel.is_cancelled() {
                return stopped();
            }
            continue;
        };
        // the walls: the one piece with the faces kept on it
        let on = |n: &NamedShape| {
            surfaces::face_arrow(&walls.shape, 1)
                .ok()
                .and_then(|(p, _)| n.shape.distances_of(&[p]).ok())
                .is_some_and(|d| d[0] < 1e-5)
        };
        if pieces.len() < 2 {
            continue;
        }
        let mut outside = pieces.into_iter().filter(on);
        let (Some(wall), None) = (outside.next(), outside.next()) else {
            continue;
        };
        let volume = wall.shape.volume().unwrap_or(0.0);
        if wall.shape.solids() == 1
            && volume > 1e-9
            && volume < before - 1e-9
            && surfaces::lands(&walls.shape, &wall.shape, -t, true)
            && wall.shape.is_valid().unwrap_or(false)
        {
            return Ok(Some(wall));
        }
    }
    Ok(None)
}

/// Walls `t` thick inside `body` with `opened` (1-based) opened, their inside
/// built from the body's edges: the other faces offset together, each two
/// joined along a line walked from the edge they share, and all carried on
/// past the faces opened (`cad_occt::surfaces::mitred_skin`); the body
/// cut by that sheet, and the pieces of it that keep the walls' thickness from
/// its skin, the hollow, taken away. OCCT joins two offsets by intersecting
/// their surfaces, and loses the line where the crease between them fades to
/// nothing: it leaves both untrimmed and says done. None
/// where a step of it does not come to that.
fn by_its_edges(
    feature: u64,
    body: &NamedShape,
    opened: &[u32],
    t: f64,
    cancel: &Cancel,
) -> Result<Option<NamedShape>, BuildError> {
    use cad_occt::surfaces;
    let stopped = || {
        if cancel.is_cancelled() {
            Err(BuildError::cancelled())
        } else {
            Ok(None)
        }
    };
    let Ok(skin) = surfaces::delete_faces(&body.shape, opened) else {
        return Ok(None);
    };
    let Ok(sets) = skin.shape.describe().map(|w| joined_sets(&w)) else {
        return Ok(None);
    };
    let before = body.shape.volume().unwrap_or(0.0);
    let tolerance = (0.02 * t).clamp(1e-3, 0.05);
    // the inside of a wall that leans at the face it opens goes on past that
    // face the further the more it leans
    for reach in [3.0 * t, 12.0 * t] {
        // apart, as every offset here is; it only reads the body
        let (shape, open, asks) = (body.shape.clone(), opened.to_vec(), cancel.clone());
        let Some(Ok(sheet)) = apart(cancel, "the walls' inside", move || {
            surfaces::mitred_skin(&shape, &open, -t, reach, tolerance, &asks)
        }) else {
            return stopped();
        };
        let sheet = name(feature, "shell.edges", &[body], sheet).map_err(naming_failure)?;
        // as joined as the faces it is the offset of
        if joined_sets(&sheet.topology) > sets {
            return Ok(None);
        }
        // cut by the sheet whole, then by each of its faces apart, which cut
        // each other too: walls so thick that a face between two others has
        // no inside left (a bow's stem) have those two cross each other
        for apart in [false, true] {
            let Ok(pieces) = crate::cut::sliced(feature, body, &[&sheet], apart, false, cancel)
            else {
                if cancel.is_cancelled() {
                    return stopped();
                }
                continue;
            };
            let hollow: Vec<NamedShape> = pieces
                .into_iter()
                .filter(|p| clears(&p.shape, p.faces.len(), &skin.shape, WHOLE * t))
                .collect();
            if hollow.is_empty() {
                continue;
            }
            let hollow: Vec<&NamedShape> = hollow.iter().collect();
            let Ok(walls) = crate::bodies::boolean_unchecked(
                feature,
                cad_occt::Boolean::Cut,
                "shell.sets",
                words::SHELL,
                &[body],
                &hollow,
                cancel,
            ) else {
                continue;
            };
            let volume = walls.shape.volume().unwrap_or(0.0);
            if walls.shape.solids() == 1
                && volume > 1e-9
                && volume < before - 1e-9
                && (surfaces::lands(&skin.shape, &walls.shape, -t, true)
                    || no_thicker(&walls, body, &skin.shape, t))
                && walls.shape.is_valid().unwrap_or(false)
            {
                return Ok(Some(walls));
            }
        }
    }
    stopped()
}

/// How near the skin a hollow made whole may come, of the walls' thickness:
/// all of it, but for what its joins are sewn within.
const WHOLE: f64 = 0.999;

/// Whether the walls of `body` under the middle of each face of its `skin`
/// are `t` thick and no thicker, as they would be where a pocket the walls'
/// inside did not close off was left solid. A face whose inside is not there,
/// others' walls having met under it (a bow's stem between its sides), or that
/// leans out over a face opened, says nothing.
fn no_thicker(walls: &NamedShape, body: &NamedShape, skin: &cad_occt::Shape, t: f64) -> bool {
    let (Some(on), Ok(faces)) = (
        its_faces(&walls.shape, walls.faces.len()),
        skin.describe().map(|w| w.faces.len()),
    ) else {
        return false;
    };
    let far = |s: &cad_occt::Shape, p: [f64; 3]| s.distances_of(&[p]).map(|d| d[0]);
    (1..=faces as u32).all(|f| {
        let Ok((p, n)) = cad_occt::surfaces::face_arrow(skin, f) else {
            return false;
        };
        let under = std::array::from_fn(|k| p[k] - n[k] * t);
        // (below nothing where OCCT could not measure it)
        far(skin, under).is_ok_and(|d| (0.0..WHOLE * t).contains(&d))
            || body.shape.classify(under, 1e-6) == Ok(cad_occt::State::Out)
            || far(&on, under).is_ok_and(|d| (0.0..(1e-3 * t).max(1e-3)).contains(&d))
    })
}

/// Whether no inside face of `walls`, `t` thick in `body` with its faces
/// `opened` (1-based) opened, is nearer a face kept than they are thick, for
/// a body whose faces offset exactly: each way of making walls takes what is
/// within a share of their thickness of right, as a freeform offset is only
/// near its own, and between two flat faces nearer than twice the walls the
/// offsets, having passed each other by less than that, left a slit where
/// there is no room for a hollow (a plate 2 thick, walls
/// 1.001, a slit of 0.002).
fn no_nearer(walls: &NamedShape, body: &NamedShape, opened: &[u32], t: f64) -> bool {
    let Ok(skin) = cad_occt::surfaces::delete_faces(&body.shape, opened) else {
        return false;
    };
    let Some(outside) = its_faces(&body.shape, body.faces.len()) else {
        return false;
    };
    let slack = 1e-6 * (1.0 + t);
    (1..=walls.faces.len() as u32).all(|f| {
        let Ok((p, _)) = cad_occt::surfaces::face_arrow(&walls.shape, f) else {
            return false;
        };
        let far = |s: &cad_occt::Shape| s.distances_of(&[p]).map(|d| d[0]);
        // on the body itself: its skin, or the walls' rim on a face opened
        far(&outside).is_ok_and(|d| (0.0..slack).contains(&d))
            || far(&skin.shape).is_ok_and(|d| d >= t - slack)
    })
}

/// The `count` faces of the solid `piece`, without what they close.
fn its_faces(piece: &cad_occt::Shape, count: usize) -> Option<cad_occt::Shape> {
    use cad_occt::{Kind, Shape, solids::sub_shape_made};
    let faces: Option<Vec<Shape>> = (1..=count as u32)
        .map(|f| Some(sub_shape_made(piece, Kind::Face, f, false).ok()?.shape))
        .collect();
    Shape::compound(faces?.iter()).ok()
}

/// Walls `t` thick inside `body` with `opened` (1-based) opened, made as one
/// makes them by hand where the body's faces meet at creases its skin's offset
/// does not join across: the faces kept in sets joined
/// smoothly, each set offset inward on its own (Offset Surface), the body cut
/// by all of them, each carried on past where it stops short (Cut's reach), so the offsets trim each other where they cross; the
/// pieces of the body that do not come to its skin are the hollow, taken
/// away. The faces `solid` (1-based) are kept solid: not offset, and what they
/// leave open in the offsets closed ([`without_holes`], [`closed_over`]).
/// None where a step of it does not come to that.
fn by_sets(
    feature: u64,
    body: &NamedShape,
    opened: &[u32],
    solid: &[u32],
    t: f64,
    cancel: &Cancel,
) -> Result<Option<NamedShape>, BuildError> {
    use cad_occt::surfaces;
    let stopped = || {
        if cancel.is_cancelled() {
            Err(BuildError::cancelled())
        } else {
            Ok(None)
        }
    };
    let kept: Vec<u32> = (1..=body.faces.len() as u32)
        .filter(|i| !opened.contains(i) && !solid.contains(i))
        .collect();
    let sets = smooth_sets(&body.shape, &body.topology, &kept);
    // one set: its skin's offset, which `by_its_skin` tried
    if sets.is_empty() || (sets.len() < 2 && solid.is_empty()) {
        return Ok(None);
    }
    let Ok(skin) = surfaces::delete_faces(&body.shape, opened) else {
        return Ok(None);
    };
    // OCCT's offset writes to the shape it is given, and one a stop left runs
    // on while the next build reads the body: it is given a copy
    let own = crate::profile::private_copy(body).unwrap_or_else(|| body.clone());
    // each set's offset; OCCT's of a set joined smoothly round a small face
    // (a step's) can fail on its numbers' last digits: such a set loses its
    // smallest face, offset after in a set of the faces so taken off
    let offset = |set: &[u32]| -> Option<(cad_occt::Operation, NamedShape)> {
        let whole = without_holes(feature, &own, set, solid);
        let (source, faces): (NamedShape, Vec<(u32, u32)>) = match whole {
            Some(sheet) => {
                let n = sheet.faces.len() as u32;
                (sheet, (1..=n).map(|f| (0, f)).collect())
            }
            None => (own.clone(), set.iter().map(|f| (0, *f)).collect()),
        };
        let (shape, asks) = (source.shape.clone(), cancel.clone());
        apart(cancel, "OCCT's offset", move || {
            surfaces::offset_faces(&[&shape], &faces, -t, &asks)
        })
        .and_then(Result::ok)
        .map(|made| (made, source))
    };
    let area = |f: u32| body.shape.face_props(f).map_or(0.0, |(a, _)| a);
    let mut sheets: Vec<NamedShape> = vec![];
    let mut flared = false;
    for set in sets {
        // where it flares into what stays solid, not along the flare
        let back = match solid.is_empty() {
            true => None,
            false => cut_back(feature, &own, &set, solid, t, cancel)?,
        };
        flared |= back.is_some();
        if let Some(Some(sheet)) = back {
            sheets.push(sheet);
            continue;
        }
        // a face that curves tighter than the walls are thick offsets inside
        // out, and OCCT runs long before it fails: not tried
        if !solid.is_empty()
            && cad_occt::solids::faces_tighter_than(&body.shape, t * (1.0 - 1e-7), true)
                .iter()
                .any(|f| set.contains(f))
        {
            return stopped();
        }
        // the set's offsets: itself, else in pieces as above
        let mut pieces: Vec<NamedShape> = vec![];
        let rim = rim_of(body, &set, solid);
        let mut queue = vec![set];
        for _round in 0..8 {
            let mut peeled: Vec<u32> = vec![];
            while let Some(set) = queue.pop() {
                if let Some((sheet, source)) = offset(&set) {
                    pieces.push(
                        name(feature, "shell.set", &[&source], sheet).map_err(naming_failure)?,
                    );
                    continue;
                }
                if cancel.is_cancelled() || set.len() == 1 {
                    return stopped();
                }
                let Some(&least) = set.iter().min_by(|a, b| area(**a).total_cmp(&area(**b))) else {
                    return stopped();
                };
                peeled.push(least);
                let rest: Vec<u32> = set.iter().copied().filter(|f| *f != least).collect();
                queue.extend(smooth_sets(&body.shape, &body.topology, &rest));
            }
            if peeled.is_empty() {
                break;
            }
            queue = smooth_sets(&body.shape, &body.topology, &peeled);
        }
        if !queue.is_empty() {
            return stopped();
        }
        // pieces of one set joined smoothly meet edge to edge, tangent: sewn
        // into one sheet, as a knit joins them, since a cut by two sheets
        // that touch along a tangent runs on for minutes
        if pieces.len() == 1 {
            for piece in pieces {
                sheets.push(closed_over(feature, &rim, t, piece, cancel)?);
            }
            continue;
        }
        let shapes: Vec<&cad_occt::Shape> = pieces.iter().map(|p| &p.shape).collect();
        let tolerance = (0.02 * t).clamp(1e-3, 0.05);
        let Ok(sewn) = cad_occt::fills::sew(&shapes, tolerance, cancel) else {
            return stopped();
        };
        let inputs: Vec<&NamedShape> = pieces.iter().collect();
        let sewn = name(feature, "shell.sewn", &inputs, sewn).map_err(naming_failure)?;
        if joined_sets(&sewn.topology) != 1 {
            return stopped();
        }
        sheets.push(closed_over(feature, &rim, t, sewn, cancel)?);
    }
    // cut by the sheets, each carried on: by Cut's reach, or where faces are
    // kept solid straight past its rim, as `by_its_skin` carries its skin
    // (Cut's reach does not carry a sheet filled under them through the body,
    // and runs long before it says so)
    let mut tries: Vec<(Vec<NamedShape>, bool)> = vec![];
    if solid.is_empty() {
        tries.push((sheets, true));
    } else {
        for reach in [2.0 * t, 6.0 * t] {
            let mut longer = vec![];
            for sheet in &sheets {
                let rims: Vec<(cad_occt::Kind, u32)> = surfaces::open_edges(&sheet.shape)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|e| (cad_occt::Kind::Edge, e))
                    .collect();
                let Ok(made) = surfaces::extend(&sheet.shape, &rims, reach, true) else {
                    break;
                };
                longer.push(name(feature, "shell.reach", &[sheet], made).map_err(naming_failure)?);
            }
            if longer.len() == sheets.len() {
                tries.push((longer, false));
            }
        }
    }
    let before = body.shape.volume().unwrap_or(0.0);
    for (tools, reach) in &tries {
        if cancel.is_cancelled() {
            return stopped();
        }
        let tools: Vec<&NamedShape> = tools.iter().collect();
        let Ok(pieces) = crate::cut::sliced(feature, body, &tools, false, *reach, cancel) else {
            continue;
        };
        // where the skin flares into what stays solid the hollow may come too
        // near it: held to the thickness
        let least = if flared { THIN } else { 0.5 };
        // the hollow: what keeps away from the skin (by the walls'
        // thickness, where they are whole)
        let hollow: Vec<NamedShape> = pieces
            .into_iter()
            .filter(|p| clears(&p.shape, p.faces.len(), &skin.shape, least * t))
            .collect();
        if hollow.is_empty() {
            continue;
        }
        let hollow: Vec<&NamedShape> = hollow.iter().collect();
        let Ok(walls) = crate::bodies::boolean_unchecked(
            feature,
            cad_occt::Boolean::Cut,
            "shell.sets",
            words::SHELL,
            &[body],
            &hollow,
            cancel,
        ) else {
            continue;
        };
        let volume = walls.shape.volume().unwrap_or(0.0);
        if walls.shape.solids() == 1
            && volume > 1e-9
            && volume < before - 1e-9
            && walls.shape.is_valid().unwrap_or(false)
        {
            return Ok(Some(walls));
        }
    }
    stopped()
}

/// Whether every one of the `count` faces of the solid `piece` keeps
/// `distance` from `skin`: its faces, not the solid, since OCCT can take a
/// corner of the skin well outside a large freeform solid to be inside it.
fn clears(piece: &cad_occt::Shape, count: usize, skin: &cad_occt::Shape, distance: f64) -> bool {
    let Some(faces) = its_faces(piece, count) else {
        return false;
    };
    match faces.within(skin, distance) {
        Ok(near) => !near,
        // OCCT cannot measure some faces an offset made: points on them, then
        Err(_) => faces
            .sample(8, 8)
            .and_then(|points| skin.distances_of(&points))
            .is_ok_and(|d| !d.is_empty() && d.iter().all(|d| *d >= distance)),
    }
}

/// The faces `set` (1-based) of `body` as a surface of their own, the holes
/// the faces `solid` leave in it closed: a wing's root inside one face. None
/// where they leave none, or one does not close.
fn without_holes(
    feature: u64,
    body: &NamedShape,
    set: &[u32],
    solid: &[u32],
) -> Option<NamedShape> {
    use cad_occt::surfaces;
    let t = &body.topology;
    // the edges the set meets the solid's faces along, in loops
    let mut left: Vec<u32> = (1..=t.edges.len() as u32)
        .filter(|&e| {
            let on = t.faces_of_edge(e);
            !t.edges[e as usize - 1].degenerated
                && on.iter().any(|f| set.contains(f))
                && on.iter().any(|f| solid.contains(f))
        })
        .collect();
    let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5);
    let mut holes: Vec<[f64; 3]> = vec![];
    while let Some(first) = left.pop() {
        let (from, mut at) = {
            let e = &t.edges[first as usize - 1];
            (e.start, e.end)
        };
        while !near(from, at) {
            let Some(k) = left.iter().position(|&e| {
                let e = &t.edges[e as usize - 1];
                near(e.start, at) || near(e.end, at)
            }) else {
                break;
            };
            let e = &t.edges[left.swap_remove(k) as usize - 1];
            at = if near(e.start, at) { e.end } else { e.start };
        }
        if near(from, at) {
            holes.push(t.edges[first as usize - 1].middle);
        }
    }
    if holes.is_empty() {
        return None;
    }
    let others: Vec<u32> = (1..=t.faces.len() as u32)
        .filter(|f| !set.contains(f))
        .collect();
    let sheet = surfaces::delete_faces(&body.shape, &others).ok()?;
    let sheet = name(feature, "shell.alone", &[body], sheet).ok()?;
    let edges = &sheet.topology.edges;
    let picks: Vec<u32> = holes
        .iter()
        .filter_map(|m| {
            let at = edges.iter().position(|e| near(e.middle, *m))?;
            Some(at as u32 + 1)
        })
        .collect();
    if picks.len() != holes.len() {
        return None;
    }
    let closed = surfaces::remove_holes(&sheet.shape, &picks).ok()?;
    name(feature, "shell.closed", &[&sheet], closed).ok()
}

/// How near two edges' ends round a gap are one, for walls `t` thick: wider
/// than a modelling tolerance, since a round's corner, and an offset's, can
/// miss the edge beside it by some hundredths of a millimetre.
fn meeting(t: f64) -> f64 {
    (0.05 * t).clamp(1e-3, 0.1)
}

/// The open edges `left` (1-based) of `sheet` in runs joined end to end (their
/// ends within `reach`), each with its two ends where it does not close.
#[allow(clippy::type_complexity)]
fn runs_of(
    sheet: &cad_occt::Topology,
    left: &mut Vec<u32>,
    reach: f64,
) -> Vec<(Vec<u32>, Option<[[f64; 3]; 2]>)> {
    let off = |a: [f64; 3], b: [f64; 3]| {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    let ends = |o: u32| {
        let e = &sheet.edges[o as usize - 1];
        (e.start, e.end)
    };
    let mut runs = vec![];
    while let Some(first) = left.pop() {
        let mut run = vec![first];
        let (mut from, mut to) = ends(first);
        while off(from, to) >= reach {
            // the nearest end, not the first in reach: two gaps can all but
            // touch (a mirrored body's, at its middle)
            let next = left
                .iter()
                .enumerate()
                .flat_map(|(k, &o)| {
                    let (a, b) = ends(o);
                    // (which edge, the end it goes on to, whether on from
                    // `to`, how far off)
                    [
                        (k, b, true, off(a, to)),
                        (k, a, true, off(b, to)),
                        (k, b, false, off(a, from)),
                        (k, a, false, off(b, from)),
                    ]
                })
                .min_by(|a, b| a.3.total_cmp(&b.3))
                .filter(|n| n.3 < reach);
            let Some((k, on, ahead, _)) = next else { break };
            run.push(left.swap_remove(k));
            if ahead {
                to = on;
            } else {
                from = on;
            }
        }
        runs.push((run, (off(from, to) >= reach).then_some([from, to])));
    }
    runs
}

/// The gap the open edges `run` (1-based) of `sheet` go round filled as Velar
/// fills, tangent to the sheet or only meeting it, straight across where the
/// run is open (`across`, its ends); None where it does not fill.
fn filled(
    feature: u64,
    sheet: &NamedShape,
    run: &[u32],
    across: Option<[[f64; 3]; 2]>,
    tangent: bool,
    cancel: &Cancel,
) -> Result<Option<NamedShape>, BuildError> {
    use crate::surface::{Contact, Given};
    use cad_occt::{Kind, fills, solids};
    let mut given: Vec<Given> = vec![];
    let mut contact = vec![];
    for &o in run {
        let Some(&face) = sheet.topology.faces_of_edge(o).first() else {
            return Ok(None);
        };
        let (Ok(edge), Ok(beside)) = (
            solids::sub_shape_made(&sheet.shape, Kind::Edge, o, false),
            solids::sub_shape_made(&sheet.shape, Kind::Face, face, false),
        ) else {
            return Ok(None);
        };
        given.push(Given {
            edge: name(feature, "shell.gap", &[sheet], edge).map_err(naming_failure)?,
            closed: false,
            face: tangent.then_some(beside.shape),
            two: None,
        });
        contact.push(if tangent {
            Contact::Tangent
        } else {
            Contact::Contact
        });
    }
    if let Some([a, b]) = across {
        let Ok(line) = fills::bezier_edge(&[a[0], a[1], a[2], b[0], b[1], b[2]]) else {
            return Ok(None);
        };
        given.push(Given {
            edge: name(feature, "shell.across", &[], line).map_err(naming_failure)?,
            closed: false,
            face: None,
            two: None,
        });
        contact.push(Contact::Contact);
    }
    let shapes: Vec<&cad_occt::Shape> = given.iter().map(|g| &g.edge.shape).collect();
    let Ok(facts) = fills::edge_facts(&shapes) else {
        return Ok(None);
    };
    let joined = vec![None; given.len()];
    match crate::velar::fill_round(
        feature,
        "shell.under",
        false,
        None,
        &given,
        &facts,
        &contact,
        &joined,
        &[],
        0,
        false,
        cancel,
    ) {
        Ok((patch, ..)) => Ok(Some(patch)),
        Err(e) if e.cancelled => Err(e),
        Err(_) => Ok(None),
    }
}

/// How steeply the skin may climb into the gap it is cut back from (the sine
/// of the angle): steeper, what fills the gap runs up into what stays solid,
/// and is not worth filling to find out.
const STEEP: f64 = 0.9;

/// The least of their thickness the walls may come down to under what stays
/// solid, where they are filled across and are not the skin's own offset.
const THIN: f64 = 0.9;

/// The walls' sheet under the faces `set` (1-based) of `body`, `t` inward,
/// where the skin flares up into what stays solid (`solid`; a fin's
/// fairing): it runs straight on under it, not up the flare, which at some
/// thickness curves tighter than the walls are thick, its offset inside out,
/// or climbs into the fin and comes too near its faces. The set is cut back
/// by a box round each gap, that offset, and the gap filled tangent to it;
/// the smallest box whose fill keeps the walls' thickness. None where
/// nothing flares; none in that where it does and no box will do.
fn cut_back(
    feature: u64,
    body: &NamedShape,
    set: &[u32],
    solid: &[u32],
    t: f64,
    cancel: &Cancel,
) -> Result<Option<Option<NamedShape>>, BuildError> {
    use cad_occt::{fills, prism, solids, surfaces};
    let whole = match without_holes(feature, body, set, solid) {
        Some(sheet) => sheet,
        None => {
            let others: Vec<u32> = (1..=body.topology.faces.len() as u32)
                .filter(|f| !set.contains(f))
                .collect();
            match surfaces::delete_faces(&body.shape, &others) {
                Ok(m) => name(feature, "shell.alone", &[body], m).map_err(naming_failure)?,
                Err(_) => return Ok(None),
            }
        }
    };
    let topology = whole.topology.clone();
    let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5);
    let beside: Vec<[f64; 3]> = (1..=body.topology.edges.len() as u32)
        .filter(|&e| {
            let on = body.topology.faces_of_edge(e);
            on.iter().any(|f| set.contains(f)) && on.iter().any(|f| solid.contains(f))
        })
        .map(|e| body.topology.edges[e as usize - 1].middle)
        .collect();
    let mut left: Vec<u32> = (1..=topology.edges.len() as u32)
        .filter(|&e| {
            let edge = &topology.edges[e as usize - 1];
            !edge.degenerated && beside.iter().any(|m| near(*m, edge.middle))
        })
        .collect();
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |v: [f64; 3]| {
        let l = dot(v, v).sqrt();
        (l > 1e-9).then(|| v.map(|x| x / l))
    };
    // each gap's points, and the box's axes: along the gap, across it, and
    // the way the skin flares out of it
    let mut gaps: Vec<(Vec<[f64; 3]>, [[f64; 3]; 3], Option<[f64; 3]>)> = vec![];
    let gap_edges = left.clone();
    for (run, open) in runs_of(&topology, &mut left, meeting(t)) {
        let Some(out) = flares(&whole.shape, &topology, &run).and_then(unit) else {
            continue;
        };
        // along each edge, not its ends alone: one edge may go all the way
        // round the gap (a round post's)
        let points: Vec<[f64; 3]> = run
            .iter()
            .flat_map(|&e| whole.shape.edge_points(e, 16).unwrap_or_default())
            .collect();
        let mut along = [0.0; 3];
        for a in &points {
            for b in &points {
                let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                if dot(d, d) > dot(along, along) {
                    along = d;
                }
            }
        }
        let Some(along) = unit(along) else { continue };
        let up = dot(out, along);
        let Some(up) = unit([0, 1, 2].map(|k| out[k] - up * along[k])) else {
            continue;
        };
        let across = [
            up[1] * along[2] - up[2] * along[1],
            up[2] * along[0] - up[0] * along[2],
            up[0] * along[1] - up[1] * along[0],
        ];
        let open = open.map(|[a, b]| [0, 1, 2].map(|k| 0.5 * (a[k] + b[k])));
        gaps.push((points, [along, across, up], open));
    }
    if gaps.is_empty() {
        return Ok(None);
    }
    // carried on past the faces opened before it is offset: an offset ends
    // short of a rim that is not square to the skin, and carried on from
    // there straight it leaves a skin that curves too thin a wall
    let past = t;
    let rims: Vec<(cad_occt::Kind, u32)> = surfaces::open_edges(&whole.shape)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| !gap_edges.contains(e))
        .map(|e| (cad_occt::Kind::Edge, e))
        .collect();
    // in its own surfaces, each face one with what it grew where it can be
    // (a fairing's strip stays a face of its own): many faces are slower to
    // offset. Faces that grew apart a little past the rim are sewn there, or
    // the offset opens the slit between them back into the body
    let long = surfaces::extend(&whole.shape, &rims, past, false)
        .ok()
        .and_then(|m| name(feature, "shell.past", &[&whole], m).ok())
        .and_then(|l| {
            let one = cad_occt::refine(&l.shape).ok()?;
            let one = name(feature, "shell.past.one", &[&l], one).ok()?;
            let sewn = fills::sew(&[&one.shape], (0.05 * t).max(1e-3), cancel).ok()?;
            name(feature, "shell.past.sewn", &[&one], sewn).ok()
        })
        .filter(|l| joined_sets(&l.topology) == 1 && l.shape.is_valid().unwrap_or(false));
    let skin = long.as_ref().unwrap_or(&whole);
    let rest: Vec<u32> = (1..=body.faces.len() as u32)
        .filter(|f| !solid.contains(f))
        .collect();
    let Ok(stays) = surfaces::delete_faces(&body.shape, &rest) else {
        return Ok(None);
    };
    // the widest gap, across
    let width = gaps
        .iter()
        .map(|(points, axes, _)| {
            let at = points.iter().map(|p| dot(*p, axes[1]));
            at.clone().fold(f64::MIN, f64::max) - at.fold(f64::MAX, f64::min)
        })
        .fold(0.0, f64::max);
    for scale in [1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 9.0, 13.0, 20.0] {
        if cancel.is_cancelled() {
            return Err(BuildError::cancelled());
        }
        let r = scale * t;
        let mut boxes: Vec<NamedShape> = vec![];
        for (points, axes, open) in &gaps {
            let mut lo = [f64::MAX; 3];
            let mut hi = [f64::MIN; 3];
            for p in points {
                for k in 0..3 {
                    lo[k] = lo[k].min(dot(*p, axes[k]));
                    hi[k] = hi[k].max(dot(*p, axes[k]));
                }
            }
            // down as far as the flare may fall over `r`, up past the gap
            // and where the gap runs out through a face opened, past the end
            // of the skin carried on
            let mut from = [lo[0] - r, lo[1] - r, lo[2] - 2.0 * r];
            let mut to = [hi[0] + r, hi[1] + r, hi[2] + r];
            if let Some(open) = open {
                if 2.0 * dot(*open, axes[0]) > lo[0] + hi[0] {
                    to[0] += 2.0 * past;
                } else {
                    from[0] -= 2.0 * past;
                }
                to[2] += past;
            }
            let corner = [0, 1, 2].map(|k| (0..3).map(|a| from[a] * axes[a][k]).sum::<f64>());
            let side = |a: usize| axes[a].map(|x| x * (to[a] - from[a]));
            let along = side(0);
            let line = fills::bezier_edge(&[
                corner[0],
                corner[1],
                corner[2],
                corner[0] + along[0],
                corner[1] + along[1],
                corner[2] + along[2],
            ]);
            let solid = line
                .and_then(|l| prism(&l.shape, side(1), cancel))
                .and_then(|f| prism(&f.shape, side(2), cancel));
            let Ok(solid) = solid else { return Ok(None) };
            let Ok(solid) = NamedShape::roots(feature, solid.shape) else {
                return Ok(None);
            };
            boxes.push(solid);
        }
        let tools: Vec<&NamedShape> = boxes.iter().collect();
        let inputs: Vec<&NamedShape> = std::iter::once(skin).chain(&boxes).collect();
        let Ok(cut) = crate::bodies::met(cad_occt::Boolean::Cut, &[skin], &tools, cancel) else {
            continue;
        };
        let cut = name(feature, "shell.back", &inputs, cut).map_err(naming_failure)?;
        let sets = joined_sets(&cut.topology);
        let tight = solids::faces_tighter_than(&cut.shape, t * (1.0 - 1e-7), true);
        let mut at_box: Vec<u32> = vec![];
        for e in surfaces::open_edges(&cut.shape).unwrap_or_default() {
            let m = cut.topology.edges[e as usize - 1].middle;
            if boxes
                .iter()
                .any(|b| b.shape.distances_of(&[m]).is_ok_and(|d| d[0] < 1e-3))
            {
                at_box.push(e);
            }
        }
        if sets != 1 || !tight.is_empty() || at_box.is_empty() {
            continue;
        }
        // slivers of the flare left beside the box: more gaps than there were
        if runs_of(&cut.topology, &mut at_box.clone(), meeting(t)).len() > gaps.len() {
            continue;
        }
        // how steeply the skin still climbs into the gap where it was cut
        let climbs = at_box
            .iter()
            .filter_map(|&e| surfaces::edge_handle(&cut.shape, e).ok())
            .map(|(at, out)| {
                let box_of = gaps.iter().zip(&boxes).min_by(|a, b| {
                    let off =
                        |b: &NamedShape| b.shape.distances_of(&[at]).map_or(f64::MAX, |d| d[0]);
                    off(a.1).total_cmp(&off(b.1))
                });
                box_of.map_or(1.0, |((_, axes, _), _)| dot(out, axes[2]))
            })
            .collect::<Vec<f64>>();
        if climbs.iter().any(|c| *c > STEEP) {
            continue;
        }
        let faces: Vec<(u32, u32)> = (1..=cut.faces.len() as u32).map(|f| (0, f)).collect();
        let (shape, asks) = (cut.shape.clone(), cancel.clone());
        let Some(Ok(made)) = apart(cancel, "OCCT's offset", move || {
            surfaces::offset_faces(&[&shape], &faces, -t, &asks)
        }) else {
            continue;
        };
        let sheet = name(feature, "shell.set", &[&cut], made).map_err(naming_failure)?;
        let rim: Vec<([f64; 3], f64, bool)> = surfaces::open_edges(&cut.shape)
            .unwrap_or_default()
            .into_iter()
            .map(|e| {
                let edge = &cut.topology.edges[e as usize - 1];
                (edge.middle, edge.length, at_box.contains(&e))
            })
            .collect();
        // tangent, else only meeting it: a kink inside, over a small box,
        // is better than a larger box, whose fill leaves more material
        for tangent in [true, false] {
            let Some((sheet, patches)) =
                gaps_filled(feature, &rim, t, &sheet, tangent, Some(gaps.len()), cancel)?
            else {
                continue;
            };
            // how near the skin the fill comes, and how far from it
            let thin = patches
                .iter()
                .map(|p| p.shape.distance_to(&whole.shape).unwrap_or(0.0))
                .fold(t, f64::min);
            if thin < THIN * t {
                continue;
            }
            if cancel.is_cancelled() {
                return Err(BuildError::cancelled());
            }
            // (a few points: a sag is broad, and each is measured to a whole
            // freeform skin, milliseconds apiece)
            let deep = patches
                .iter()
                .filter_map(|p| p.shape.sample(2, 8).ok())
                .filter_map(|points| whole.shape.distances_of(&points).ok())
                .flatten()
                .fold(0.0, f64::max);
            // under the middle of the gap it is half its width away, and the
            // height of what is left of the flare: deeper, it sags into the
            // hollow, and leaves far more material than walls
            if deep > t + 0.5 * width + 0.5 * r {
                continue;
            }
            if cancel.is_cancelled() {
                return Err(BuildError::cancelled());
            }
            // carried on past its rim, as the cut carries it, it keeps clear
            // of what stays solid
            let rims: Vec<(cad_occt::Kind, u32)> = surfaces::open_edges(&sheet.shape)
                .unwrap_or_default()
                .into_iter()
                .map(|e| (cad_occt::Kind::Edge, e))
                .collect();
            let clear = surfaces::extend(&sheet.shape, &rims, 2.0 * t, true)
                .and_then(|far| far.shape.within(&stays.shape, THIN * t))
                .is_ok_and(|near| !near);
            // the smallest that does: a larger one evens the walls, and leaves
            // much more under what stays solid than they are thick
            if clear {
                return Ok(Some(Some(sheet)));
            }
        }
    }
    Ok(Some(None))
}

/// The edges round the faces `set` (1-based) of `body`: each one's middle and
/// length, and whether one of the faces `solid` is on its other side.
fn rim_of(body: &NamedShape, set: &[u32], solid: &[u32]) -> Vec<([f64; 3], f64, bool)> {
    let topology = &body.topology;
    (1..=topology.edges.len() as u32)
        .filter_map(|e| {
            let on = topology.faces_of_edge(e);
            let edge = &topology.edges[e as usize - 1];
            let out = on.iter().find(|f| !set.contains(f))?;
            (!edge.degenerated && on.iter().any(|f| set.contains(f))).then_some((
                edge.middle,
                edge.length,
                solid.contains(out),
            ))
        })
        .collect()
}

/// `sheet`, the offset of a set of a body's faces, with the gaps in its rim
/// under the faces kept solid (`rim`, the set's own: each edge's middle and
/// length, and whether it is such a gap's) filled smoothly: a fin that
/// stands where faces of the skin meet, and runs out through a face opened,
/// leaves the skin's faces no edge in common under it, and carried on in
/// their own surfaces they cross at some distances and not at others. Filled
/// as Velar fills, tangent to the sheet, straight across where the gap runs
/// out; the sheet as it was where a gap does not fill.
fn closed_over(
    feature: u64,
    rim: &[([f64; 3], f64, bool)],
    t: f64,
    sheet: NamedShape,
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    for tangent in [true, false] {
        if let Some((closed, _)) = gaps_filled(feature, rim, t, &sheet, tangent, None, cancel)? {
            return Ok(closed);
        }
    }
    Ok(sheet)
}

/// `sheet` with its gaps filled as [`closed_over`] says, each fill tangent
/// to it or only meeting it, and the fills (`cut`: a flare was cut back
/// from so many gaps already); None where it has no gap, or one
/// does not fill.
#[allow(clippy::type_complexity)]
fn gaps_filled(
    feature: u64,
    rim: &[([f64; 3], f64, bool)],
    t: f64,
    sheet: &NamedShape,
    tangent: bool,
    cut: Option<usize>,
    cancel: &Cancel,
) -> Result<Option<(NamedShape, Vec<NamedShape>)>, BuildError> {
    use cad_occt::{fills, surfaces};
    let apart = |a: [f64; 3], b: [f64; 3]| {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    let Ok(open) = surfaces::open_edges(&sheet.shape) else {
        return Ok(None);
    };
    let mut left: Vec<u32> = open
        .into_iter()
        .filter(|&o| {
            let e = &sheet.topology.edges[o as usize - 1];
            // the edge of the body it is the offset of
            let cost = |r: &([f64; 3], f64, bool)| {
                (apart(r.0, e.middle) - t).abs() + (r.1 - e.length).abs() * 0.1
            };
            rim.iter()
                .min_by(|a, b| cost(a).total_cmp(&cost(b)))
                .is_some_and(|r| r.2)
        })
        .collect();
    let mut patches: Vec<NamedShape> = vec![];
    let runs = runs_of(&sheet.topology, &mut left, meeting(t));
    // the offset came apart round a gap: its pieces are no gaps to fill, and
    // each is slow to
    if cut.is_some_and(|gaps| runs.len() > gaps) {
        return Ok(None);
    }
    for (run, across) in runs {
        // one edge: nothing to fill between
        if run.len() < 2 {
            continue;
        }
        // tangent to a skin that flares away from the gap, a fill runs far
        // past it, and long before it says so
        if tangent && flares(&sheet.shape, &sheet.topology, &run).is_some() && cut.is_none() {
            return Ok(None);
        }
        let Some(patch) = filled(feature, sheet, &run, across, tangent, cancel)? else {
            return Ok(None);
        };
        patches.push(patch);
    }
    if patches.is_empty() {
        return Ok(None);
    }
    let shapes: Vec<&cad_occt::Shape> = std::iter::once(&sheet.shape)
        .chain(patches.iter().map(|p| &p.shape))
        .collect();
    let Ok(sewn) = fills::sew(&shapes, (0.02 * t).clamp(1e-3, 0.05), cancel) else {
        return Ok(None);
    };
    let inputs: Vec<&NamedShape> = std::iter::once(sheet).chain(&patches).collect();
    let sewn = name(feature, "shell.over", &inputs, sewn).map_err(naming_failure)?;
    if joined_sets(&sewn.topology) != 1 || !sewn.shape.is_valid().unwrap_or(false) {
        return Ok(None);
    }
    Ok(Some((sewn, patches)))
}

/// The way `sheet` leads out at the gap its open edges `run` (1-based) go
/// round, where it flares away from the gap rather than running on across
/// it: over more than half the run's length, the way out of it at an edge's
/// middle is more than 45 degrees off the nearest of the other edges. None
/// where it runs on.
fn flares(sheet: &cad_occt::Shape, topology: &cad_occt::Topology, run: &[u32]) -> Option<[f64; 3]> {
    use cad_occt::surfaces::edge_handle;
    let edge = |o: u32| &topology.edges[o as usize - 1];
    let points: Vec<(u32, [f64; 3])> = run
        .iter()
        .flat_map(|&o| {
            let e = edge(o);
            [(o, e.start), (o, e.middle), (o, e.end)]
        })
        .collect();
    let length = |v: &[f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    // one edge all the way round, not one that is open
    let round = run.len() == 1 && {
        let e = edge(run[0]);
        length(&[0, 1, 2].map(|k| e.end[k] - e.start[k])) < 1e-3
    };
    let (mut off, mut whole) = (0.0, 0.0);
    let mut way = [0.0; 3];
    for &o in run {
        let Ok((at, out)) = edge_handle(sheet, o) else {
            continue;
        };
        let Some(across) = points
            .iter()
            // the other edges', or where one goes all the way round, its own
            // start, across from its middle
            .filter(|(k, p)| *k != o || (round && *p == edge(o).start))
            .map(|(_, p)| [p[0] - at[0], p[1] - at[1], p[2] - at[2]])
            .min_by(|a, b| length(a).total_cmp(&length(b)))
        else {
            continue;
        };
        let along = across[0] * out[0] + across[1] * out[1] + across[2] * out[2];
        let l = edge(o).length;
        whole += l;
        if along < 45.0f64.to_radians().cos() * length(&across) * length(&out) {
            off += l;
        }
        for k in 0..3 {
            way[k] += l * out[k];
        }
    }
    (off > 0.5 * whole).then_some(way)
}

/// The faces `kept` (1-based) of `shape` in sets joined smoothly: two faces
/// sharing an edge whose normals at its middle are within 2° of each other.
fn smooth_sets(
    shape: &cad_occt::Shape,
    topology: &cad_occt::Topology,
    kept: &[u32],
) -> Vec<Vec<u32>> {
    let n = topology.faces.len();
    let mut parent: Vec<usize> = (0..=n).collect();
    fn root(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    let mut faces: std::collections::HashMap<u32, cad_occt::Shape> =
        std::collections::HashMap::new();
    let mut face = |f: u32| -> Option<cad_occt::Shape> {
        if let Some(s) = faces.get(&f) {
            return Some(s.clone());
        }
        let s = cad_occt::solids::sub_shape_made(shape, cad_occt::Kind::Face, f, false)
            .ok()?
            .shape;
        faces.insert(f, s.clone());
        Some(s)
    };
    let cos = 2.0f64.to_radians().cos();
    for (k, e) in topology.edges.iter().enumerate() {
        if e.degenerated {
            continue;
        }
        let two = topology.faces_of_edge(k as u32 + 1);
        let [a, b] = two else {
            continue;
        };
        if a == b || !kept.contains(a) || !kept.contains(b) {
            continue;
        }
        let normal = |f: u32, face: &mut dyn FnMut(u32) -> Option<cad_occt::Shape>| {
            face(f).and_then(|s| cad_occt::solids::face_near(&s, e.middle).ok())
        };
        let (Some((_, na)), Some((_, nb))) = (normal(*a, &mut face), normal(*b, &mut face)) else {
            continue;
        };
        let dot = na[0] * nb[0] + na[1] * nb[1] + na[2] * nb[2];
        if dot >= cos {
            let (ra, rb) = (
                root(&mut parent, *a as usize),
                root(&mut parent, *b as usize),
            );
            parent[ra] = rb;
        }
    }
    let mut sets: Vec<(usize, Vec<u32>)> = vec![];
    for &f in kept {
        let r = root(&mut parent, f as usize);
        match sets.iter_mut().find(|(k, _)| *k == r) {
            Some((_, v)) => v.push(f),
            None => sets.push((r, vec![f])),
        }
    }
    sets.into_iter().map(|(_, v)| v).collect()
}

/// How many sets of faces joined edge to edge there are.
fn joined_sets(t: &cad_occt::Topology) -> usize {
    let mut seen = vec![false; t.faces.len()];
    let mut sets = 0;
    for first in 0..seen.len() {
        if seen[first] {
            continue;
        }
        sets += 1;
        seen[first] = true;
        let mut left = vec![first as u32 + 1];
        while let Some(f) = left.pop() {
            for &e in t.edges_of_face(f) {
                for &g in t.faces_of_edge(e) {
                    if !std::mem::replace(&mut seen[g as usize - 1], true) {
                        left.push(g);
                    }
                }
            }
        }
    }
    sets
}

/// Whether a shell's walls met where the body is thinnest, which OCCT's
/// thick solid builds into a solid that is not valid and says done
/// (a block 5 high, its top open, walls 5 or 5.0001;
/// a cube 10 high open top and bottom, walls 4.9999): the cavity closed
/// off in a shell of its own, or what [`met`] finds.
fn walls_met(made: &NamedShape, body: &NamedShape) -> bool {
    made.topology.shells != body.topology.shells || met(made, body)
}

/// Whether OCCT made faces meet that should not, and said done: the sign
/// of it, an edge squeezed to within its tolerances (shorter than the
/// largest tolerance OCCT let out, and than a micrometre: walls 4.9999 in
/// a cube 10 high leave edges 2e-4 long at tolerances of 1e-3, 4.99999
/// edges 2e-5 long at 5e-5, a draft's top gone to a line edges of no
/// length) that the body did not have, and its checker refusing what that
/// made. Its checker is most of what a shell or a draft costs (0.6 ms of a
/// 1 ms shell of a block, 0.34 of a 0.6 ms draft), so only a result with
/// the sign is checked whole; what fits has none (among the cases of
/// `cad-baselines`: a shell through chamfers has tolerances of 1e-4 and edges a millimetre
/// long, a plate's walls a micrometre short of meeting edges 2e-6 long at
/// a tolerance let out to 2e-6, and both pass unchecked).
fn met(made: &NamedShape, body: &NamedShape) -> bool {
    let shortest = |n: &NamedShape| {
        n.topology
            .edges
            .iter()
            .filter(|e| !e.degenerated)
            .map(|e| e.length)
            .fold(f64::INFINITY, f64::min)
    };
    // (an edge as long as the tolerance, OCCT having let the tolerance
    // out to it, is no sign: a plate's walls a micrometre short of meeting)
    let squeezed = NO_LENGTH.max(cad_occt::solids::max_tolerance(&made.shape) * (1.0 - 1e-6));
    let sign = shortest(made) < squeezed && shortest(body) >= squeezed;
    sign && !made.shape.is_valid().unwrap_or(false)
}

/// An edge shorter than this is no edge: ten times OCCT's tolerance.
const NO_LENGTH: f64 = 1e-6;

/// Whether one of `faces` of `body` comes to a point (a cone's tip, its
/// edge there of no length) off the neutral plane through `origin` square
/// to `normal`. OCCT's DraftAngle kills the process on such a face
/// (SIGSEGV in BRepOffsetAPI_DraftAngle, FreeCAD's PartDesign::Draft
/// dying with it), and there is no draft to make of
/// it: a side leaning another way about the base no longer meets at the
/// tip, and nothing closes it. A tip on the neutral plane stays where it
/// is, and drafts.
fn comes_to_a_point(body: &NamedShape, faces: &[u32], origin: [f64; 3], normal: [f64; 3]) -> bool {
    let l = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    if l.is_nan() || l <= 0.0 {
        return false;
    }
    let t = &body.topology;
    faces.iter().any(|&f| {
        t.edges_of_face(f).iter().any(|&e| {
            let edge = &t.edges[e as usize - 1];
            let off = (0..3)
                .map(|k| (edge.start[k] - origin[k]) * normal[k] / l)
                .sum::<f64>();
            edge.degenerated && off.abs() > NO_LENGTH
        })
    })
}

/// The least angle OCCT's DraftAngle leans a face by, radians.
const LEAST_DRAFT: f64 = 1e-4;

/// A length as a person reads it: no trailing zeros.
fn fmt(x: f64) -> String {
    let s = format!("{x:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Tapers a draft's faces (`cx`'s bodies before it), about a neutral face
/// read in `neutral` where it is on another body (its bodies as
/// `Draft::neutral_base` left them), else in `cx`.
pub fn draft(
    feature: u64,
    d: &Draft,
    cx: &Cx<'_>,
    neutral: Option<&Cx<'_>>,
    cancel: &Cancel,
) -> Result<(Bodies, crate::Resolved), BuildError> {
    let before = cx.bodies;
    if !d.angle.is_finite() {
        return Err(BuildError::new(
            words::NO_ANGLE,
            words::ITS_ANGLE_IS_NOT_A_NUMBER,
        ));
    }
    if d.angle.abs() < 1e-6 {
        return Err(BuildError::new(
            words::NO_ANGLE,
            words::A_DRAFT_NEEDS_AN_ANGLE,
        ));
    }
    // OCCT's DraftAngle leaves a face as it is when the angle it is asked
    // is within 1e-4 rad of the one it has: under 0.0057 degrees the faces
    // stay square and the draft says done (FreeCAD's
    // the same)
    if d.angle.abs().to_radians() < LEAST_DRAFT {
        return Err(BuildError::new(
            words::TOO_SMALL,
            words::A_DRAFT_UNDER_0_0058_LEAVES,
        ));
    }
    if d.angle.abs() >= 89.0 {
        return Err(BuildError::new(
            words::TOO_STEEP,
            words::A_DRAFT_ANGLE_IS_LESS_THAN,
        ));
    }
    let (body, faces, mut verdicts) = faces_on_one_body(
        &d.faces,
        cx,
        words::THE_FACE_IT_DRAFTS,
        words::PICK_THE_FACES_TO_DRAFT,
    )?;
    crate::bodies::not_on_sheet(body, words::A_DRAFT)?;
    if body.shape.topology.solids != 1 {
        return Err(BuildError::new(
            words::NOT_A_SOLID,
            words::DRAFT_WORKS_ON_A_SOLID_BODY,
        ));
    }
    let ncx = neutral.unwrap_or(cx);
    let (origin, normal, face) = one("neutral", crate::resolve::neutral_of(ncx, &d.neutral))?;
    verdicts.extend(ncx.take_verdicts());
    if let Some((on, f)) = face
        && on == body.id
        && faces.contains(&f)
    {
        return Err(BuildError::new(
            words::NEUTRAL_DRAFTED,
            words::THE_NEUTRAL_PLANES_FACE_IS_NOT,
        ));
    }
    if comes_to_a_point(&body.shape, &faces, origin, normal) {
        return Err(BuildError::new(
            words::DOES_NOT_DRAFT,
            words::A_FACE_THAT_COMES_TO_A,
        ));
    }
    // FreeCAD: Angle = |angle|, Reversed = reversed != (angle < 0); the
    // angle turned negative when reversed (FeatureDraft.cpp:300)
    let reversed = d.reversed != (d.angle < 0.0);
    let mut angle = d.angle.abs().to_radians();
    if reversed {
        angle = -angle;
    }
    // the faces it drafts, by their ids (kept through it: `draft_faces`)
    let drafted: Vec<cad_topo::ElementId> = faces
        .iter()
        .filter_map(|i| body.shape.faces.get(*i as usize - 1).map(|f| f.id))
        .collect();
    let shape = body.shape.shape.clone();
    let run = cancel.clone();
    let made = run_apart(
        cancel,
        "OCCT's draft",
        words::THE_DRAFT_COULD_NOT_BE_BUILT,
        move || cad_occt::solids::draft_faces(&shape, &faces, normal, angle, origin, normal, &run),
    )?
    .map_err(|e| {
        let raw = e.to_string();
        let which = raw
            .split("face ")
            .nth(1)
            .and_then(|r| r.split_whitespace().next())
            .and_then(|n| n.parse::<u32>().ok());
        match which {
            Some(_) => occt_failure(
                e,
                words::DOES_NOT_DRAFT,
                words::A_FACE_CANNOT_BE_DRAFTED_ABOUT,
            ),
            None => occt_failure(e, words::DOES_NOT_DRAFT, words::THESE_FACES_DO_NOT_DRAFT_A),
        }
    })?;
    let mut named = name(feature, "draft", &[&body.shape], made).map_err(naming_failure)?;
    // each face it drafted is the draft's: OCCT reports a drafted face
    // generated by the face it was, which FreeCAD's history keeps and the
    // kernel reads as made by the Draft (`_made_by`): the face a running
    // draft tints, and the one a click names the Draft by. Its id stays
    // the face's own (`draft_faces`), so what follows it still does.
    for f in std::sync::Arc::make_mut(&mut named.faces).iter_mut() {
        if drafted.contains(&f.id) {
            f.made_by = feature;
        }
    }
    // OCCT says itself when a draft does not build (a face it cannot add, a
    // build not done: every refusal of `cad-baselines`' cases); the kernel's
    // check of validity besides refused none of them and costs more than the
    // draft (0.34 ms of 0.6) faces drafted until they meet (a 10 wide block, 5
    // high, drafted 45 degrees: the top a line) make a solid that is not
    // valid, and OCCT says done
    if named.shape.solids() == 0 || met(&named, &body.shape) {
        return Err(BuildError::new(
            words::DOES_NOT_DRAFT,
            words::THESE_FACES_DO_NOT_DRAFT_A,
        ));
    }
    Ok((before.with(body.id, feature, named), verdicts))
}
