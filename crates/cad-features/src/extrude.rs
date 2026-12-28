//! Extrude: FreeCAD's `Part::Extrusion` (FeatureExtrusion.cpp:
//! `computeFinalParameters`, `extrudeShape`) with the Bull's-eye face maker
//! and Solid on, as the app's kernel builds one (`builders.build_extrude`,
//! `extrudeends.py`): Blind, Mid Plane, Through All, Up To Vertex, Up To
//! Next, Up To Surface, Up To Body, Offset From Surface; Direction 2; a
//! thin wall; added to the bodies it touches or cut from those it cuts
//! into. Each OCCT step named through cad-topo's wrapper.
//!
//! An end that stops at something is made long enough to pass it and cut
//! back there (OCCT's splitter, as the kernel's `Ends` slices with
//! `BOPTools.SplitAPI`), the pieces at the profile kept: a slanted or
//! curved face, or a body, shapes the end.

use crate::bodies::{
    Bodies, add_tool, box_of, box_reach, cut_again, cut_reach, inside_any, naming_failure,
    occt_failure, through_length,
};
use crate::profile::{Thin, faces_of, inside_points, thin_band};
use crate::resolve::{Cutter, Cx, Pick, bodies_of, cutter_of, one, point_of};
use crate::sketch::Plane;
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Shape, prism, split_keep, transform, translation};
use cad_topo::{NamedShape, name};
use cad_words::features::extrude as words;
use serde::{Deserialize, Serialize};

/// What a feature that makes a solid does with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    /// Adds, unless it starts into material: then it cuts.
    #[default]
    Auto,
    Add,
    Cut,
}

/// Where an extrude ends (its end conditions). Every end but Blind
/// and Mid Plane goes along the profile's normal, or against it when
/// `reversed`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "end", rename_all = "snake_case")]
pub enum End {
    /// mm, signed along the profile's normal.
    Blind { length: f64 },
    /// Half each side of the profile.
    MidPlane { length: f64 },
    ThroughAll {
        #[serde(default)]
        reversed: bool,
    },
    UpToNext {
        #[serde(default)]
        reversed: bool,
    },
    /// On the plane through a point (`resolve::point_of`) square to the
    /// way it goes.
    UpToVertex {
        vertex: Pick,
        #[serde(default)]
        reversed: bool,
    },
    /// To a face, a plane or a surface (`resolve::cutter_of`), which shapes
    /// the end: a flat one as its whole plane, a curved one carried on.
    UpToSurface {
        face: Pick,
        #[serde(default)]
        reversed: bool,
    },
    /// To where it meets a body (`resolve::bodies_of`).
    UpToBody {
        body: Pick,
        #[serde(default)]
        reversed: bool,
    },
    OffsetFromSurface {
        face: Pick,
        offset: f64,
        #[serde(default)]
        past: bool,
        #[serde(default)]
        reversed: bool,
    },
}

impl End {
    /// A length end's length, signed the way it goes; one, signed by
    /// `reversed`, for any other (the kernel's `_signed_length`).
    pub fn signed(&self) -> f64 {
        match self {
            End::Blind { length } | End::MidPlane { length } => *length,
            End::ThroughAll { reversed }
            | End::UpToNext { reversed }
            | End::UpToVertex { reversed, .. }
            | End::UpToSurface { reversed, .. }
            | End::UpToBody { reversed, .. }
            | End::OffsetFromSurface { reversed, .. } => {
                if *reversed {
                    -1.0
                } else {
                    1.0
                }
            }
        }
    }

    /// Whether it is shaped by what it stops at (cut back there).
    pub fn trims(&self) -> bool {
        matches!(
            self,
            End::UpToNext { .. }
                | End::UpToSurface { .. }
                | End::UpToBody { .. }
                | End::OffsetFromSurface { .. }
        )
    }

    /// Its words in the panel, for a message.
    pub fn words(&self) -> cad_words::Msg {
        match self {
            End::Blind { .. } => words::BLIND,
            End::MidPlane { .. } => words::MID_PLANE,
            End::ThroughAll { .. } => words::THROUGH_ALL,
            End::UpToNext { .. } => words::UP_TO_NEXT,
            End::UpToVertex { .. } => words::UP_TO_VERTEX,
            End::UpToSurface { .. } => words::UP_TO_SURFACE,
            End::UpToBody { .. } => words::UP_TO_BODY,
            End::OffsetFromSurface { .. } => words::OFFSET_FROM_SURFACE,
        }
    }

    /// What it stops at, picked.
    pub fn pick(&self) -> Option<&Pick> {
        match self {
            End::UpToVertex { vertex, .. } => Some(vertex),
            End::UpToSurface { face, .. } | End::OffsetFromSurface { face, .. } => Some(face),
            End::UpToBody { body, .. } => Some(body),
            _ => None,
        }
    }
}

fn yes() -> bool {
    true
}

/// Where an extrude starts (From): its profile where it lies, or carried along the way it goes to a
/// plane, an offset from its own or one picked. Its ends are measured from there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum Start {
    /// The profile's own plane.
    #[default]
    Sketch,
    /// The profile's plane moved `distance` mm along its normal (signed).
    Offset { distance: f64 },
    /// A plane or a flat face parallel to the profile (`resolve::plane_of`).
    Plane { plane: Pick },
}

impl Start {
    pub fn is_sketch(&self) -> bool {
        matches!(self, Start::Sketch)
    }

    /// The plane picked.
    pub fn pick(&self) -> Option<&Pick> {
        match self {
            Start::Plane { plane } => Some(plane),
            _ => None,
        }
    }
}

/// An extrude's draft (its call's Draft): its sides lean
/// `angle` degrees, in as it goes (a boss narrowing as it rises, a cut as
/// it goes in), or out when `outward`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Taper {
    pub angle: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outward: bool,
}

impl Taper {
    /// FreeCAD's taper angle for it (`TaperAngle`, degrees, positive leans
    /// out: the kernel's `_taper`).
    pub fn leans(&self) -> f64 {
        let a = self.angle.abs();
        if self.outward { a } else { -a }
    }
}

/// What an extrude or a revolve sweeps (the protocol's `Profile`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Profile {
    /// A whole sketch: every closed region of it (its id alone).
    Sketch(ObjectId),
    /// Some of a sketch's regions, each by a point inside it in sketch
    /// coordinates (mm): an area its curves enclose, split wherever they
    /// meet or cross, so it can be bounded by parts of curves.
    Regions {
        sketch: ObjectId,
        regions: Vec<[f64; 2]>,
        /// Each region's curves, by place with `regions`: what it is found
        /// again by once its curves move and its point is no longer in it
        /// (`profile::regions_now`). Empty for a profile
        /// saved before, held by its points alone until its sketch changes
        /// (`profile::region_bounds`).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bounds: Vec<crate::profile::Bounds>,
    },
    /// A flat face of a body, its normal out of the material
    /// (`resolve::profile_shape`).
    Face { face: Pick },
    /// A loft's: one curve of a section (a model's edge, a sketch's curve, a
    /// 3D curve), the rows of one chain running together.
    Curve(crate::surface::Meeting),
    /// Curves picked: the Curves', any sketch's, a
    /// Projected Curve's or model edges, read as chains exactly as a loft's
    /// sections are (`curves_profile`), each chain a wire. Closed chains in
    /// one plane make faces (one inside another a hole); open ones, or ones
    /// in no plane, a surface. `along` is the way an extrude of them goes
    /// where it is not their plane's normal, which curves in no plane, or one
    /// straight line, have none of (a revolve's and a sweep's is none).
    Curves {
        rows: Vec<crate::surface::Meeting>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        along: Option<Pick>,
    },
}

impl Profile {
    /// How many picks of its tool's box it is: a sketch's regions one each.
    pub fn picks(&self) -> usize {
        match self {
            Profile::Regions { regions, .. } => regions.len(),
            Profile::Curves { rows, .. } => rows.len(),
            Profile::Sketch(_) | Profile::Face { .. } | Profile::Curve(_) => 1,
        }
    }

    /// Where the first pick of profile `k` is among those of `profiles`.
    pub fn place(profiles: &[Profile], k: usize) -> usize {
        profiles.iter().take(k).map(Profile::picks).sum()
    }

    /// The sketch it is of, when it is a sketch's.
    pub fn sketch(&self) -> Option<ObjectId> {
        self.sketches().first().copied()
    }

    /// Every sketch it is of: a sketch's, or those of the curves picked.
    pub fn sketches(&self) -> Vec<ObjectId> {
        let of = |m: &crate::surface::Meeting| match &m.curve {
            Pick::Curve { sketch, .. } => Some(*sketch),
            _ => None,
        };
        match self {
            Profile::Sketch(s) | Profile::Regions { sketch: s, .. } => vec![*s],
            Profile::Face { .. } => vec![],
            Profile::Curve(m) => of(m).into_iter().collect(),
            Profile::Curves { rows, .. } => {
                let mut v: Vec<ObjectId> = vec![];
                for s in rows.iter().filter_map(of) {
                    if !v.contains(&s) {
                        v.push(s);
                    }
                }
                v
            }
        }
    }

    /// A face reads the bodies before the feature: what has one is a join; a
    /// model's edge too.
    pub fn reads_bodies(&self) -> bool {
        match self {
            Profile::Face { .. } => true,
            Profile::Curve(m) => matches!(m.curve, Pick::Element { .. }),
            Profile::Curves { rows, along } => {
                rows.iter().any(|m| matches!(m.curve, Pick::Element { .. }))
                    || matches!(along, Some(Pick::Element { .. }))
            }
            _ => false,
        }
    }

    /// The object a curve's pick reads besides the bodies (a 3D curve's).
    pub fn links_curve(&self) -> Option<ObjectId> {
        self.curve_links().first().copied()
    }

    /// Every object its curves' picks read besides the bodies and their
    /// sketches (a 3D curve's), and its direction's (a datum's).
    pub fn curve_links(&self) -> Vec<ObjectId> {
        match self {
            Profile::Curve(m) => m.curve.links().into_iter().collect(),
            Profile::Curves { rows, along } => {
                let mut v: Vec<ObjectId> = vec![];
                for l in rows
                    .iter()
                    .filter_map(|m| m.curve.links())
                    .chain(along.as_ref().and_then(Pick::links))
                {
                    if !v.contains(&l) {
                        v.push(l);
                    }
                }
                v
            }
            _ => vec![],
        }
    }
}

impl From<ObjectId> for Profile {
    fn from(sketch: ObjectId) -> Profile {
        Profile::Sketch(sketch)
    }
}

/// An extrude: a sketch's closed regions (or some of them, or a body's flat
/// face) swept along its normal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Extrude {
    /// What it sweeps.
    pub profile: Profile,
    /// What it builds on when it is a join (it merges into or cuts what it
    /// meets: `Feature::is_join`): the features whose bodies make the whole
    /// part at its place (`join_bases`). Empty: a body of its own, built on
    /// nothing but its sketch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<ObjectId>,
    #[serde(default)]
    pub operation: Operation,
    pub end: End,
    /// Direction 2: the other way from the profile.
    #[serde(default)]
    pub second: Option<End>,
    #[serde(default)]
    pub thin: Option<Thin>,
    /// Merge result: an added solid merges into the solid
    /// bodies it touches; off, it is a body of its own.
    #[serde(default = "yes")]
    pub merge: bool,
    /// Direction 1's draft (a mid-plane extrude's, both halves).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Taper>,
    /// Direction 2's draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_draft: Option<Taper>,
    /// A surface (Surface-Extrude, the kernel's
    /// `_surface_extrude`): the profile's curves swept as they are, open
    /// ones too (a whole sketch, or a face's edges), into a surface body of
    /// its own; never thin, never added to or cut from a body.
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
    /// Flip side to cut: a solid
    /// cut takes away what is outside its profile, over the same depth and
    /// ends, not what is inside it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    /// The way it goes when not square to its profile (the panel's
    /// direction, "Normal to profile" when none): a straight
    /// edge or sketch line, an axis, a round face's or edge's axis, a plane's
    /// or a flat face's normal (`resolve::direction_of`). Its lengths are
    /// measured along it. A profile of loose curves keeps its own in
    /// `Profile::Curves::along`, this none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Pick>,
    /// Where it starts: its profile's plane unless said.
    #[serde(default, skip_serializing_if = "Start::is_sketch")]
    pub start: Start,
}

impl Extrude {
    /// A blind extrude of `profile` by `length`, adding.
    pub fn blind(profile: impl Into<Profile>, length: f64) -> Extrude {
        Extrude {
            apart: vec![],
            only: vec![],
            profile: profile.into(),
            bases: vec![],
            operation: Operation::Auto,
            end: End::Blind { length },
            second: None,
            thin: None,
            merge: true,
            draft: None,
            second_draft: None,
            surface: false,
            flip: false,
            direction: None,
            start: Start::Sketch,
        }
    }

    /// The bodies its build is limited to.
    fn limit(&self) -> &[ObjectId] {
        let apart = self.surface || !self.merge && self.operation == Operation::Add;
        crate::bodies::limit(&self.only, apart)
    }

    /// Whether an end reads the part (through all and the ends that stop
    /// at something), or its profile is a body's face: it is a join then,
    /// whatever it does with its solid.
    pub fn needs_part(&self) -> bool {
        // a direction or a start on a body's edge or face reads it too
        let on_body = |p: Option<&Pick>| matches!(p, Some(Pick::Element { .. }));
        self.profile.reads_bodies()
            || on_body(self.direction.as_ref())
            || on_body(self.start.pick())
            || std::iter::once(&self.end)
                .chain(self.second.as_ref())
                .any(|e| !matches!(e, End::Blind { .. } | End::MidPlane { .. }))
    }

    /// What it is built from: its sketch, the feature before it, and any
    /// sketch an end stops at (bodies it ends at are among its base's).
    pub fn links(&self) -> Vec<ObjectId> {
        let mut v: Vec<ObjectId> = self
            .profile
            .sketches()
            .into_iter()
            .chain(self.profile.curve_links())
            .chain(self.bases.iter().copied())
            .collect();
        let picks = std::iter::once(&self.end)
            .chain(self.second.as_ref())
            .filter_map(End::pick)
            .chain(self.direction.as_ref())
            .chain(self.start.pick());
        for p in picks {
            if let Some(l) = p.links()
                && !v.contains(&l)
            {
                v.push(l);
            }
        }
        v
    }
}

/// How far ends that stop at something reach past it, at least (mm): the
/// piece kept ends there, so a piece within half of it of the far end ran
/// on past it (the kernel's `MARGIN`).
const MARGIN: f64 = 1.0;

fn scaled(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn plus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let n = dot(v, v).sqrt();
    if n > 1e-12 { scaled(v, 1.0 / n) } else { v }
}

/// Points along the profile's curves: its vertices and points along each
/// curve that bends (the kernel's `profile_points`).
fn profile_points(wires: &NamedShape) -> Vec<[f64; 3]> {
    let mut out = wires.topology.vertices.clone();
    for (i, e) in wires.topology.edges.iter().enumerate() {
        if e.curve == 0 || e.degenerated {
            continue;
        }
        if let Ok(p) = wires.shape.edge_points(i as u32 + 1, 16) {
            out.extend(p);
        }
    }
    out
}

/// What an end's surface is, now: a plane (point, normal), a curved face
/// (carried on when it is split by), a body (`resolve::cutter_of`), or a
/// body's faces offset (taken as they are), with its box.
enum Surface {
    Plane([f64; 3], [f64; 3]),
    Face(Shape, ([f64; 3], [f64; 3])),
    Body(NamedShape),
    Faces(Shape, ([f64; 3], [f64; 3])),
}

fn surface_of(face: &Pick, cx: &Cx<'_>, input: &str) -> Result<Surface, BuildError> {
    match one(input, cutter_of(cx, face))? {
        Cutter::Plane(p) => Ok(Surface::Plane(p.origin, p.normal)),
        Cutter::Face(f, b) => Ok(Surface::Face(f, b)),
        Cutter::Body(s) => Ok(Surface::Body(s)),
        Cutter::Sketch(..) => Err(BuildError::new(
            words::NOT_BUILT,
            words::AN_END_AT_A_SKETCH_IS,
        )),
    }
}

/// Ready to build: what the extrude reads and decides before OCCT sweeps.
struct Setup {
    /// The profile's plane and curves where it starts (`started`).
    plane: Plane,
    wires: NamedShape,
    /// The profile's faces (a thin wall's band), named.
    faces: NamedShape,
    /// A point well inside the profile (found when an end or the choice
    /// between adding and cutting needs one).
    start: std::cell::OnceCell<[f64; 3]>,
    origin: [f64; 3],
    /// Direction 1's way (unit).
    d: [f64; 3],
    operation: Operation,
}

/// The way an extrude goes, unsigned (its way along it the end's sign):
/// its profile's normal, or the direction picked, turned to the normal's
/// side. A direction in the profile's plane sweeps nothing,
/// and is refused under its input.
fn way_of(x: &Extrude, plane: &Plane, cx: &Cx<'_>) -> Result<[f64; 3], BuildError> {
    let n = unit(plane.normal);
    let Some(pick) = &x.direction else {
        return Ok(n);
    };
    let d = unit(one("direction", crate::resolve::direction_of(cx, pick))?);
    let along = dot(d, n);
    if along.abs() < 1e-6 {
        return Err(crate::resolve::refusals(&[(
            "direction",
            0,
            crate::resolve::refusal(pick, words::THAT_WAY_LIES_IN_THE_PROFILES),
        )]));
    }
    Ok(if along < 0.0 { scaled(d, -1.0) } else { d })
}

/// The profile where the extrude starts: as it lies, or
/// carried along `way` to its plane offset or to the plane picked, which
/// must be parallel to it; its plane carried with it. Nothing is named
/// anew where it starts on its own plane, so an extrude saved before
/// builds the same elements.
fn started(
    feature: u64,
    x: &Extrude,
    plane: &Plane,
    wires: &NamedShape,
    way: [f64; 3],
    cx: &Cx<'_>,
) -> Result<(Plane, NamedShape), BuildError> {
    let n = unit(plane.normal);
    // how far along `way` the plane through `at`, facing `facing`, is
    let to_plane =
        |at: [f64; 3], facing: [f64; 3]| dot(minus(at, plane.origin), facing) / dot(way, facing);
    let shift = match &x.start {
        Start::Sketch => return Ok((*plane, wires.clone())),
        Start::Offset { distance } => {
            if !distance.is_finite() {
                return Err(BuildError::new(
                    words::NO_OFFSET,
                    words::ITS_STARTS_OFFSET_IS_NOT_A,
                ));
            }
            to_plane(plus(plane.origin, scaled(n, *distance)), n)
        }
        Start::Plane { plane: pick } => {
            let at = one("start_plane", crate::resolve::plane_of(cx, pick))?;
            let facing = unit(at.normal);
            let c = [
                facing[1] * n[2] - facing[2] * n[1],
                facing[2] * n[0] - facing[0] * n[2],
                facing[0] * n[1] - facing[1] * n[0],
            ];
            if dot(c, c).sqrt() > 1e-6 {
                return Err(crate::resolve::refusals(&[(
                    "start_plane",
                    0,
                    crate::resolve::refusal(pick, words::THAT_PLANE_IS_NOT_PARALLEL_TO),
                )]));
            }
            to_plane(at.origin, facing)
        }
    };
    if shift.abs() < 1e-9 {
        return Ok((*plane, wires.clone()));
    }
    let by = scaled(way, shift);
    let moved = transform(&wires.shape, translation(by), false).map_err(|e| {
        occt_failure(
            e,
            words::DOES_NOT_BUILD,
            words::THE_PROFILE_COULD_NOT_BE_MOVED,
        )
    })?;
    let wires = name(feature, "extrude.start", &[wires], moved).map_err(naming_failure)?;
    let mut plane = *plane;
    plane.origin = plus(plane.origin, by);
    Ok((plane, wires))
}

fn setup(
    feature: u64,
    x: &Extrude,
    plane: &Plane,
    wires: &NamedShape,
    before: &Bodies,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<Setup, BuildError> {
    if let (Some(_), End::MidPlane { .. }) = (&x.second, &x.end) {
        return Err(BuildError::new(
            words::BOTH_WAYS_ALREADY,
            words::MID_PLANE_GOES_BOTH_WAYS_IT,
        ));
    }
    if let Some(End::MidPlane { .. }) = &x.second {
        return Err(BuildError::new(
            words::BOTH_WAYS_ALREADY,
            words::DIRECTION_2_CANNOT_END_MID_PLANE,
        ));
    }
    if x.surface && x.thin.is_some() {
        return Err(BuildError::new(
            words::NO_WALL,
            words::A_SURFACE_HAS_NO_WALL_TO,
        ));
    }
    // the way it goes and where it starts, before anything
    // reads where its profile is
    let way = way_of(x, plane, cx)?;
    let (plane, wires) = started(feature, x, plane, wires, way, cx)?;
    let (plane, wires) = (&plane, &wires);
    let faces = match (x.surface, x.thin) {
        // a surface sweeps the profile's curves as they are, a copy of its
        // own (OCCT's prism writes into what it sweeps)
        (true, _) => crate::profile::private_copy(wires).unwrap_or_else(|| wires.clone()),
        (false, None) => faces_of(feature, plane, wires, cancel)?,
        (false, Some(thin)) => {
            // a closed profile's faces grown; an open one's curves widened
            let faces = faces_of(feature, plane, wires, cancel).ok();
            thin_band(feature, wires, faces.as_ref(), plane, thin, cancel)?
        }
    };
    let start = std::cell::OnceCell::new();
    if x.surface {
        // where a surface's ends are measured from: the middle of its
        // curves (the kernel's `_surface_extrude`: the sketch shape's box
        // centre, a face's centre of mass)
        let (lo, hi) = crate::bodies::box_of(wires);
        let _ = start.set([
            0.5 * (lo[0] + hi[0]),
            0.5 * (lo[1] + hi[1]),
            0.5 * (lo[2] + hi[2]),
        ]);
    }
    let signed = x.end.signed();
    let d = scaled(way, if signed < 0.0 { -1.0 } else { 1.0 });
    let solids = before.solids().count() > 0;
    let operation = match x.operation {
        _ if x.surface => Operation::Add,
        Operation::Auto if !solids => Operation::Add,
        Operation::Auto => {
            let at = *start.get_or_init(|| {
                inside_points(&faces)
                    .first()
                    .copied()
                    .unwrap_or(plane.origin)
            });
            let step = plus(at, scaled(d, 0.01));
            if inside_any(before, step) {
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
    Ok(Setup {
        plane: *plane,
        wires: wires.clone(),
        faces,
        start,
        origin: plane.origin,
        d,
        operation,
    })
}

/// What an extrude decides before it sweeps: whether it adds or cuts (an
/// `Auto` one probes just past its profile) and its way.
pub fn decide(
    feature: u64,
    x: &Extrude,
    plane: &Plane,
    wires: &NamedShape,
    before: &Bodies,
    cx: &Cx<'_>,
) -> Result<Operation, BuildError> {
    let _ = ObjectId(feature);
    let reached = before.reached(x.limit())?;
    Ok(setup(feature, x, plane, wires, &reached, cx, &Cancel::new())?.operation)
}

/// How long the extrusion is the way `d` goes for `end` (the kernel's
/// `_length` and `extrudeends.reach`).
fn length(
    end: &End,
    d: [f64; 3],
    start: [f64; 3],
    wires: &NamedShape,
    cx: &Cx<'_>,
    cut: bool,
    second: bool,
) -> Result<f64, BuildError> {
    let l = length_to(end, d, start, wires, cx, cut, second)?;
    // whatever the end, a length that is no number makes a prism of NaN
    // geometry that OCCT returns, and the cut back to the end never
    // returns
    if !l.is_finite() {
        let where_: cad_words::Text = if second {
            words::FOR_DIRECTION_2.into()
        } else {
            cad_words::Text::default()
        };
        return Err(BuildError::new(
            words::NO_LENGTH,
            words::where_it_ends_where_is_not(where_.clone()),
        ));
    }
    Ok(l)
}

fn length_to(
    end: &End,
    d: [f64; 3],
    start: [f64; 3],
    wires: &NamedShape,
    cx: &Cx<'_>,
    cut: bool,
    second: bool,
) -> Result<f64, BuildError> {
    let before = cx.bodies;
    let where_: cad_words::Text = if second {
        words::FOR_DIRECTION_2.into()
    } else {
        cad_words::Text::default()
    };
    let input = if second { "second end" } else { "end" };
    let far = match end {
        End::Blind { length } | End::MidPlane { length } => {
            let l = length.abs();
            if !l.is_finite() || l < 1e-6 {
                return Err(BuildError::new(
                    words::NO_LENGTH,
                    words::type_how_far_it_extrudes_where(where_.clone()),
                ));
            }
            return Ok(l);
        }
        End::ThroughAll { .. } => {
            return Ok(if cut {
                cut_reach(before, start, d) + 1.0
            } else {
                through_length(before, start, d)
            });
        }
        End::UpToVertex { vertex, .. } => {
            let point = one(input, point_of(cx, vertex))?;
            let l = dot(minus(point, start), d);
            if l <= 1e-6 {
                let how = if l.abs() <= 1e-6 {
                    words::LEVEL_WITH
                } else {
                    words::BEHIND
                };
                return Err(BuildError::new(
                    words::BEHIND_THE_PROFILE,
                    words::that_point_is_how_the_profile(how, where_.clone()),
                ));
            }
            return Ok(l);
        }
        End::UpToNext { .. } => {
            let far = before
                .solids()
                .map(|b| box_reach(box_of(&b.shape), start, d))
                .fold(0.0f64, f64::max);
            if far <= 1e-6 {
                return Err(BuildError::new(
                    words::NOTHING_IN_ITS_WAY,
                    words::nothing_in_its_way_where_up(where_.clone()),
                ));
            }
            far
        }
        End::UpToBody { body, .. } => {
            let id = one(input, bodies_of(cx, body))?;
            let b = before.get(id).expect("found by bodies_of");
            let far = box_reach(box_of(&b.shape), start, d);
            if far <= 1e-6 {
                return Err(BuildError::new(
                    words::BEHIND_THE_PROFILE,
                    words::the_body_is_behind_the_profile(where_.clone()),
                ));
            }
            far
        }
        End::UpToSurface { face, .. } | End::OffsetFromSurface { face, .. } => {
            let surface = surface_of(face, cx, input)?;
            let surface = offset_surface(end, surface, start)?;
            let far = match surface {
                Surface::Plane(point, normal) => {
                    let along = dot(d, normal);
                    if along.abs() < 1e-9 {
                        return Err(BuildError::new(
                            words::NEVER_ENDS,
                            words::that_face_runs_along_the_extrude(where_.clone()),
                        ));
                    }
                    let pts = profile_points(wires);
                    let pts = if pts.is_empty() { vec![start] } else { pts };
                    pts.iter()
                        .map(|p| dot(minus(point, *p), normal) / along)
                        .fold(f64::NEG_INFINITY, f64::max)
                }
                Surface::Face(_, b) | Surface::Faces(_, b) => box_reach(b, start, d),
                Surface::Body(s) => box_reach(box_of(&s), start, d),
            };
            if far <= 1e-6 {
                return Err(BuildError::new(
                    words::BEHIND_THE_PROFILE,
                    words::that_face_is_behind_the_profile(where_.clone()),
                ));
            }
            far
        }
    };
    Ok(far + MARGIN + 0.01 * far.abs())
}

/// Offset From Surface's surface: the plane moved `offset` toward the
/// profile (away from it when `past`); a curved face offset along its own
/// normal toward the profile, from where the face is nearest it (the
/// kernel's `_offset_surface`: a curved face may turn its back to it
/// elsewhere), then carried on past its edges as an end at a curved face
/// is (`trim_tools`).
///
/// Not carried: the kernel ends at the offset face as it is, not carried on
/// (its offset is a compound, which `extrudeends.tools` takes whole), so a
/// profile wider than the face is refused as not closed off where the same
/// face un-offset ends it.
fn offset_surface(end: &End, s: Surface, towards: [f64; 3]) -> Result<Surface, BuildError> {
    let End::OffsetFromSurface { offset, past, .. } = end else {
        return Ok(s);
    };
    let off = if *past { -offset.abs() } else { offset.abs() };
    match s {
        Surface::Plane(point, normal) => {
            let side = if dot(minus(towards, point), normal) >= 0.0 {
                1.0
            } else {
                -1.0
            };
            Ok(Surface::Plane(
                plus(point, scaled(normal, side * off)),
                normal,
            ))
        }
        Surface::Face(face, _) => {
            let made = offset_toward(&face, off, towards)?;
            let m = made.mass_properties().map_err(|e| {
                occt_failure(e, words::DOES_NOT_BUILD, words::THAT_FACE_CANNOT_BE_OFFSET)
            })?;
            Ok(Surface::Face(made, (m.low, m.high)))
        }
        // a whole body: each of its faces offset along its own normal
        // toward the profile, all of them taken as they are (the kernel's
        // `_offset_surface` of a shape, a compound of every face's offset
        Surface::Body(body) => {
            let mut moved = vec![];
            for i in 1..=body.faces.len() as u32 {
                let face = body.shape.sub_shape(cad_occt::Kind::Face, i).map_err(|e| {
                    occt_failure(e, words::DOES_NOT_BUILD, words::THAT_BODY_CANNOT_BE_OFFSET)
                })?;
                moved.push(offset_toward(&face, off, towards)?);
            }
            let all = Shape::compound(moved.iter()).map_err(|e| {
                occt_failure(e, words::DOES_NOT_BUILD, words::THAT_BODY_CANNOT_BE_OFFSET)
            })?;
            let m = all.mass_properties().map_err(|e| {
                occt_failure(e, words::DOES_NOT_BUILD, words::THAT_BODY_CANNOT_BE_OFFSET)
            })?;
            Ok(Surface::Faces(all, (m.low, m.high)))
        }
        faces @ Surface::Faces(..) => Ok(faces),
    }
}

/// `face` offset `off` along its normal toward `towards` (away from it
/// when negative), from where it is nearest it (a curved face may turn
/// its back to it elsewhere): the kernel's `_offset_surface` of a face.
fn offset_toward(face: &Shape, off: f64, towards: [f64; 3]) -> Result<Shape, BuildError> {
    let (at, n) = cad_occt::solids::face_near(face, towards)
        .map_err(|e| occt_failure(e, words::DOES_NOT_BUILD, words::THAT_FACE_CANNOT_BE_OFFSET))?;
    let side = if dot(minus(towards, at), n) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let made = cad_occt::solids::offset_face(face, side * off).map_err(|e| {
        occt_failure(
            e,
            words::DOES_NOT_BUILD,
            words::THAT_FACE_CANNOT_BE_OFFSET_SO,
        )
    })?;
    if made.shape.count(cad_occt::Kind::Face) == 0 {
        return Err(BuildError::new(
            words::DOES_NOT_BUILD,
            words::THAT_FACE_CANNOT_BE_OFFSET_SO,
        ));
    }
    Ok(made.shape)
}

/// What an end that stops at something cuts the extrusion back by: bodies
/// as they are named, a plane or a carried-on face named as roots of
/// `seed` (lasting: the feature's and the end's), made by `feature`.
#[allow(clippy::too_many_arguments)]
fn trim_tools(
    end: &End,
    around: ([f64; 3], [f64; 3]),
    start: [f64; 3],
    way: [f64; 3],
    cx: &Cx<'_>,
    feature: u64,
    seed: u64,
    input: &str,
) -> Result<Vec<NamedShape>, BuildError> {
    let before = cx.bodies;
    let diag = dot(minus(around.1, around.0), minus(around.1, around.0)).sqrt();
    let centre = scaled(plus(around.0, around.1), 0.5);
    let plane = |point: [f64; 3], normal: [f64; 3]| -> Result<Shape, BuildError> {
        let reach = diag + dot(minus(centre, point), minus(centre, point)).sqrt() + 10.0;
        let on = minus(centre, scaled(normal, dot(minus(centre, point), normal)));
        Shape::plane_face(on, normal, reach)
            .map_err(|e| occt_failure(e, words::DOES_NOT_BUILD, words::WHAT_IT_ENDS_AT_COULD_NOT))
    };
    match end {
        End::UpToNext { .. } => Ok(before
            .solids()
            .filter(|b| {
                let bb = box_of(&b.shape);
                (0..3).all(|k| bb.0[k] <= around.1[k] && around.0[k] <= bb.1[k])
            })
            .map(|b| b.shape.clone())
            .collect()),
        End::UpToBody { body, .. } => {
            let id = one(input, bodies_of(cx, body))?;
            Ok(vec![
                before.get(id).expect("found by bodies_of").shape.clone(),
            ])
        }
        End::UpToSurface { face, .. } | End::OffsetFromSurface { face, .. } => {
            let s = offset_surface(end, surface_of(face, cx, input)?, start)?;
            if let Surface::Body(b) = s {
                return Ok(vec![b]);
            }
            let shape = match s {
                Surface::Plane(p, n) => plane(p, n)?,
                Surface::Face(f, b) => {
                    let fc = scaled(plus(b.0, b.1), 0.5);
                    let reach = diag + dot(minus(centre, fc), minus(centre, fc)).sqrt() + 10.0;
                    f.face_extended(1, reach, start, way).map_err(|e| {
                        occt_failure(e, words::DOES_NOT_BUILD, words::WHAT_IT_ENDS_AT_COULD_NOT)
                    })?
                }
                Surface::Faces(f, _) => f,
                Surface::Body(_) => unreachable!("taken above"),
            };
            Ok(vec![
                NamedShape::roots(seed, shape)
                    .map_err(naming_failure)?
                    .owned_by(feature),
            ])
        }
        _ => Ok(vec![]),
    }
}

/// How far along `d` from `point` a shape reaches at its vertices and
/// along its curves (the kernel's `farthest`: a piece's box is no measure).
fn farthest(s: &NamedShape, point: [f64; 3], d: [f64; 3]) -> f64 {
    profile_points(s)
        .into_iter()
        .map(|p| dot(minus(p, point), d))
        .fold(f64::NEG_INFINITY, f64::max)
}

fn escapes(end: &End, second: bool) -> cad_words::Text {
    let where_: cad_words::Text = if second {
        words::FOR_DIRECTION_2.into()
    } else {
        cad_words::Text::default()
    };
    match end {
        End::UpToNext { .. } => words::nothing_in_its_way_where_up(where_.clone()),
        End::UpToBody { .. } => words::the_body_does_not_close_off(where_.clone()),
        _ => words::the_face_does_not_close_off(where_.clone()),
    }
}

/// The profile's outside (Flip side to cut): a square on its
/// plane reaching past every body it may cut, with the profile's faces
/// taken out of it.
fn outside_of(
    feature: u64,
    faces: &NamedShape,
    plane: &Plane,
    bodies: &Bodies,
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let (mut lo, mut hi) = box_of(faces);
    for b in bodies.solids() {
        let (blo, bhi) = box_of(&b.shape);
        for k in 0..3 {
            lo[k] = lo[k].min(blo[k]);
            hi[k] = hi[k].max(bhi[k]);
        }
    }
    let centre = scaled(plus(lo, hi), 0.5);
    let normal = unit(plane.normal);
    let on = minus(
        centre,
        scaled(normal, dot(minus(centre, plane.origin), normal)),
    );
    let diag = dot(minus(hi, lo), minus(hi, lo)).sqrt();
    let square = Shape::plane_face(on, normal, diag + 10.0).map_err(|e| {
        occt_failure(
            e,
            words::DOES_NOT_BUILD,
            words::THE_PROFILE_CANNOT_BE_FLIPPED,
        )
    })?;
    let seed = cad_topo::IdHasher::new("extrude.flip")
        .number(feature)
        .finish()
        .0 as u64;
    let square = NamedShape::roots(seed, square)
        .map_err(naming_failure)?
        .owned_by(feature);
    let outside = crate::bodies::boolean_unchecked(
        feature,
        cad_occt::Boolean::Cut,
        "extrude.flip",
        words::THE_PROFILE_CANNOT_BE_FLIPPED,
        &[&square],
        &[faces],
        cancel,
    )?;
    if outside.faces.is_empty() {
        return Err(BuildError::new(
            words::DOES_NOT_BUILD,
            words::THE_PROFILE_COVERS_EVERYTHING_IT_COULD,
        ));
    }
    Ok(outside)
}

/// Builds an extrude as feature `feature` on the bodies `before`: its
/// profile's faces (or thin band), the prism, cut back where an end stops
/// at something, then added to or cut from the bodies. The bodies after
/// it, what it swept (its tool), and what its references found.
pub fn extrude(
    feature: u64,
    x: &Extrude,
    plane: &Plane,
    wires: &NamedShape,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, NamedShape, crate::Resolved), BuildError> {
    let before = cx.bodies;
    let only = x.limit();
    let mut s = setup(feature, x, plane, wires, &before.reached(only)?, cx, cancel)?;
    // where it starts: the profile and its plane there
    let (plane, wires) = (&s.plane.clone(), &s.wires.clone());
    let cut = s.operation == Operation::Cut;
    let needs_start = |e: &End| !matches!(e, End::Blind { .. } | End::MidPlane { .. });
    let start = if needs_start(&x.end) || x.second.as_ref().is_some_and(needs_start) {
        *s.start
            .get_or_init(|| inside_points(&s.faces).first().copied().unwrap_or(s.origin))
    } else {
        s.origin
    };
    let mut fwd = length(&x.end, s.d, start, wires, cx, cut, false)?;
    let mut rev = match &x.second {
        Some(e) => length(e, scaled(s.d, -1.0), start, wires, cx, cut, true)?,
        None => 0.0,
    };
    let verdicts = cx.take_verdicts();
    if let End::MidPlane { .. } = x.end {
        // FreeCAD's Symmetric: half each way
        rev = fwd * 0.5;
        fwd *= 0.5;
    }
    if (fwd + rev).abs() < 1e-7 {
        return Err(BuildError::new(
            words::NO_LENGTH,
            words::TOTAL_LENGTH_OF_EXTRUSION_IS_ZERO,
        ));
    }
    // each direction's taper (FreeCAD's TaperAngle and TaperAngleRev: a
    // mid-plane extrude's both halves alike), degrees, positive out
    let taper_fwd = x.draft.map_or(0.0, |t| t.leans());
    let taper_rev = match (&x.end, &x.second) {
        (End::MidPlane { .. }, _) => taper_fwd,
        (_, Some(_)) => x.second_draft.map_or(0.0, |t| t.leans()),
        _ => 0.0,
    };
    for t in [taper_fwd, taper_rev] {
        if !t.is_finite() {
            return Err(BuildError::new(
                words::NO_ANGLE,
                words::ITS_DRAFT_IS_NOT_A_NUMBER,
            ));
        }
        if t.abs() >= 89.0 {
            return Err(BuildError::new(
                words::TOO_STEEP,
                words::A_DRAFT_LEANS_LESS_THAN_89,
            ));
        }
    }
    let drafted = taper_fwd.to_radians().abs() >= 1e-12 || taper_rev.to_radians().abs() >= 1e-12;
    // Flip side to cut: what is outside the profile is
    // swept instead, over the bodies it may cut, as far and to the same
    // ends; where it ends was found from inside the profile, as unflipped
    if x.flip && cut && !x.surface && x.thin.is_none() {
        s.faces = outside_of(feature, &s.faces, plane, &before.reached(only)?, cancel)?;
    }
    let mut tool = if drafted && x.surface {
        // a surface's curves drafted as the kernel's Part::Extrusion with
        // Solid off drafts them (makeElementDraft of each wire, its loft
        // not solid); what does not draft makes no surface, the kernel's
        // card (`_surface_extrude`), FreeCAD's words behind Details. A
        // face's edges, loose as they were picked, are joined as they meet
        // first: FreeCAD's binder copies each apart and refuses them
        let curves = if matches!(x.profile, Profile::Face { .. }) {
            let joined = cad_occt::sweeps::wires(&s.faces.shape).map_err(|e| {
                occt_failure(
                    e,
                    words::DOES_NOT_BUILD,
                    words::THE_PROFILE_MAKES_NO_SURFACE,
                )
            })?;
            name(feature, "extrude.wires", &[&s.faces], joined).map_err(naming_failure)?
        } else {
            s.faces.clone()
        };
        let made = cad_occt::solids::draft_sheet(
            &curves.shape,
            cad_occt::solids::Draft {
                direction: s.d,
                forward: fwd,
                back: rev,
                angle_forward: taper_fwd.to_radians(),
                angle_back: taper_rev.to_radians(),
                inner_inverted: false,
            },
            cancel,
        )
        .map_err(|e| {
            occt_failure(
                e,
                words::DOES_NOT_BUILD,
                words::THE_PROFILE_MAKES_NO_SURFACE,
            )
        })?;
        name(feature, "extrude.draft", &[&curves], made).map_err(naming_failure)?
    } else if drafted {
        // FreeCAD's makeElementDraft: each face lofted through its offsets
        // back and forward (ruled), its holes the same leaning the other
        // way and cut from it
        let made = cad_occt::solids::draft_prism(
            &s.faces.shape,
            cad_occt::solids::Draft {
                direction: s.d,
                forward: fwd,
                back: rev,
                angle_forward: taper_fwd.to_radians(),
                angle_back: taper_rev.to_radians(),
                inner_inverted: true,
            },
            cancel,
        )
        .map_err(|e| {
            // a hole that leans out meets the outline leaning in, or
            // passes it
            let message = if e.to_string().contains("past its outline") {
                words::THE_DRAFT_MAKES_A_HOLE_AS
            } else {
                words::THE_DRAFT_DOES_NOT_FIT_THE
            };
            occt_failure(e, words::DOES_NOT_BUILD, message)
        })?;
        name(feature, "extrude.draft", &[&s.faces], made).map_err(naming_failure)?
    } else {
        // FreeCAD's extrudeShape: the profile shifted back by Direction
        // 2's length, then swept the whole length
        let source = if rev.abs() > 1e-7 {
            let moved =
                transform(&s.faces.shape, translation(scaled(s.d, -rev)), false).map_err(|e| {
                    occt_failure(
                        e,
                        words::DOES_NOT_BUILD,
                        words::THE_EXTRUDE_COULD_NOT_BE_BUILT,
                    )
                })?;
            name(feature, "extrude.shift", &[&s.faces], moved).map_err(naming_failure)?
        } else {
            s.faces.clone()
        };
        let swept = prism(&source.shape, scaled(s.d, fwd + rev), cancel).map_err(|e| {
            occt_failure(
                e,
                words::DOES_NOT_BUILD,
                words::THE_EXTRUDE_COULD_NOT_BE_BUILT,
            )
        })?;
        name(feature, "extrude.prism", &[&source], swept).map_err(naming_failure)?
    };
    if x.surface && tool.faces.is_empty() {
        return Err(BuildError::new(
            words::DOES_NOT_BUILD,
            words::THE_PROFILE_MAKES_NO_SURFACE,
        ));
    }
    if !x.surface && tool.shape.solids() == 0 {
        return Err(BuildError::new(
            words::DOES_NOT_BUILD,
            words::THE_PROFILE_DOES_NOT_MAKE_A,
        ));
    }

    // ends that stop at something: the extrusion cut back there
    let ends: Vec<(usize, &End)> = std::iter::once(&x.end)
        .chain(x.second.as_ref())
        .enumerate()
        .filter(|(_, e)| e.trims())
        .collect();
    if !ends.is_empty() {
        let around = box_of(&tool);
        let mut tools: Vec<NamedShape> = vec![];
        for (i, end) in &ends {
            let seed = cad_topo::IdHasher::new("extrude.end")
                .number(feature)
                .number(*i as u64)
                .finish()
                .0 as u64;
            let input = if *i == 0 { "end" } else { "second end" };
            let way = if *i == 0 { s.d } else { scaled(s.d, -1.0) };
            tools.extend(trim_tools(
                end, around, start, way, cx, feature, seed, input,
            )?);
            cx.take_verdicts();
        }
        if !tools.is_empty() {
            let both = rev > 1e-9;
            let mut keep = vec![];
            if x.surface {
                // a surface's pieces at its profile: those on its curves
                // (the kernel's `trimmed` keeps the faces within a
                // micrometre of them)
                keep.extend(
                    s.faces
                        .topology
                        .edges
                        .iter()
                        .filter(|e| !e.degenerated)
                        .map(|e| e.middle),
                );
            }
            for p in inside_points(&s.faces) {
                let step = 1e-3;
                keep.push(plus(p, scaled(s.d, step)));
                if both {
                    keep.push(minus(p, scaled(s.d, step)));
                }
            }
            if keep.is_empty() {
                return Err(BuildError::new(
                    words::NO_AREA,
                    words::THE_PROFILE_HAS_NO_AREA_TO,
                ));
            }
            let refs: Vec<&Shape> = tools.iter().map(|t| &t.shape).collect();
            let pieces = split_keep(&tool.shape, &refs, &keep, cancel).map_err(|e| {
                occt_failure(
                    e,
                    words::DOES_NOT_END,
                    words::NOTHING_IS_LEFT_BETWEEN_THE_PROFILE,
                )
            })?;
            let mut inputs: Vec<&NamedShape> = vec![&tool];
            inputs.extend(tools.iter());
            let trimmed = name(feature, "extrude.ends", &inputs, pieces).map_err(naming_failure)?;
            // a piece that runs on to the far end: what it ends at does
            // not close the profile off
            for (i, end) in &ends {
                let (way, full) = if *i == 0 {
                    (s.d, fwd)
                } else {
                    (scaled(s.d, -1.0), rev)
                };
                if farthest(&trimmed, start, way) >= full - MARGIN / 2.0 {
                    return Err(BuildError::new(words::DOES_NOT_END, escapes(end, *i == 1)));
                }
            }
            tool = trimmed;
        }
    }
    let tool = cx.tool(tool.faces_owned_by(feature));
    let bodies = crate::bodies::reaching(only, before, |reached| {
        if cut {
            cut_again(feature, &tool, reached, cx.again, cancel)
        } else {
            // a surface is a body of its own
            add_tool(
                feature,
                &tool,
                reached,
                cx.merge(x.merge && !x.surface),
                cancel,
            )
        }
    })?;
    Ok((bodies, tool, verdicts))
}
