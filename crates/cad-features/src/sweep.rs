//! Sweep: FreeCAD's `Part::Sweep` (PartFeatures.cpp:303,
//! makeElementPipeShell over OCCT's MakePipeShell) of a profile along a
//! path, as the app's kernel builds one (`sweeps.build_sweep`): the path a
//! whole sketch, curves of one sketch or edges of one body, joined end to
//! end; sharp corners mitred ("Right corner"); turning as little as it
//! can, or with the path's own twist (Frenet); a solid added (merged into
//! the solid bodies it touches, unless Merge result is off) or cut, or a
//! surface body of its own; a thin wall along the profile's curves; the
//! profile's holes swept on their own and taken out
//! (`sweeps.hole_solids`). Each OCCT step named through cad-topo's
//! wrapper: a side face by the path's edge and the profile's edge it was
//! swept from, the ends by the profile.

use crate::bodies::{Bodies, Merge, add_tool, cut_again, naming_failure, occt_failure};
use crate::extrude::{Operation, Profile};
use crate::loft::hollow;
use crate::profile::{Thin, faces_of, one_region, thin_band};
use crate::resolve::{Cx, Pick, Refusal, refusal, refusals};
use crate::sketch::Plane;
use cad_model::{BuildError, ObjectId};
use cad_occt::sweeps::{Transition, hole_chains, sub_shapes, sweep as occt_sweep};
use cad_occt::{Cancel, Kind, OcctError};
use cad_topo::{NamedShape, name};
use cad_words::features::sweep as words;
use serde::{Deserialize, Serialize};

fn yes() -> bool {
    true
}

/// A sweep (`feature.sweep`'s call, `cad_tools::SWEEP`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sweep {
    /// What it sweeps (as an extrude's; a surface's a whole sketch or a
    /// face's edges).
    pub profile: Profile,
    /// Where it goes: a whole sketch, curves of one sketch, edges of one
    /// body, joined end to end.
    pub path: Vec<Pick>,
    /// What it builds on when it is a join (see `Extrude::bases`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<ObjectId>,
    /// With the path's own twist (the Frenet trihedron: a thread's profile
    /// keeps to its helix's axis), else turning as little as it can.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub frenet: bool,
    /// Add or Cut (Auto adds, as the kernel's).
    #[serde(default)]
    pub operation: Operation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thin: Option<Thin>,
    /// A surface body rather than a solid.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub surface: bool,
    #[serde(default = "yes")]
    pub merge: bool,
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

impl Sweep {
    /// Whether it reads the part whatever it does with its solid: a
    /// profile that is a body's face, a path of a body's edges.
    pub fn needs_part(&self) -> bool {
        self.profile.reads_bodies() || self.path.iter().any(|p| matches!(p, Pick::Element { .. }))
    }

    /// What it is built from: its profile's sketch, the features before
    /// it (a join's), its path's sketch.
    pub fn links(&self) -> Vec<ObjectId> {
        let mut v: Vec<ObjectId> = self
            .profile
            .sketches()
            .into_iter()
            .chain(self.profile.curve_links())
            .chain(self.bases.iter().copied())
            .collect();
        for p in &self.path {
            if let Some(s) = p.links()
                && !v.contains(&s)
            {
                v.push(s);
            }
        }
        v
    }

    /// The sketches it is made of: its profile's and its path's (what it
    /// absorbs in the tree and hides when made).
    pub fn sketches(&self) -> Vec<ObjectId> {
        let mut v: Vec<ObjectId> = self.profile.sketches();
        for p in &self.path {
            if let Pick::Sketch { sketch } | Pick::Curve { sketch, .. } = p
                && !v.contains(sketch)
            {
                v.push(*sketch);
            }
        }
        v
    }
}

/// The path as a named shape of its edges (the sweep's input 0): a whole
/// sketch's curves as its wires hold them; some curves of one sketch, or
/// edges of one body, as they are there (their ids kept), in the order
/// picked (Part::Sweep's spine: the sketch with the edges named, as
/// `sweeps._keep_path` keeps it).
pub(crate) fn path_shape(
    feature: u64,
    cx: &Cx<'_>,
    picks: &[Pick],
) -> Result<NamedShape, BuildError> {
    let words = |input: usize, r: Refusal| refusals(&[("path", input, r)]);
    let Some(first) = picks.first() else {
        return Err(BuildError::new(
            words::NO_PATH,
            words::CLICK_THE_PATH_A_SKETCH_ITS,
        ));
    };
    if let [Pick::Sketch { sketch }] = picks {
        return match (cx.wires)(*sketch) {
            Some(w) if !w.edges.is_empty() => Ok(w),
            _ => Err(BuildError::new(
                words::NO_PATH,
                words::THE_PATH_HAS_NO_CURVES,
            )),
        };
    }
    // a Projected Curve whole, as a sketch whole
    if let [Pick::Curve3d { curve, edge: None }] = picks {
        return match (cx.curves)(*curve) {
            Some(c) if !c.edges.is_empty() => Ok(c),
            _ => Err(words(0, refusal(first, words::THAT_CURVE_DID_NOT_BUILD_OR))),
        };
    }
    let one = || BuildError::new(words::ONE_PATH, words::THE_PATH_IS_CURVES_OF_ONE);
    match first {
        Pick::Curve { sketch, .. } => {
            let Some(wires) = (cx.wires)(*sketch) else {
                return Err(words(0, refusal(first, words::THAT_SKETCH_IS_GONE_PICK_IT)));
            };
            let Some(s) = (cx.sketch)(*sketch) else {
                return Err(words(0, refusal(first, words::THAT_SKETCH_IS_GONE_PICK_IT)));
            };
            let mut indices = vec![];
            for (k, p) in picks.iter().enumerate() {
                let Pick::Curve { sketch: other, tag } = p else {
                    return Err(match p {
                        Pick::Element { .. } => one(),
                        _ => BuildError::new(words::NOT_A_PATH, words::THE_PATH_IS_A_SKETCH_OR),
                    });
                };
                if other != sketch {
                    return Err(one());
                }
                let Some(i) = s.tags.iter().position(|t| t == tag) else {
                    return Err(words(k, refusal(p, words::THAT_CURVE_IS_NO_LONGER_IN)));
                };
                if s.state.geometry[i].construction {
                    return Err(words(
                        k,
                        refusal(p, words::A_CONSTRUCTION_CURVE_IS_FOR_REFERENCE),
                    ));
                }
                // absorbed into a corner
                if s.state.geometry[i].geometry.is_dot() {
                    return Err(words(k, refusal(p, words::THAT_CURVE_IS_NO_LONGER_IN)));
                }
                let id = crate::sketch::curve_edge_id(sketch.0, *tag);
                let Some(e) = wires.index_of(Kind::Edge, id) else {
                    return Err(words(k, refusal(p, words::THAT_IS_A_POINT_NOT_A)));
                };
                if !indices.contains(&e) {
                    indices.push(e);
                }
                // and the curves joined with it, one curve
                for j in crate::resolve::joined_edges(&s, *sketch, *tag, &wires) {
                    if !indices.contains(&j) {
                        indices.push(j);
                    }
                }
            }
            let made = sub_shapes(&wires.shape, Kind::Edge, &indices).map_err(|e| {
                occt_failure(e, words::DOES_NOT_BUILD, words::THE_PATH_COULD_NOT_BE_MADE)
            })?;
            name(feature, "sweep.path", &[&wires], made).map_err(naming_failure)
        }
        Pick::Element { .. } => {
            let mut body: Option<&crate::Body> = None;
            let mut indices = vec![];
            for (k, p) in picks.iter().enumerate() {
                let Pick::Element { target } = p else {
                    return Err(match p {
                        Pick::Curve { .. } | Pick::Sketch { .. } => one(),
                        _ => BuildError::new(words::NOT_A_PATH, words::THE_PATH_IS_A_SKETCH_OR),
                    });
                };
                if target.kind() != Kind::Edge {
                    return Err(BuildError::new(
                        words::NOT_A_PATH,
                        words::THE_PATH_IS_A_SKETCH_OR,
                    ));
                }
                let (b, i) = crate::resolve::element_of(cx, p, target, words::THAT_EDGE)
                    .map_err(|r| words(k, r))?;
                if body.is_some_and(|x| x.id != b.id) {
                    return Err(one());
                }
                body = Some(b);
                // a rim a seam splits is picked whole by one of its edges
                for j in cad_occt::sketch::rim_of(&b.shape.shape, i) {
                    if !indices.contains(&j) {
                        indices.push(j);
                    }
                }
            }
            let body = body.expect("a path of edges has its body");
            let made = sub_shapes(&body.shape.shape, Kind::Edge, &indices).map_err(|e| {
                occt_failure(e, words::DOES_NOT_BUILD, words::THE_PATH_COULD_NOT_BE_MADE)
            })?;
            name(feature, "sweep.path", &[&body.shape], made).map_err(naming_failure)
        }
        // some edges of one Projected Curve, as they are there (their
        // ids kept)
        Pick::Curve3d { curve, .. } => {
            let Some(shape) = (cx.curves)(*curve) else {
                return Err(words(0, refusal(first, words::THAT_CURVE_DID_NOT_BUILD_OR)));
            };
            let mut indices = vec![];
            for (k, p) in picks.iter().enumerate() {
                let Pick::Curve3d {
                    curve: other,
                    edge: Some(r),
                } = p
                else {
                    return Err(one());
                };
                if other != curve {
                    return Err(one());
                }
                let Some(i) = cad_topo::resolve(r, &shape).one() else {
                    return Err(words(k, refusal(p, words::THAT_EDGE_IS_NO_LONGER_ON)));
                };
                if !indices.contains(&i) {
                    indices.push(i);
                }
            }
            let made = sub_shapes(&shape.shape, Kind::Edge, &indices).map_err(|e| {
                occt_failure(e, words::DOES_NOT_BUILD, words::THE_PATH_COULD_NOT_BE_MADE)
            })?;
            name(feature, "sweep.path", &[&shape], made).map_err(naming_failure)
        }
        _ => Err(BuildError::new(
            words::NOT_A_PATH,
            words::THE_PATH_IS_A_SKETCH_OR,
        )),
    }
}

/// OCCT's sweep along `path` (MakePipeShell asks its progress never:
/// measured, cad-occt's `how_often_a_loft_and_a_pipe_ask_to_stop`),
/// mitred at sharp corners as the kernel sweeps, run apart so a stop
/// answers at once (`crate::apart`).
fn swept_apart(
    path: &cad_occt::Shape,
    profile: &cad_occt::Shape,
    frenet: bool,
    solid: bool,
    hole: Option<u32>,
    cancel: &Cancel,
) -> Result<cad_occt::Operation, OcctError> {
    let (path, profile) = (path.clone(), profile.clone());
    let run = cancel.clone();
    match crate::apart(cancel, "OCCT's sweep", move || {
        occt_sweep(
            &path,
            &[&profile],
            frenet,
            Transition::RightCorner,
            solid,
            hole,
            &run,
        )
    }) {
        Some(r) => r,
        None if cancel.is_cancelled() => Err(OcctError::Cancelled),
        None => Err(OcctError::Failed(
            words::CAD_FEATURES_THE_SWEEPS_THREAD_DID.text().to_owned(),
        )),
    }
}

/// The bridge's refusal of a sweep in the kernel's words.
fn swept(e: OcctError, words: impl Into<cad_words::Text>) -> BuildError {
    match e {
        OcctError::Cancelled => BuildError::cancelled(),
        OcctError::Failed(raw) if raw.contains("Spine shape cannot form a single wire") => {
            BuildError::new(words::DOES_NOT_JOIN, words::THE_PATHS_CURVES_DO_NOT_JOIN).detail(raw)
        }
        e => occt_failure(e, words::DOES_NOT_BUILD, words),
    }
}

/// Builds a sweep as feature `feature` of `profile` (as
/// `resolve::profile_shape` made it, or a surface's curves) on `plane`
/// along its path, on the bodies `cx` reads: the bodies after it, what it
/// swept (its tool), what its references found.
pub fn sweep(
    feature: u64,
    x: &Sweep,
    plane: &Plane,
    profile: &NamedShape,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, NamedShape, crate::Resolved), BuildError> {
    let before = cx.bodies;
    if x.surface && x.thin.is_some() {
        return Err(BuildError::new(
            words::NO_WALL,
            words::A_SURFACE_HAS_NO_WALL_TO,
        ));
    }
    let path = path_shape(feature, cx, &x.path)?;
    // curves picked may share their sketch with the path (Free mode's are
    // all the Curves'), never a curve
    if let Profile::Curves { rows, .. } = &x.profile {
        if x.path.iter().any(|p| rows.iter().any(|m| m.curve == *p)) {
            return Err(BuildError::new(
                words::OWN_CURVE,
                words::THE_PATH_IS_ONE_OF_THE,
            ));
        }
    } else if let Some(s) = x.profile.sketch()
        && x.path.iter().any(|p| p.links() == Some(s))
    {
        return Err(BuildError::new(
            words::OWN_SKETCH,
            words::THE_PATH_IS_IN_THE_PROFILES,
        ));
    }
    let verdicts = cx.take_verdicts();
    // a thin sweep sweeps a wall along the profile's curves
    let wall = match x.thin {
        None => None,
        Some(thin) => {
            let faces = faces_of(feature, plane, profile, cancel).ok();
            let w = thin_band(feature, profile, faces.as_ref(), plane, thin, cancel)?;
            if w.faces.len() != 1 {
                return Err(BuildError::new(
                    words::ONE_REGION,
                    words::A_THIN_SWEEP_TAKES_ONE_REGION,
                ));
            }
            Some(w)
        }
    };
    let region = match x.surface || x.thin.is_some() {
        true => None,
        false => one_region(
            feature,
            plane,
            profile,
            cancel,
            words::A_SWEEP_TAKES_ONE_REGION,
        )?,
    };
    let used = wall.as_ref().or(region.as_ref()).unwrap_or(profile);
    let made = swept_apart(&path.shape, &used.shape, x.frenet, !x.surface, None, cancel)
        .map_err(|e| swept(e, words::THE_PROFILE_DOES_NOT_SWEEP_ALONG))?;
    let mut tool = name(feature, "sweep", &[&path, used], made).map_err(naming_failure)?;
    if tool.faces.is_empty() {
        return Err(BuildError::new(
            words::DOES_NOT_BUILD,
            words::THE_PROFILE_DOES_NOT_SWEEP_ALONG,
        ));
    }
    tool = tool.faces_owned_by(feature);
    // a surface is a body of its own
    if x.surface {
        let bodies = add_tool(feature, &tool, before, Merge::Off, cancel)?;
        return Ok((bodies, tool, verdicts));
    }
    // what the profile's holes sweep, taken out (FreeCAD's Part::Sweep
    // sweeps a section's outer wire alone: the kernel's Hollow)
    let chains = hole_chains(&[&used.shape], false);
    if chains > 0 {
        let mut holes = vec![];
        for k in 0..chains {
            let made = swept_apart(&path.shape, &used.shape, x.frenet, true, Some(k), cancel)
                .map_err(|e| swept(e, words::ITS_HOLES_DO_NOT_SWEEP_ALONG))?;
            holes.push(name(feature, "sweep.hole", &[&path, used], made).map_err(naming_failure)?);
        }
        tool = hollow(feature, &tool, &holes, "sweep.hollow", cancel)
            .map_err(|e| {
                if e.cancelled {
                    e
                } else {
                    BuildError::new(words::DOES_NOT_BUILD, words::ITS_HOLES_DO_NOT_SWEEP_ALONG)
                        .detail(e.message.english())
                }
            })?
            .faces_owned_by(feature);
    }
    if tool.shape.solids() == 0 {
        return Err(BuildError::new(
            words::NO_SOLID,
            words::THE_PROFILE_DOES_NOT_MAKE_A,
        ));
    }
    if !tool.shape.is_valid_parallel().unwrap_or(false) {
        return Err(BuildError::new(
            words::PASSES_THROUGH_ITSELF,
            words::THE_SWEEP_PASSES_THROUGH_ITSELF_A,
        ));
    }
    let operation = match x.operation {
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
    let only = crate::bodies::limit(&x.only, !x.merge && operation == Operation::Add);
    let bodies = crate::bodies::reaching(only, before, |reached| {
        if operation == Operation::Cut {
            cut_again(feature, &tool, reached, cx.again, cancel)
        } else {
            add_tool(feature, &tool, reached, cx.merge(x.merge), cancel)
        }
    })?;
    Ok((bodies, tool, verdicts))
}
