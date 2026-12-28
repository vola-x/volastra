//! Revolve: FreeCAD's `Part::Revolution` (FeatureRevolution.cpp,
//! makeElementRevolve) with the Bull's-eye face maker and Solid on, as the
//! app's kernel builds one (`sweeps.build_revolve`): Blind, Mid Plane
//! (FreeCAD's Symmetric: the profile turned back half way) and Two
//! Directions (the result turned back by the second angle), a thin wall,
//! added or cut. The axis is a line that does not move, a sketch's line
//! (its centreline) found by its lasting tag, or a body's straight edge
//! found by its reference: read again on every build, so it follows edits.
//!
//! Not carried: FreeCAD took an infinite line's
//! base from its far end, 1e100 away (FeatureRevolution.cpp:178, fixed in
//! the app's patch); here an axis is a point and a direction.

use crate::bodies::{Bodies, Merge, add_tool, cut_again, inside_any, naming_failure, occt_failure};
use crate::extrude::{Operation, Profile};
use crate::profile::{Thin, faces_of, inside_points, thin_band};
use crate::resolve::{Axis, Cx, Pick, axis_of, one};
use crate::sketch::Plane;
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, revolve as occt_revolve, rotation_matrix, transform};
use cad_topo::{NamedShape, name};
use cad_words::features::revolve as words;
use serde::{Deserialize, Serialize};

/// Where a revolve ends: degrees about its axis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "end", rename_all = "snake_case")]
pub enum RevolveEnd {
    /// `angle` about the axis; negative turns the other way.
    Blind { angle: f64 },
    /// Half `angle` each side of the profile.
    MidPlane { angle: f64 },
    /// `angle` one way and `second` the other.
    TwoDirections { angle: f64, second: f64 },
}

impl RevolveEnd {
    /// (total, symmetric, the angle it starts turned back by), degrees
    /// (the kernel's `sweeps.angles`).
    pub fn angles(&self) -> (f64, bool, f64) {
        match *self {
            RevolveEnd::Blind { angle } => (angle, false, 0.0),
            RevolveEnd::MidPlane { angle } => (angle.abs(), true, 0.0),
            RevolveEnd::TwoDirections { angle, second } => (angle + second, false, second),
        }
    }
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Revolve {
    /// What it turns (as an extrude's).
    pub profile: Profile,
    /// What it builds on when it is a join (see `Extrude::bases`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<ObjectId>,
    /// What it turns about (`resolve::axis_of`): a line, an edge, a round
    /// face, an axis.
    pub axis: Pick,
    #[serde(default)]
    pub operation: Operation,
    pub end: RevolveEnd,
    #[serde(default)]
    pub thin: Option<Thin>,
    #[serde(default = "yes")]
    pub merge: bool,
    /// A surface (Surface-Revolve, the kernel's surface
    /// revolve): the profile's curves turned as they are, open ones too (a
    /// whole sketch, or a face's edges), into a surface body of its own;
    /// never thin, never added to or cut from a body.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub surface: bool,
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

impl Revolve {
    /// The bodies its build is limited to.
    fn limit(&self) -> &[ObjectId] {
        let apart = self.surface || !self.merge && self.operation == Operation::Add;
        crate::bodies::limit(&self.only, apart)
    }

    pub fn links(&self) -> Vec<ObjectId> {
        let mut v: Vec<ObjectId> = self
            .profile
            .sketches()
            .into_iter()
            .chain(self.profile.curve_links())
            .chain(self.bases.iter().copied())
            .collect();
        if let Some(sketch) = self.axis.links()
            && !v.contains(&sketch)
        {
            v.push(sketch);
        }
        v
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Where a revolve turns: its angles (a whole turn within tolerance made
/// whole), its axis, and a point well inside its profile, off the axis.
#[derive(Clone, Copy)]
struct Turn {
    total: f64,
    symmetric: bool,
    back: f64,
    point: [f64; 3],
    direction: [f64; 3],
    centre: [f64; 3],
}

/// What a revolve reads before it turns: where it turns, and its
/// profile's faces (a thin wall's band).
struct Setup {
    turn: Turn,
    faces: NamedShape,
}

fn setup(
    feature: u64,
    r: &Revolve,
    plane: &Plane,
    wires: &NamedShape,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<Setup, BuildError> {
    let (total, symmetric, back) = r.end.angles();
    if total.is_nan() || back.is_nan() {
        return Err(BuildError::new(
            words::NO_ANGLE,
            words::ITS_ANGLE_IS_NOT_A_NUMBER,
        ));
    }
    if total.abs() < 1e-6 {
        return Err(BuildError::new(
            words::NO_ANGLE,
            words::A_REVOLVE_NEEDS_AN_ANGLE,
        ));
    }
    if total.abs() > 360.0 + 1e-6 {
        return Err(BuildError::new(
            words::TOO_FAR,
            words::A_REVOLVE_TURNS_360_AT_MOST,
        ));
    }
    // within the tolerance of a whole turn is a whole turn: OCCT folds an
    // angle past 2 pi back into the turn and makes a sliver of what is
    // over, and an angle made of an expression lands a hair past
    let total = if (total.abs() - 360.0).abs() <= 1e-6 {
        360.0f64.copysign(total)
    } else {
        total
    };
    if r.surface && r.thin.is_some() {
        return Err(BuildError::new(
            words::NO_WALL,
            words::A_SURFACE_HAS_NO_WALL_TO,
        ));
    }
    let Axis { point, direction } = one("axis", axis_of(cx, &r.axis))?;
    let faces = match (r.surface, r.thin) {
        // a surface turns the profile's curves as they are, a copy of its
        // own (OCCT's revolution writes into what it turns)
        (true, _) => crate::profile::private_copy(wires).unwrap_or_else(|| wires.clone()),
        (false, None) => faces_of(feature, plane, wires, cancel)?,
        (false, Some(thin)) => {
            let faces = faces_of(feature, plane, wires, cancel).ok();
            thin_band(feature, wires, faces.as_ref(), plane, thin, cancel)?
        }
    };
    // a surface's middle is its curves' (the kernel's: the sketch shape's
    // box centre)
    let centre = if r.surface {
        let (lo, hi) = crate::bodies::box_of(wires);
        [
            0.5 * (lo[0] + hi[0]),
            0.5 * (lo[1] + hi[1]),
            0.5 * (lo[2] + hi[2]),
        ]
    } else {
        inside_points(&faces)
            .first()
            .copied()
            .unwrap_or(plane.origin)
    };
    let off = [
        centre[0] - point[0],
        centre[1] - point[1],
        centre[2] - point[2],
    ];
    let along = dot(off, direction);
    let square = [
        off[0] - along * direction[0],
        off[1] - along * direction[1],
        off[2] - along * direction[2],
    ];
    if dot(square, square).sqrt() < 1e-6 {
        return Err(BuildError::new(
            words::ON_THE_AXIS,
            words::THE_PROFILE_LIES_ON_THE_AXIS,
        ));
    }
    Ok(Setup {
        turn: Turn {
            total,
            symmetric,
            back,
            point,
            direction,
            centre,
        },
        faces,
    })
}

/// Whether it adds or cuts: what it was told, or for `Auto` a point well
/// inside its profile turned a little way round, the way it turns (a
/// degree, half of one for Mid Plane): in material, it cuts (the kernel's
/// `build_revolve`).
fn operation_of(r: &Revolve, s: &Turn, before: &Bodies) -> Result<Operation, BuildError> {
    let solids = before.solids().count() > 0;
    let operation = match r.operation {
        _ if r.surface => Operation::Add,
        Operation::Auto if !solids => Operation::Add,
        Operation::Auto => {
            let mut step: f64 = if s.total >= 0.0 { 1.0 } else { -1.0 };
            if s.symmetric {
                step *= 0.5;
            }
            let m = rotation_matrix(s.point, s.direction, (step - s.back).to_radians())
                .expect("a unit axis");
            let c = s.centre;
            let p = [
                m[0] * c[0] + m[1] * c[1] + m[2] * c[2] + m[3],
                m[4] * c[0] + m[5] * c[1] + m[6] * c[2] + m[7],
                m[8] * c[0] + m[9] * c[1] + m[10] * c[2] + m[11],
            ];
            if inside_any(before, p) {
                Operation::Cut
            } else {
                Operation::Add
            }
        }
        op => op,
    };
    if operation == Operation::Cut && !solids {
        return Err(BuildError::new(
            words::NO_SOLID,
            words::THERE_IS_NO_SOLID_TO_CUT,
        ));
    }
    Ok(operation)
}

/// What a revolve decides before it turns: whether it adds or cuts, as its
/// build would (an `Auto` one probes a little way round from inside its
/// profile), on the bodies before it (`cx`'s), without turning it: what
/// the engine keeps of an Auto revolve, as the kernel builds a revolve or
/// a cut revolve once.
pub fn decide_revolve(
    feature: u64,
    r: &Revolve,
    plane: &Plane,
    wires: &NamedShape,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<Operation, BuildError> {
    let s = setup(feature, r, plane, wires, cx, cancel)?;
    operation_of(r, &s.turn, &cx.bodies.reached(r.limit())?)
}

/// Builds a revolve as feature `feature`; the bodies after it, what it
/// turned out (its tool), what its references found.
pub fn revolve(
    feature: u64,
    r: &Revolve,
    plane: &Plane,
    wires: &NamedShape,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, NamedShape, crate::Resolved), BuildError> {
    let before = cx.bodies;
    let Setup { turn, faces } = setup(feature, r, plane, wires, cx, cancel)?;
    let verdicts = cx.take_verdicts();
    let Turn {
        total,
        symmetric,
        back,
        point,
        direction,
        ..
    } = turn;
    // an axis a hair off the profile's vertices on it (an edge drawn on the
    // axis as clicks put it, a little over): through those vertices, which
    // OCCT's revolve otherwise refuses or makes a solid through itself of
    let (point, direction) = on_the_axis(&faces, point, direction).unwrap_or((point, direction));
    // FreeCAD's Symmetric turns the profile back half the angle; Two
    // Directions turns the result back by the second (the kernel's
    // Placement): the profile turned back by both before it revolves
    let start = -back - if symmetric { total / 2.0 } else { 0.0 };
    let source = if start.abs() > 1e-12 {
        let m = rotation_matrix(point, direction, start.to_radians()).ok_or_else(|| {
            BuildError::new(words::NOT_A_LINE, words::A_REVOLVE_TURNS_ABOUT_A_STRAIGHT)
        })?;
        let turned = transform(&faces.shape, m, false).map_err(|e| {
            occt_failure(
                e,
                words::DOES_NOT_BUILD,
                words::THE_REVOLVE_COULD_NOT_BE_BUILT,
            )
        })?;
        name(feature, "revolve.turn", &[&faces], turned).map_err(naming_failure)?
    } else {
        faces
    };
    let made =
        occt_revolve(&source.shape, point, direction, total.to_radians(), cancel).map_err(|e| {
            occt_failure(
                e,
                words::DOES_NOT_BUILD,
                words::THE_PROFILE_DOES_NOT_REVOLVE_ABOUT,
            )
        })?;
    let tool = name(feature, "revolve", &[&source], made)
        .map_err(naming_failure)?
        .faces_owned_by(feature);
    if tool.faces.is_empty() {
        return Err(BuildError::new(
            words::DOES_NOT_BUILD,
            words::THE_PROFILE_DOES_NOT_REVOLVE_ABOUT,
        ));
    }
    // a surface is a body of its own, as it turned out
    if r.surface {
        let bodies = add_tool(feature, &tool, before, Merge::Off, cancel)?;
        return Ok((bodies, tool, verdicts));
    }
    if tool.shape.solids() == 0 {
        return Err(BuildError::new(
            words::NO_SOLID,
            words::THE_PROFILE_DOES_NOT_MAKE_A,
        ));
    }
    if !tool.shape.is_valid_parallel().unwrap_or(false) {
        return Err(BuildError::new(
            words::CROSSES_THE_AXIS,
            words::THE_PROFILE_CROSSES_THE_AXIS_THE,
        ));
    }
    let operation = operation_of(r, &turn, &before.reached(r.limit())?)?;
    let tool = cx.tool(tool);
    let bodies = crate::bodies::reaching(r.limit(), before, |reached| {
        if operation == Operation::Cut {
            cut_again(feature, &tool, reached, cx.again, cancel)
        } else {
            add_tool(feature, &tool, reached, cx.merge(r.merge), cancel)
        }
    })?;
    Ok((bodies, tool, verdicts))
}

/// How far off its axis a profile's vertex may lie and still be taken as on
/// it: a thousandth of the profile's size.
const ON_AXIS: f64 = 1e-3;

/// The axis through `point` along `direction` moved onto the profile's
/// vertices that lie within [`ON_AXIS`] of its size of it but not on it:
/// through the two farthest apart, else parallel through the one; none
/// where no vertex is that near, or every near one is on it already.
fn on_the_axis(
    profile: &NamedShape,
    point: [f64; 3],
    direction: [f64; 3],
) -> Option<([f64; 3], [f64; 3])> {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let len = dot(direction, direction).sqrt();
    if len < 1e-12 {
        return None;
    }
    let d = [direction[0] / len, direction[1] / len, direction[2] / len];
    let off = |v: [f64; 3]| {
        let w = sub(v, point);
        let a = dot(w, d);
        let r = sub(w, [d[0] * a, d[1] * a, d[2] * a]);
        dot(r, r).sqrt()
    };
    let (b0, b1) = crate::bodies::box_of(profile);
    let size = dot(sub(b1, b0), sub(b1, b0)).sqrt();
    let near: Vec<[f64; 3]> = profile
        .topology
        .vertices
        .iter()
        .copied()
        .filter(|v| off(*v) <= ON_AXIS * size)
        .collect();
    if near.iter().all(|v| off(*v) <= 1e-9) {
        return None;
    }
    // the two near vertices farthest apart along the axis
    let at = |v: &[f64; 3]| dot(sub(*v, point), d);
    let lo = near.iter().min_by(|a, b| at(a).total_cmp(&at(b)))?;
    let hi = near.iter().max_by(|a, b| at(a).total_cmp(&at(b)))?;
    let span = sub(*hi, *lo);
    let long = dot(span, span).sqrt();
    if long > ON_AXIS * size {
        return Some((*lo, [span[0] / long, span[1] / long, span[2] / long]));
    }
    // one: the axis through it, as it went
    Some((*lo, d))
}
