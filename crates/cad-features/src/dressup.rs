//! Fillet and Chamfer: FreeCAD's `Part::Fillet` and `Part::Chamfer` (FeatureFillet.cpp,
//! FeatureChamfer.cpp, makeElementFillet and makeElementChamfer), as the app's kernel builds them
//! (`builders.build_dressup`): edges, each found again by its reference (kept, followed into its
//! pieces, found by its geometry; lost or ambiguous fails the feature, never a guess); a radius
//! each end (a variable fillet), a chamfer's two distances or distance and angle. An edge of a
//! tangent chain rounds the whole chain (OCCT's contour). Run apart, so a cancel answers at once
//! (OCCT 8.0.1's fillet never asks). Edges on several bodies are rounded on each body in turn, one
//! feature: it is then a join, built on the whole part before it (`bases`), where one on a single
//! body builds on that body alone.

use crate::apart::apart;
use crate::bodies::{Bodies, Body, naming_failure, occt_failure};
use crate::resolve::{Cx, edges_of};
use crate::target::{Target, refused};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, chamfer as occt_chamfer, fillet_radii};
use cad_topo::{NamedShape, name};
use cad_words::Text;
use cad_words::features::dressup as words;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fillet {
    /// The feature it builds on.
    pub base: ObjectId,
    pub edges: Vec<Target>,
    /// mm, every edge's unless `radii` says.
    pub radius: f64,
    /// Each edge's radius at its start and end (a variable fillet), in
    /// the order of `edges`; empty: `radius` all along.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub radii: Vec<[f64; 2]>,
    /// The features it builds on when its edges are on more than one body: a join's, the whole part before it, `base` the
    /// last of them; empty, it changes one body, built on `base`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<ObjectId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chamfer {
    pub base: ObjectId,
    pub edges: Vec<Target>,
    /// mm: the distance on the edge's first face (both, alone).
    pub size: f64,
    /// The distance on the other face, or with `angle` the angle from the
    /// first face in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub angle: bool,
    /// The features it builds on when its edges are on more than one body: a join's, the whole part before it, `base` the
    /// last of them; empty, it changes one body, built on `base`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<ObjectId>,
}

impl Fillet {
    /// What it builds on: `bases` where its edges are on several bodies,
    /// else `base`.
    pub fn builds_on(&self) -> Vec<ObjectId> {
        builds_on(self.base, &self.bases)
    }
}

impl Chamfer {
    /// What it builds on: `bases` where its edges are on several bodies,
    /// else `base`.
    pub fn builds_on(&self) -> Vec<ObjectId> {
        builds_on(self.base, &self.bases)
    }
}

fn builds_on(base: ObjectId, bases: &[ObjectId]) -> Vec<ObjectId> {
    if bases.is_empty() {
        vec![base]
    } else {
        bases.to_vec()
    }
}

/// A dress-up's edges by the body each is on, in the order the bodies are
/// first picked: each body's own edges, by their place among all of them.
fn by_body(cx: &Cx<'_>, edges: &[Target]) -> Vec<Vec<usize>> {
    let mut groups: Vec<(ObjectId, Vec<usize>)> = vec![];
    for (k, e) in edges.iter().enumerate() {
        let on = cx.as_last(e).on(cx.bodies).0.map_or(e.body, |b| b.id);
        match groups.iter_mut().find(|(b, _)| *b == on) {
            Some((_, ks)) => ks.push(k),
            None => groups.push((on, vec![k])),
        }
    }
    groups.into_iter().map(|(_, ks)| ks).collect()
}

/// "", or " on Body2" where a dress-up's edges are on several bodies: which
/// one a refusal is of.
fn on_which(groups: usize, body: ObjectId) -> Text {
    if groups > 1 {
        words::on_body(crate::cut::body_mark(body))
    } else {
        Text::default()
    }
}

/// The body a dress-up's edges are on, each edge found as (pick, its index
/// on the body), and each pick's verdict.
type EdgesFound<'a> = (&'a crate::Body, Vec<(usize, u32)>, crate::Resolved);

/// The edges a dress-up's references find on one body (through
/// `resolve::edges_of`), and the verdicts; refused with every unusable
/// pick's reason.
fn edges_on_one_body<'a>(
    edges: &[Target],
    cx: &Cx<'a>,
    none: cad_words::Msg,
    what: cad_words::Msg,
) -> Result<EdgesFound<'a>, BuildError> {
    if edges.is_empty() {
        return Err(BuildError::new(words::NO_EDGES, none));
    }
    let (picks, body, found) = edges_of(cx, edges, what);
    if let Some(e) = refused(&picks) {
        return Err(e);
    }
    let body = body.ok_or_else(|| {
        BuildError::new(
            words::MISSING_GEOMETRY,
            words::SOMETHING_IT_WAS_GIVEN_IS_GONE,
        )
    })?;
    let verdicts = edges
        .iter()
        .cloned()
        .zip(picks.into_iter().map(|p| p.verdict));
    Ok((body, found, verdicts.collect()))
}

/// On a sheet metal body, the normals of the panels its edges cross: a fillet or a
/// chamfer there takes only the corners cut through the sheet, its thickness long and
/// square to a panel. That is what a laser cuts, and its wall stays square to the sheet,
/// so it still lies flat, as Break Corner's do. None on
/// a body that is no sheet.
fn through_the_sheet(
    body: &Body,
    edges: &[u32],
    tool: &str,
) -> Result<Option<Vec<[f64; 3]>>, BuildError> {
    let Some(sheet) = body.sheet.as_deref() else {
        return Ok(None);
    };
    let mut normals: Vec<[f64; 3]> = vec![];
    for &e in edges {
        let Some(n) = crate::sheet::across_normal(&body.shape, e, sheet.thickness) else {
            return Err(BuildError::new(
                words::SHEET_METAL,
                words::on_sheet_metal_a_tool_goes(tool),
            ));
        };
        if !normals.iter().any(|m| dot(*m, n).abs() > 1.0 - 1e-9) {
            normals.push(n);
        }
    }
    Ok(Some(normals))
}

/// What a fillet or a chamfer made on a sheet stands square to it: each face it made a
/// plane across the sheet or a cylinder through it.
fn still_square(
    named: &NamedShape,
    feature: u64,
    normals: Option<&[[f64; 3]]>,
    tool: &str,
) -> Result<(), BuildError> {
    let Some(normals) = normals else {
        return Ok(());
    };
    let square = named
        .topology
        .faces
        .iter()
        .zip(named.faces.iter())
        .filter(|(_, e)| e.made_by == feature)
        .all(|(f, _)| {
            let d = f.direction;
            let len = dot(d, d).sqrt();
            len > 0.0
                && normals.iter().any(|n| {
                    let c = dot(d, *n).abs() / len;
                    match f.surface {
                        0 => c < 1e-6,
                        1 => c > 1.0 - 1e-6,
                        _ => false,
                    }
                })
        });
    if square {
        Ok(())
    } else {
        Err(BuildError::new(
            words::SHEET_METAL,
            words::that_tool_would_not_stay_square(tool),
        ))
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn all_of(n: usize) -> Text {
    words::all_of_n(n)
}

/// Rounds a fillet's edges on the bodies before it (`cx`'s): each body's
/// edges on that body.
pub fn fillet(
    feature: u64,
    f: &Fillet,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, crate::Resolved), BuildError> {
    let positive = |r: f64| r.is_finite() && r > 0.0;
    if !positive(f.radius) || f.radii.iter().flatten().any(|r| !positive(*r)) {
        return Err(BuildError::new(
            words::NO_RADIUS,
            words::A_FILLETS_RADIUS_MUST_BE_MORE,
        ));
    }
    if !f.radii.is_empty() && f.radii.len() != f.edges.len() {
        return Err(BuildError::new(
            words::NO_RADIUS,
            words::EACH_EDGE_NEEDS_ITS_RADII,
        ));
    }
    if f.edges.is_empty() {
        return Err(BuildError::new(
            words::NO_EDGES,
            words::IT_ROUNDS_NO_EDGES_PICK_SOME,
        ));
    }
    let groups = by_body(cx, &f.edges);
    let mut out = cx.bodies.clone();
    let mut verdicts: Vec<(usize, crate::Resolved)> = vec![];
    for ks in &groups {
        let edges: Vec<Target> = ks.iter().map(|&k| f.edges[k].clone()).collect();
        let (body, found, said) = edges_on_one_body(
            &edges,
            cx,
            words::IT_ROUNDS_NO_EDGES_PICK_SOME,
            words::THE_EDGE_IT_ROUNDS,
        )?;
        // each edge's radii by its place among all of them
        let radius = |k: usize| f.radii.get(ks[k]).copied().unwrap_or([f.radius, f.radius]);
        let which = (ks.len(), groups.len());
        let named = round_one(feature, f, body, &found, &radius, which, cancel)?;
        out = out.with(body.id, feature, named);
        verdicts.push((ks[0], said));
    }
    Ok((out, in_order(&f.edges, verdicts)))
}

/// One body's edges of a fillet rounded: `found` its edges as (pick, index
/// on the body), `radius` each pick's radii.
fn round_one(
    feature: u64,
    f: &Fillet,
    body: &Body,
    found: &[(usize, u32)],
    radius: &dyn Fn(usize) -> [f64; 2],
    (picks, groups): (usize, usize),
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let edges: Vec<u32> = found.iter().map(|(_, i)| *i).collect();
    let sheet = through_the_sheet(body, &edges, "fillet")?;
    if sheet.is_some()
        && found.iter().any(|(k, _)| {
            let [a, b] = radius(*k);
            (a - b).abs() > 1e-9
        })
    {
        return Err(BuildError::new(
            words::SHEET_METAL,
            words::ON_SHEET_METAL_A_FILLET_KEEPS,
        ));
    }
    let start: Vec<f64> = found.iter().map(|(k, _)| radius(*k)[0]).collect();
    let end: Vec<f64> = found.iter().map(|(k, _)| radius(*k)[1]).collect();
    let shape = body.shape.shape.clone();
    let run = cancel.clone();
    let made = match apart(cancel, "OCCT's fillet", move || {
        fillet_radii(&shape, &edges, &start, &end, &run)
    }) {
        Some(r) => r,
        None if cancel.is_cancelled() => return Err(BuildError::cancelled()),
        None => {
            return Err(BuildError::new(
                words::DOES_NOT_BUILD,
                words::THE_FILLET_COULD_NOT_BE_BUILT,
            ));
        }
    };
    let on = on_which(groups, body.id);
    let made = made.map_err(|e| {
        let said = |w: &str| matches!(&e, cad_occt::OcctError::Failed(m) if m.contains(w));
        // OCCT takes no edge whose faces meet tangentially: no radius rounds
        // it, and the radius was blamed
        if said("no suitable edges") {
            return occt_failure(
                e,
                words::NO_CORNER_TO_ROUND,
                words::the_faces_meet_smoothly_along_so(all_of(picks), on.clone()),
            );
        }
        // built, and broken: no fault of the radius, which may well fit. A round runs on along the edges that carry on
        // smoothly from those picked and stops where they turn a corner,
        // which is where it most often breaks: rounding the edges past the
        // corner too builds it
        let message = if said("not a valid solid") {
            words::a_radius_mm_fillet_makes_a_broken(on.clone(), f.radius)
        } else {
            words::the_radius_mm_does_not_fit(all_of(picks), on.clone(), f.radius)
        };
        occt_failure(e, words::THE_RADIUS_DOES_NOT_FIT, message)
    })?;
    let named = name(feature, "fillet", &[&body.shape], made).map_err(naming_failure)?;
    still_square(&named, feature, sheet.as_deref(), "fillet")?;
    Ok(named)
}

/// Each body's verdicts, put back in the order the edges were picked.
fn in_order(edges: &[Target], groups: Vec<(usize, crate::Resolved)>) -> crate::Resolved {
    let mut all: Vec<_> = groups.into_iter().flat_map(|(_, v)| v).collect();
    all.sort_by_key(|(t, _)| edges.iter().position(|e| e == t).unwrap_or(usize::MAX));
    all
}

/// Chamfers a chamfer's edges on the bodies before it (`cx`'s): each
/// body's edges on that body.
pub fn chamfer(
    feature: u64,
    c: &Chamfer,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, crate::Resolved), BuildError> {
    let positive = |r: f64| r.is_finite() && r > 0.0;
    if !positive(c.size) || c.second.is_some_and(|s| !positive(s)) {
        return Err(BuildError::new(
            words::NO_SIZE,
            words::A_CHAMFERS_SIZE_MUST_BE_MORE,
        ));
    }
    if c.angle && c.second.is_some_and(|a| a >= 90.0) {
        return Err(BuildError::new(
            words::NO_SIZE,
            words::A_CHAMFERS_ANGLE_IS_LESS_THAN,
        ));
    }
    if c.edges.is_empty() {
        return Err(BuildError::new(
            words::NO_EDGES,
            words::IT_CHAMFERS_NO_EDGES_PICK_SOME,
        ));
    }
    let groups = by_body(cx, &c.edges);
    let mut out = cx.bodies.clone();
    let mut verdicts: Vec<(usize, crate::Resolved)> = vec![];
    for ks in &groups {
        let edges: Vec<Target> = ks.iter().map(|&k| c.edges[k].clone()).collect();
        let (body, found, said) = edges_on_one_body(
            &edges,
            cx,
            words::IT_CHAMFERS_NO_EDGES_PICK_SOME,
            words::THE_EDGE_IT_CHAMFERS,
        )?;
        let named = chamfer_one(feature, c, body, &found, (ks.len(), groups.len()), cancel)?;
        out = out.with(body.id, feature, named);
        verdicts.push((ks[0], said));
    }
    Ok((out, in_order(&c.edges, verdicts)))
}

/// One body's edges of a chamfer cut: `found` its edges as (pick, index
/// on the body).
fn chamfer_one(
    feature: u64,
    c: &Chamfer,
    body: &Body,
    found: &[(usize, u32)],
    (picks, groups): (usize, usize),
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let edges: Vec<u32> = found.iter().map(|(_, i)| *i).collect();
    let sheet = through_the_sheet(body, &edges, "chamfer")?;
    let faces = vec![0u32; edges.len()];
    let first = vec![c.size; edges.len()];
    let second = match (c.second, c.angle) {
        (Some(a), true) => vec![a.to_radians(); edges.len()],
        (Some(s), false) => vec![s; edges.len()],
        (None, _) => first.clone(),
    };
    let angle = c.angle && c.second.is_some();
    let shape = body.shape.shape.clone();
    let run = cancel.clone();
    let made = match apart(cancel, "OCCT's chamfer", move || {
        occt_chamfer(&shape, &edges, &faces, &first, &second, angle, &run)
    }) {
        Some(r) => r,
        None if cancel.is_cancelled() => return Err(BuildError::cancelled()),
        None => {
            return Err(BuildError::new(
                words::DOES_NOT_BUILD,
                words::THE_CHAMFER_COULD_NOT_BE_BUILT,
            ));
        }
    };
    let on = on_which(groups, body.id);
    let made = made.map_err(|e| {
        occt_failure(
            e,
            words::THE_SIZE_DOES_NOT_FIT,
            words::the_size_mm_chamfer_does_not_fit(all_of(picks), on.clone(), c.size),
        )
    })?;
    let named = name(feature, "chamfer", &[&body.shape], made).map_err(naming_failure)?;
    still_square(&named, feature, sheet.as_deref(), "chamfer")?;
    Ok(named)
}
