//! Loft: FreeCAD's `Part::Loft` (PartFeatures.cpp:222, makeElementLoft over
//! OCCT's ThruSections) through its profiles in order, as the app's kernel
//! builds one (`builders.build_loft`): a solid added (merged into the solid
//! bodies it touches, unless Merge result is off) or cut, or a surface body
//! of its own; ruled or smooth, closed back to the first profile; a thin
//! wall along each profile's curves; a profile's holes lofted on their own
//! and taken out (`sweeps.hole_solids`); guide curves the loft follows
//! between its profiles (the kernel's `loftguides`, ported into the
//! bridge). Each OCCT step named through cad-topo's wrapper: a side face by
//! the profile edges it was lofted from, the ends by the first and last
//! profiles.

use crate::bodies::{Bodies, Merge, add_tool, cut_again, naming_failure, occt_failure};
use crate::extrude::{Operation, Profile};
use crate::profile::{Thin, faces_of, has_open, one_region, thin_band};
use crate::resolve::{Cx, Pick, Refusal, path_of, refusal, refusals};
use crate::sketch::Plane;
use crate::skinned::{self, Met, SkinOpts};
use cad_model::{BuildError, ObjectId};
use cad_occt::sweeps::{LoftOptions, hole_chains, loft as occt_loft};
use cad_occt::{Boolean, Cancel, Kind, OcctError, Shape};
use cad_topo::{NamedShape, name};
use cad_words::features::loft as words;
use serde::{Deserialize, Serialize};

fn yes() -> bool {
    true
}

/// A loft (`feature.loft`'s call, `cad_tools::LOFT`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Loft {
    /// What it goes through, in order: sketches, some of a sketch's
    /// regions, a body's flat face.
    pub profiles: Vec<Profile>,
    /// What it builds on when it is a join (see `Extrude::bases`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<ObjectId>,
    /// Add or Cut (Auto adds, as the kernel's).
    #[serde(default)]
    pub operation: Operation,
    /// A surface body rather than a solid.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub surface: bool,
    /// Straight between profiles rather than smooth through them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ruled: bool,
    /// Back from the last profile to the first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    /// Each profile made a wall along its curves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thin: Option<Thin>,
    /// Curves the loft follows between its profiles: a sketch's curve, a
    /// model edge, a whole sketch (its curves end to end).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<Pick>,
    /// Said of each guide and the one before it: one guide
    /// (`Some(true)`), two (`Some(false)`), or as they meet (`None`), as a
    /// profile's rows are ([`crate::surface::Meeting::joined`]). Empty where
    /// nothing was said, as a loft saved before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guide_joins: Vec<Option<bool>>,
    #[serde(default = "yes")]
    pub merge: bool,
    /// Velarium solves it, as a surface through chains of
    /// curves met as they ask; none, FreeCAD's ThruSections as it was built.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<SkinOpts>,
    /// Bodies it leaves as they are whatever it does: never merged into,
    /// cut or read to decide between adding and cutting (Freeform's hidden
    /// bodies; `ToolCall::apart`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apart: Vec<ObjectId>,
    /// The bodies it may cut or merge into, and no others (a script's): every one it meets where none are named. What it
    /// picks (a face it ends at) may be on any body.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<ObjectId>,
}

impl Loft {
    /// Whether it reads the part whatever it does with its solid: a
    /// profile that is a body's face, a guide that is a body's edge.
    pub fn needs_part(&self) -> bool {
        self.profiles.iter().any(Profile::reads_bodies)
            || self
                .guides
                .iter()
                .any(|g| matches!(g, Pick::Element { .. }))
    }

    /// What it is built from: its profiles' sketches, the features before
    /// it (a join's), its guides' sketches.
    pub fn links(&self) -> Vec<ObjectId> {
        let mut v: Vec<ObjectId> = vec![];
        let mut add = |id: ObjectId| {
            if !v.contains(&id) {
                v.push(id);
            }
        };
        for p in &self.profiles {
            if let Some(s) = p.sketch().or_else(|| p.links_curve()) {
                add(s);
            }
        }
        for b in &self.bases {
            add(*b);
        }
        for g in &self.guides {
            if let Some(s) = g.links() {
                add(s);
            }
        }
        v
    }

    /// The sketches it is made of: its profiles' and its guides' (what it
    /// absorbs in the tree and hides when made).
    pub fn sketches(&self) -> Vec<ObjectId> {
        let mut v: Vec<ObjectId> = vec![];
        for s in
            self.profiles
                .iter()
                .filter_map(Profile::sketch)
                .chain(self.guides.iter().filter_map(|g| match g {
                    Pick::Sketch { sketch } | Pick::Curve { sketch, .. } => Some(*sketch),
                    _ => None,
                }))
        {
            if !v.contains(&s) {
                v.push(s);
            }
        }
        v
    }
}

const NO_GUIDE: cad_words::Msg = words::A_GUIDE_IS_A_CURVE_A;

/// Its guides as the guides they make: each pick read
/// (`guide_of`), every refused one said, then the rows that run on from one
/// another made one guide (`skinned::guide_runs`); a whole sketch a guide of its
/// own. What each row came to follows, one a row.
fn guide_runs_of(cx: &Cx<'_>, l: &Loft) -> Result<(Vec<Vec<(Shape, bool)>>, Vec<Met>), BuildError> {
    let mut guides = vec![];
    let mut refused = vec![];
    for (k, g) in l.guides.iter().enumerate() {
        match guide_of(cx, g) {
            Ok(s) => guides.push(s),
            Err(r) => refused.push(("guides", k, r)),
        }
    }
    if !refused.is_empty() {
        return Err(refusals(&refused));
    }
    let rows: Vec<Option<&Shape>> = l
        .guides
        .iter()
        .zip(&guides)
        .map(|(g, s)| (!matches!(g, Pick::Sketch { .. })).then_some(s))
        .collect();
    let runs = skinned::guide_runs(&rows, &l.guide_joins);
    let mets = skinned::guide_mets(guides.len(), &runs);
    let runs = runs
        .into_iter()
        .map(|run| {
            run.into_iter()
                .map(|(i, against)| (guides[i].clone(), against))
                .collect()
        })
        .collect();
    Ok((runs, mets))
}

/// How a Loft's guide rows read, one a row, without building it:
/// which guide each is part of, as its build reads them. The engine says it of
/// the rows while the build fails, so the box keeps the guides the failure's
/// message numbers; none where a guide cannot be read.
pub fn loft_guides_read(cx: &Cx<'_>, l: &Loft) -> Vec<Met> {
    guide_runs_of(cx, l)
        .map(|(_, mets)| mets)
        .unwrap_or_default()
}

/// What each profile came to, then each guide row: the build's
/// say of its profiles, one a profile (none said where it says none), and its
/// guides' after them, as `Built::met` lists every curve its call gives.
fn with_guides(mut met: Vec<Met>, profiles: usize, guides: Vec<Met>) -> Vec<Met> {
    if guides.is_empty() {
        return met;
    }
    met.resize(profiles, Met::default());
    met.extend(guides);
    met
}

/// A guide pick as its curves: a sketch's (whole, or one curve), a body's
/// edge (`resolve::path_of`).
fn guide_of(cx: &Cx<'_>, pick: &Pick) -> Result<Shape, Refusal> {
    match pick {
        Pick::Sketch { sketch } => match (cx.wires)(*sketch) {
            Some(w) if !w.edges.is_empty() => Ok(w.shape),
            _ => Err(refusal(pick, NO_GUIDE)),
        },
        Pick::Curve { .. } | Pick::Element { .. } | Pick::Curve3d { .. } => path_of(cx, pick),
        _ => Err(refusal(pick, NO_GUIDE)),
    }
}

/// [`crate::surface::failure`], under a loft's own summary.
fn failure(e: OcctError, fallback: impl Into<cad_words::Text>) -> BuildError {
    let mut e = crate::surface::failure(e, fallback);
    if !e.cancelled {
        e.summary = words::DOES_NOT_BUILD.into();
    }
    e
}

/// Builds a loft as feature `feature` through `sections` (each profile as
/// `resolve::profile_shape` made it: a sketch's wires, regions' or a
/// face's faces, with its plane) on the bodies `cx` reads: the bodies
/// after it, what it lofted (its tool), what its references found.
pub fn loft(
    feature: u64,
    l: &Loft,
    sections: &[(Plane, NamedShape)],
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, NamedShape, crate::Resolved, Vec<Met>), BuildError> {
    let before = cx.bodies;
    // through curves, or asked of Velarium: a surface, its ends met as asked
    let curves = l.profiles.iter().any(|p| matches!(p, Profile::Curve(_)));
    if curves || (l.skin.is_some() && l.surface && !l.ruled && !l.closed && l.thin.is_none()) {
        if !l.surface {
            return Err(BuildError::new(
                words::A_SURFACE,
                words::A_LOFT_THROUGH_CURVES_MAKES_A,
            ));
        }
        if l.closed {
            return Err(BuildError::new(
                words::NOT_CLOSED,
                words::A_LOFT_THROUGH_CURVES_CANNOT_CLOSE,
            ));
        }
        if l.thin.is_some() {
            return Err(BuildError::new(
                words::NO_WALL,
                words::A_SURFACE_HAS_NO_WALL_TO,
            ));
        }
        let (runs, guide_met) = guide_runs_of(cx, l)?;
        let verdicts = cx.take_verdicts();
        let opts = l.skin.unwrap_or_default();
        let (tool, met, _) =
            skinned::loft(feature, &l.profiles, &runs, opts, cx, sections, cancel)?;
        let bodies = add_tool(feature, &tool, before, Merge::Off, cancel)?;
        let met = with_guides(met, l.profiles.len(), guide_met);
        return Ok((bodies, tool, verdicts, met));
    }
    if sections.len() < 2 {
        return Err(BuildError::new(
            words::TOO_FEW_PROFILES,
            words::A_LOFT_NEEDS_TWO_OR_MORE,
        ));
    }
    if l.surface && l.thin.is_some() {
        return Err(BuildError::new(
            words::NO_WALL,
            words::A_SURFACE_HAS_NO_WALL_TO,
        ));
    }
    let guided = !l.guides.is_empty();
    if guided && l.thin.is_some() {
        return Err(BuildError::new(
            words::NOT_WITH_GUIDES,
            words::A_THIN_LOFT_TAKES_NO_GUIDE,
        ));
    }
    if guided && l.ruled {
        return Err(BuildError::new(
            words::NOT_WITH_GUIDES,
            words::A_RULED_LOFT_GOES_STRAIGHT_BETWEEN,
        ));
    }
    if guided && l.closed {
        return Err(BuildError::new(
            words::NOT_WITH_GUIDES,
            words::A_CLOSED_LOFT_TAKES_NO_GUIDE,
        ));
    }
    // its guides, each read through the pick helpers (followed as they
    // move), every refused one said; the rows of one guide one shape, which
    // the bridge makes one wire (`guideWire`)
    let (runs, guide_met) = guide_runs_of(cx, l)?;
    let mut guides: Vec<Shape> = vec![];
    for run in &runs {
        guides.push(match run.as_slice() {
            [(one, _)] => one.clone(),
            many => Shape::compound(many.iter().map(|(s, _)| s)).map_err(|e| {
                occt_failure(
                    e,
                    words::DOES_NOT_BUILD,
                    words::THESE_PROFILES_DO_NOT_LOFT_ALONG,
                )
            })?,
        });
    }
    let verdicts = cx.take_verdicts();
    // a thin loft lofts a wall along each profile's curves: one region or one chain of curves each, all closed
    // or all open
    let walls: Option<Vec<NamedShape>> = match l.thin {
        None => None,
        Some(thin) => {
            let mut walls = vec![];
            for (plane, s) in sections {
                let faces = faces_of(feature, plane, s, cancel).ok();
                walls.push(thin_band(feature, s, faces.as_ref(), plane, thin, cancel)?);
            }
            if walls.iter().any(|w| w.faces.len() != 1) {
                return Err(BuildError::new(
                    words::ONE_REGION_EACH,
                    words::A_THIN_LOFTS_PROFILES_ARE_ONE,
                ));
            }
            let wires = |w: &NamedShape| w.topology.wires;
            if walls.iter().any(|w| wires(w) != wires(&walls[0])) {
                return Err(BuildError::new(
                    words::CLOSED_AND_OPEN,
                    words::A_THIN_LOFTS_PROFILES_ARE_ALL,
                ));
            }
            Some(walls)
        }
    };
    // a solid of an open profile is refused saying what to do: one open chain lofted into an open
    // sheet kept as a solid body, and an open chain beside a loop was refused as "not closed", read
    // as if a loft took closed curves only
    if walls.is_none() && !l.surface && sections.iter().any(|(_, s)| has_open(s)) {
        return Err(BuildError::new(
            words::OPEN_PROFILE,
            words::A_PROFILE_IS_OPEN_SO_IT,
        ));
    }
    let mut regions: Vec<Option<NamedShape>> = vec![];
    if walls.is_none() && !l.surface {
        for (plane, s) in sections {
            regions.push(one_region(
                feature,
                plane,
                s,
                cancel,
                words::EACH_PROFILE_IS_ONE_REGION,
            )?);
        }
    }
    let used: Vec<&NamedShape> = match &walls {
        Some(w) => w.iter().collect(),
        None => sections
            .iter()
            .enumerate()
            .map(|(k, (_, s))| regions.get(k).and_then(Option::as_ref).unwrap_or(s))
            .collect(),
    };
    let shapes: Vec<&Shape> = used.iter().map(|s| &s.shape).collect();
    let rails: Vec<&Shape> = guides.iter().collect();
    let options = LoftOptions {
        solid: !l.surface,
        ruled: l.ruled,
        closed: l.closed,
        max_degree: 5,
    };
    let made = lofted(&shapes, &rails, options, None, cancel).map_err(|e| {
        if guided {
            failure(e, words::THESE_PROFILES_DO_NOT_LOFT_ALONG)
        } else {
            match e {
                OcctError::Cancelled => BuildError::cancelled(),
                e => occt_failure(e, words::DOES_NOT_BUILD, words::THESE_PROFILES_DO_NOT_LOFT),
            }
        }
    })?;
    let mut tool = name(feature, "loft", &used, made).map_err(naming_failure)?;
    if tool.faces.is_empty() {
        return Err(BuildError::new(
            words::DOES_NOT_BUILD,
            if guided {
                words::THESE_PROFILES_DO_NOT_LOFT_ALONG
            } else {
                words::THESE_PROFILES_DO_NOT_LOFT
            },
        ));
    }
    tool = tool.faces_owned_by(feature);
    // a surface is a body of its own
    if l.surface {
        let bodies = add_tool(feature, &tool, before, Merge::Off, cancel)?;
        let met = with_guides(vec![], l.profiles.len(), guide_met);
        return Ok((bodies, tool, verdicts, met));
    }
    if guided && tool.shape.solids() == 0 {
        return Err(BuildError::new(
            words::DOES_NOT_BUILD,
            words::THESE_PROFILES_DO_NOT_LOFT_ALONG,
        ));
    }
    // what the profiles' holes loft, taken out (FreeCAD's Part::Loft lofts
    // each section's outer wire alone: the kernel's Hollow)
    if !guided {
        let chains = hole_chains(&shapes, true);
        if chains > 0 {
            let holes_word = |e: OcctError| match e {
                OcctError::Cancelled => BuildError::cancelled(),
                e => occt_failure(e, words::DOES_NOT_BUILD, words::ITS_HOLES_DO_NOT_LOFT),
            };
            let mut holes = vec![];
            for k in 0..chains {
                let made = lofted(
                    &shapes,
                    &[],
                    LoftOptions {
                        solid: true,
                        ..options
                    },
                    Some(k),
                    cancel,
                )
                .map_err(holes_word)?;
                holes.push(name(feature, "loft.hole", &used, made).map_err(naming_failure)?);
            }
            tool = hollow(feature, &tool, &holes, "loft.hollow", cancel)
                .map_err(|e| {
                    if e.cancelled {
                        e
                    } else {
                        holes_failed(e, words::ITS_HOLES_DO_NOT_LOFT)
                    }
                })?
                .faces_owned_by(feature);
        }
    }
    let operation = match l.operation {
        Operation::Cut => Operation::Cut,
        _ => Operation::Add,
    };
    if operation == Operation::Cut && before.solids().count() == 0 {
        return Err(BuildError::new(
            words::NO_SOLID,
            words::THERE_IS_NO_SOLID_TO_CUT,
        ));
    }
    let tool = cx.tool(tool);
    let only = crate::bodies::limit(&l.only, !l.merge && operation == Operation::Add);
    let bodies = crate::bodies::reaching(only, before, |reached| {
        if operation == Operation::Cut {
            cut_again(feature, &tool, reached, cx.again, cancel)
        } else {
            add_tool(feature, &tool, reached, cx.merge(l.merge), cancel)
        }
    })?;
    let met = with_guides(vec![], l.profiles.len(), guide_met);
    Ok((bodies, tool, verdicts, met))
}

/// OCCT's loft (ThruSections asks its progress never: measured, as the
/// fillet's, cad-occt's `how_often_a_loft_and_a_pipe_ask_to_stop`),
/// run apart so a stop answers at once (`crate::apart`).
fn lofted(
    profiles: &[&Shape],
    guides: &[&Shape],
    options: LoftOptions,
    hole: Option<u32>,
    cancel: &Cancel,
) -> Result<cad_occt::Operation, OcctError> {
    let profiles: Vec<Shape> = profiles.iter().map(|s| (*s).clone()).collect();
    let guides: Vec<Shape> = guides.iter().map(|s| (*s).clone()).collect();
    let run = cancel.clone();
    match crate::apart(cancel, "OCCT's loft", move || {
        let p: Vec<&Shape> = profiles.iter().collect();
        let g: Vec<&Shape> = guides.iter().collect();
        occt_loft(&p, &g, options, hole, &run)
    }) {
        Some(r) => r,
        None if cancel.is_cancelled() => Err(OcctError::Cancelled),
        None => Err(OcctError::Failed(
            words::CAD_FEATURES_THE_LOFTS_THREAD_DID.text().to_owned(),
        )),
    }
}

fn holes_failed(e: BuildError, words: impl Into<cad_words::Text>) -> BuildError {
    BuildError::new(words::DOES_NOT_BUILD, words).detail(if e.detail.is_empty() {
        e.message.english()
    } else {
        e.detail
    })
}

/// `tool` with `holes` taken out (the kernel's Hollow: `shape.cut(holes)`,
/// makeElementBoolean's cut, no fuzzy value, each hole a tool of its own),
/// named as `feature`'s `op`; refused where it leaves no solid.
pub(crate) fn hollow(
    feature: u64,
    tool: &NamedShape,
    holes: &[NamedShape],
    op: &str,
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let failed = |e| {
        occt_failure(
            e,
            words::DOES_NOT_BUILD,
            words::ITS_HOLES_COULD_NOT_BE_TAKEN,
        )
    };
    // the holes as one shape: what the cut's history is read against
    // (boolean_plain numbers the tools as one, their compound)
    let refs: Vec<&NamedShape> = holes.iter().collect();
    let shapes: Vec<&Shape> = holes.iter().map(|h| &h.shape).collect();
    let together = cad_occt::compound_of(&shapes, &[]).map_err(failed)?;
    let tools = name(feature, &format!("{op}.tools"), &refs, together).map_err(naming_failure)?;
    let made = cad_occt::solids::boolean_plain(Boolean::Cut, &[&tool.shape], &shapes, cancel)
        .map_err(failed)?;
    let named = name(feature, op, &[tool, &tools], made).map_err(naming_failure)?;
    if named.shape.solids() == 0 || named.shape.count(Kind::Face) == 0 {
        return Err(BuildError::new(
            words::DOES_NOT_BUILD,
            words::ITS_HOLES_TAKE_THE_WHOLE_OF,
        ));
    }
    Ok(named)
}
