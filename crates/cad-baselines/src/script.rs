//! The harness's scripts of features (`cases/*.json`), built by the app's
//! engine, on the document model and the feature library. A later
//! state of a script is applied as edits to the same objects (a sketch's
//! curves by their tags, a feature by its id), so naming follows them as
//! the engine's documents do; features are added, removed and reordered by
//! id; `reopen` saves the model and builds it again from nothing.

use cad_features::{
    Bodies, BodyMotion, Boundary, BoundaryFill, Built, Chamfer, CircularPattern, Combine,
    CombineOp, Contact, Cut, CutMode, DeleteBody, DeleteFace, DeleteFaceOption, Direction, Draft,
    End, ExtendSurface, Extrude, Feature, Fill, Fillet, Hole, HoleAt, HoleEnd, HoleFit, HoleKind,
    Knit, Library, LinearPattern, Loft, Meeting, Mirror, MirrorOf, MoveBodies, OffsetSurface,
    Operation, Pick, Plane, Profile, ProjectedCurve, Revolve, RevolveEnd, Shell, Sketch,
    SurfaceExtension, Sweep, Taper, Target, Thicken, ThickenResult, ThickenSide, Thin, ThinSide,
    World,
};
use cad_model::{Model, ObjectId, Results, rebuild};
use cad_protocol::sketch::{GeoId, Geometry, GeometryItem};
use cad_topo::{Kind, Reference};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaneSpec {
    pub origin: [f64; 3],
    pub x: [f64; 3],
    pub normal: [f64; 3],
}

impl PlaneSpec {
    pub fn plane(&self) -> Plane {
        let n = unit(self.normal);
        let x = unit(self.x);
        let y = [
            n[1] * x[2] - n[2] * x[1],
            n[2] * x[0] - n[0] * x[2],
            n[0] * x[1] - n[1] * x[0],
        ];
        Plane {
            origin: self.origin,
            x_axis: x,
            y_axis: y,
            normal: n,
        }
    }
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}

/// A sketch curve with its lasting tag.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CurveSpec {
    pub tag: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<[[f64; 2]; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circle: Option<([f64; 2], f64)>,
    /// centre, radius, from and to in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc: Option<([f64; 2], f64, f64, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<[f64; 2]>,
    /// A B-spline by its poles and degree, its knots clamped and even
    /// (a spline swept and crossed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bspline: Option<(Vec<[f64; 2]>, u32)>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub construction: bool,
}

impl CurveSpec {
    fn geometry(&self) -> Geometry {
        if let Some([a, b]) = self.line {
            return Geometry::Line { start: a, end: b };
        }
        if let Some((c, r)) = self.circle {
            return Geometry::Circle {
                center: c,
                radius: r,
            };
        }
        if let Some(at) = self.point {
            return Geometry::Point { at };
        }
        if let Some((poles, degree)) = &self.bspline {
            let spans = poles.len() as u32 - degree;
            let mut multiplicities = vec![1; spans as usize + 1];
            multiplicities[0] = degree + 1;
            *multiplicities.last_mut().expect("a knot") = degree + 1;
            return Geometry::BSpline {
                poles: poles.clone(),
                weights: vec![1.0; poles.len()],
                knots: (0..=spans).map(f64::from).collect(),
                multiplicities,
                degree: *degree,
                periodic: false,
            };
        }
        let (c, r, a0, a1) = self
            .arc
            .expect("a curve is a line, a circle, an arc or a point");
        Geometry::Arc {
            center: c,
            radius: r,
            start_angle: a0.to_radians(),
            end_angle: a1.to_radians(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EndSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blind: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mid: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub through: Option<bool>,
    /// A point on the face it ends at, found when the extrude is made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_to_face: Option<[f64; 3]>,
    /// A point on the face it ends `offset` short of (past it with
    /// `past`), found when the extrude is made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_from_face: Option<[f64; 3]>,
    /// A body (its name, or the id of the feature that made it) it ends
    /// `offset` short of, every face of it offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_from_body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub past: bool,
}

/// An extrude's draft: degrees, in as it goes unless `outward`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaperSpec {
    pub angle: f64,
    #[serde(default)]
    pub outward: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThinSpec {
    pub thickness: f64,
    #[serde(default)]
    pub side: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AxisSpec {
    pub point: [f64; 3],
    pub direction: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MirrorPlaneSpec {
    pub origin: [f64; 3],
    pub normal: [f64; 3],
}

fn add() -> String {
    "add".into()
}

fn yes() -> bool {
    true
}

fn blind() -> String {
    "blind".into()
}

fn translate() -> String {
    "translate".into()
}

fn one() -> u32 {
    1
}

fn whole_turn() -> f64 {
    360.0
}

/// One direction of a linear pattern: a fixed vector.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DirectionSpec {
    pub direction: [f64; 3],
    pub spacing: f64,
    pub count: u32,
    #[serde(default)]
    pub reversed: bool,
}

fn simple() -> String {
    "simple".into()
}

fn normal() -> String {
    "normal".into()
}

/// A loft's profile: a sketch (some of its regions), or a point on a flat
/// face found when the loft is made.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileRef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sketch: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<[f64; 3]>,
}

/// A loft's guide or a sweep's path curve: a whole sketch, one of its
/// curves by its tag, or a point on a body's edge found when the feature
/// is made.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CurveRef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sketch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<[f64; 3]>,
    /// A Projected Curve's edge, found at `edge` on it when made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projected: Option<String>,
    /// How a boundary's curve or a fill's edge is met: contact, tangent,
    /// curvature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<String>,
    /// A fill's point guide: a body's vertex found there when made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertex: Option<[f64; 3]>,
    /// A fill's point guide: a sketch's point by its tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<u64>,
}

/// One feature of a script.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Spec {
    Sketch {
        id: String,
        plane: PlaneSpec,
        curves: Vec<CurveSpec>,
    },
    Extrude {
        id: String,
        /// Its sketch (none: `face`).
        #[serde(default)]
        profile: String,
        /// Points inside some of its sketch's regions (sketch mm).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        regions: Vec<[f64; 2]>,
        /// A point on the flat face it sweeps instead, found when made.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<[f64; 3]>,
        #[serde(default = "add")]
        op: String,
        end: EndSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        second: Option<EndSpec>,
        #[serde(default)]
        reversed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thin: Option<ThinSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        draft: Option<TaperSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        second_draft: Option<TaperSpec>,
        /// The profile's curves (a whole sketch, a face's edges) swept
        /// into a surface body of its own.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        surface: bool,
    },
    Fillet {
        id: String,
        edges: Vec<[f64; 3]>,
        radius: f64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        radii: Vec<[f64; 2]>,
    },
    Chamfer {
        id: String,
        edges: Vec<[f64; 3]>,
        size: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        second: Option<f64>,
        /// The bevel's angle to the edge's first face, degrees (`size`
        /// along that face).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        angle: Option<f64>,
    },
    Revolve {
        id: String,
        #[serde(default)]
        profile: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        regions: Vec<[f64; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<[f64; 3]>,
        #[serde(default = "add")]
        op: String,
        axis: AxisSpec,
        angle: f64,
        #[serde(default = "blind")]
        end: String,
        #[serde(default)]
        second: f64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        surface: bool,
    },
    /// Through profiles in order.
    Loft {
        id: String,
        profiles: Vec<ProfileRef>,
        #[serde(default = "add")]
        op: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        surface: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        ruled: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        closed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thin: Option<ThinSpec>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        guides: Vec<CurveRef>,
    },
    /// A profile along a path.
    Sweep {
        id: String,
        #[serde(default)]
        profile: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        regions: Vec<[f64; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<[f64; 3]>,
        path: Vec<CurveRef>,
        #[serde(default = "add")]
        op: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        frenet: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thin: Option<ThinSpec>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        surface: bool,
    },
    Mirror {
        id: String,
        plane: MirrorPlaneSpec,
        #[serde(default = "yes")]
        merge: bool,
        /// "features": the features' tools mirrored (else every body).
        #[serde(default)]
        of: Option<String>,
        #[serde(default)]
        features: Vec<String>,
    },
    Combine {
        id: String,
        op: String,
        main: String,
        bodies: Vec<String>,
    },
    /// Holes at a sketch's points and circles' centres, or at `points`
    /// (model mm) on the flat face at `face`; a depth, or through all.
    Hole {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sketch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        points: Vec<[f64; 3]>,
        #[serde(default = "simple")]
        hole: String,
        size: String,
        #[serde(default = "normal")]
        fit: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        depth: Option<f64>,
    },
    /// Copies of features (what they added or cut) or of bodies along
    /// one or two directions (fixed vectors).
    LinearPattern {
        id: String,
        of: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        features: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bodies: Vec<String>,
        first: DirectionSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        second: Option<DirectionSpec>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skip: Vec<[u32; 2]>,
    },
    /// Copies round a fixed axis.
    CircularPattern {
        id: String,
        of: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        features: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bodies: Vec<String>,
        axis: AxisSpec,
        count: u32,
        #[serde(default = "whole_turn")]
        angle: f64,
        #[serde(default = "yes")]
        equal: bool,
        #[serde(default)]
        reversed: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skip: Vec<u32>,
    },
    /// Bodies taken out, by the ids of the features that made them.
    DeleteBody { id: String, bodies: Vec<String> },
    /// Bodies moved or copied: by `translate`, a `distance` along a
    /// vector, `from` one point `to` another, or an `angle` about `axis`
    /// (else the part's `about` axis through `centre`).
    MoveBodies {
        id: String,
        bodies: Vec<String>,
        #[serde(default = "translate")]
        how: String,
        #[serde(default)]
        translate: [f64; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        along: Option<[f64; 3]>,
        #[serde(default)]
        distance: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        axis: Option<AxisSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        centre: Option<[f64; 3]>,
        #[serde(default)]
        angle: f64,
        #[serde(default)]
        copy: bool,
        #[serde(default = "one")]
        count: u32,
    },
    /// Points on the faces it opens.
    Shell {
        id: String,
        faces: Vec<[f64; 3]>,
        thickness: f64,
        #[serde(default)]
        outward: bool,
    },
    /// Points on the faces it drafts; its neutral plane a standard plane
    /// or a point on a flat face.
    Draft {
        id: String,
        faces: Vec<[f64; 3]>,
        neutral: NeutralSpec,
        angle: f64,
        #[serde(default)]
        reversed: bool,
    },
    /// A boundary surface through curves one way or two.
    Boundary {
        id: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        first: Vec<CurveRef>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        second: Vec<CurveRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<String>,
    },
    /// A fill inside its edges, through its guides; Velarium's with
    /// `velar`.
    Fill {
        id: String,
        edges: Vec<CurveRef>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        guides: Vec<CurveRef>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        velar: bool,
    },
    /// Bodies knitted into one, a solid with `solid`.
    Knit {
        id: String,
        bodies: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        solid: bool,
    },
    /// The curve where two sketches cross: no body.
    ProjectedCurve { id: String, sketches: Vec<String> },
    /// Bodies cut by a tool (`standard`) or by each other (`mutual`), the
    /// pieces holding a point of `delete` deleted.
    Cut {
        id: String,
        #[serde(default = "standard")]
        mode: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<ToolSpec>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bodies: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        delete: Vec<[f64; 3]>,
    },
    /// Surface bodies made solids.
    Thicken {
        id: String,
        bodies: Vec<String>,
        thickness: f64,
        #[serde(default = "side1")]
        side: String,
        #[serde(default = "new_body")]
        result: String,
    },
    /// Faces (points on them) offset into surface bodies.
    OffsetSurface {
        id: String,
        faces: Vec<[f64; 3]>,
        distance: f64,
    },
    /// Faces (points on them) of one body taken out of it.
    DeleteFace {
        id: String,
        faces: Vec<[f64; 3]>,
        #[serde(default = "delete")]
        option: String,
        #[serde(default)]
        tangent: bool,
    },
    /// A surface grown past its open edges (points on them), and faces'
    /// (all their open edges).
    ExtendSurface {
        id: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        edges: Vec<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        faces: Vec<[f64; 3]>,
        /// Every face of this body (all its open edges).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<String>,
        distance: f64,
        #[serde(default = "same_surface")]
        extension: String,
    },
}

/// What a Cut cuts by: a sketch, a plane, a point on a face, a body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sketch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane: Option<MirrorPlaneSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

fn standard() -> String {
    "standard".into()
}

fn side1() -> String {
    "side1".into()
}

fn new_body() -> String {
    "new_body".into()
}

fn delete() -> String {
    "delete".into()
}

fn same_surface() -> String {
    "same_surface".into()
}

/// A draft's neutral plane: `XY`, `XZ` or `YZ` (the part's own, XZ facing -Y), or a point on a flat face.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NeutralSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<[f64; 3]>,
}

impl Spec {
    pub fn id(&self) -> &str {
        match self {
            Spec::Sketch { id, .. }
            | Spec::Extrude { id, .. }
            | Spec::Fillet { id, .. }
            | Spec::Chamfer { id, .. }
            | Spec::Revolve { id, .. }
            | Spec::Mirror { id, .. }
            | Spec::Combine { id, .. }
            | Spec::Shell { id, .. }
            | Spec::Draft { id, .. }
            | Spec::Hole { id, .. }
            | Spec::LinearPattern { id, .. }
            | Spec::CircularPattern { id, .. }
            | Spec::DeleteBody { id, .. }
            | Spec::MoveBodies { id, .. }
            | Spec::Cut { id, .. }
            | Spec::Thicken { id, .. }
            | Spec::OffsetSurface { id, .. }
            | Spec::DeleteFace { id, .. }
            | Spec::ExtendSurface { id, .. }
            | Spec::Loft { id, .. }
            | Spec::Sweep { id, .. }
            | Spec::Boundary { id, .. }
            | Spec::Fill { id, .. }
            | Spec::Knit { id, .. }
            | Spec::ProjectedCurve { id, .. } => id,
        }
    }
}

/// One state of a script: its features in timeline order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub features: Vec<Spec>,
    /// Saved, closed and opened again before this state's edits.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reopen: bool,
}

/// Where a reference's element is in each state: a point on it; none
/// where it should be gone; several where it was split into pieces.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Locator {
    Gone,
    One([f64; 3]),
    Pieces(Vec<[f64; 3]>),
}

impl Locator {
    pub fn points(&self) -> Vec<[f64; 3]> {
        match self {
            Locator::Gone => vec![],
            Locator::One(p) => vec![*p],
            Locator::Pieces(v) => v.clone(),
        }
    }
}

/// A reference a naming case holds: taken in state 0 on the element
/// at its first locator, judged in each later state against its locator.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefSpec {
    pub name: String,
    pub kind: String,
    /// One a state (`null` in JSON: gone).
    pub at: Vec<Option<Locator>>,
}

impl RefSpec {
    pub fn kind(&self) -> Kind {
        match self.kind.as_str() {
            "face" => Kind::Face,
            "edge" => Kind::Edge,
            _ => Kind::Vertex,
        }
    }

    pub fn locator(&self, state: usize) -> Locator {
        self.at
            .get(state)
            .cloned()
            .flatten()
            .unwrap_or(Locator::Gone)
    }
}

/// A case: a script's states, and what it is about.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Case {
    pub name: String,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub notes: String,
    /// What the engine gets wrong here: left out of the test that it gets
    /// every reference right, and held to by an ignored one of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    /// It cannot be built, and the engine says why.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refused: bool,
    /// Its last feature is timed ([`crate::features::speeds`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub timed: bool,
    pub states: Vec<State>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<RefSpec>,
}

fn contact_of(c: Option<&str>) -> Contact {
    match c {
        Some("tangent") => Contact::Tangent,
        Some("curvature") => Contact::Curvature,
        _ => Contact::Contact,
    }
}

fn thin_of(t: &ThinSpec) -> Thin {
    Thin {
        thickness: t.thickness,
        side: match t.side.as_str() {
            "inside" => ThinSide::Inside,
            "mid_plane" => ThinSide::MidPlane,
            _ => ThinSide::Outside,
        },
    }
}

/// The elements of `kind` of `bodies` holding `point`: (body, 1-based
/// index), every one (a point on a boundary is on several).
pub fn locate(bodies: &Bodies, kind: Kind, point: [f64; 3]) -> Vec<(ObjectId, u32)> {
    let mut out = vec![];
    for b in bodies.iter() {
        let t = &b.shape.topology;
        for i in 1..=b.shape.elements(kind).len() as u32 {
            let (lo, hi) = match kind {
                Kind::Face => (t.faces[i as usize - 1].low, t.faces[i as usize - 1].high),
                Kind::Edge => (t.edges[i as usize - 1].low, t.edges[i as usize - 1].high),
                Kind::Vertex => (t.vertices[i as usize - 1], t.vertices[i as usize - 1]),
            };
            let slack = 1e-4;
            if (0..3).any(|k| point[k] < lo[k] - slack || point[k] > hi[k] + slack) {
                continue;
            }
            let size =
                ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2))
                    .sqrt()
                    .max(1.0);
            let d = b
                .shape
                .shape
                .sub_shape(kind, i)
                .and_then(|s| s.distances_of(&[point]))
                .map(|v| v[0])
                .unwrap_or(f64::INFINITY);
            if d < 1e-6 * size {
                out.push((b.id, i));
            }
        }
    }
    out
}

/// A part built from a script by the app's engine.
pub struct Scripted {
    pub model: Model<Feature>,
    pub results: Results<Built>,
    pub library: Library,
    /// The script's feature ids, as the model's objects.
    pub ids: BTreeMap<String, ObjectId>,
    specs: BTreeMap<String, Spec>,
}

pub type Part = Scripted;

impl Default for Scripted {
    fn default() -> Self {
        Scripted::new()
    }
}

impl Scripted {
    pub fn new() -> Scripted {
        Scripted {
            model: Model::new(),
            results: Results::default(),
            library: Library::default(),
            ids: BTreeMap::new(),
            specs: BTreeMap::new(),
        }
    }

    pub fn rebuild(&mut self) -> cad_model::RebuildReport {
        rebuild(&self.model.doc, &self.library, &mut self.results, &|| false)
    }

    /// The bodies after the last solid feature (none before one).
    pub fn bodies(&self) -> Bodies {
        self.bodies_upto(self.model.doc.order().len())
    }

    /// The bodies after the first `n` objects of the timeline
    /// (cad-model's fold: each feature's own bodies, a join's the whole
    /// part).
    pub fn bodies_upto(&self, n: usize) -> Bodies {
        let order = self.model.doc.order();
        let result = |f: ObjectId| self.results.ok(f).map(|b| &**b);
        Bodies(
            cad_features::fold(&self.model.doc, &order[..n.min(order.len())], &result)
                .into_iter()
                .cloned()
                .collect(),
        )
    }

    /// The bodies as feature `id` left them (through it in the timeline).
    pub fn bodies_after(&self, id: ObjectId) -> Bodies {
        let order = self.model.doc.order();
        match order.iter().position(|o| *o == id) {
            Some(i) => self.bodies_upto(i + 1),
            None => Bodies::default(),
        }
    }

    /// Why feature `fid` did not build, if it did not.
    pub fn failure(&self, fid: &str) -> Option<String> {
        let id = self.ids.get(fid)?;
        match self.results.get(*id).map(|b| &b.result) {
            Some(Err(e)) => Some(format!("{}: {}", e.message, e.detail)),
            None => Some("not built".into()),
            _ => None,
        }
    }

    fn sketch_of(spec: &Spec) -> Sketch {
        let Spec::Sketch { plane, curves, .. } = spec else {
            unreachable!("a sketch's spec")
        };
        let mut s = Sketch::new(plane.plane(), serde_json::json!({}));
        for (i, c) in curves.iter().enumerate() {
            s.tags.push(c.tag);
            s.state.geometry.push(GeometryItem {
                id: GeoId(i as i32),
                geometry: c.geometry(),
                construction: c.construction,
            });
        }
        s.next_tag = curves.iter().map(|c| c.tag + 1).max().unwrap_or(1);
        s
    }

    /// Elements located on the bodies `before`, as references.
    fn targets(before: &Bodies, kind: Kind, points: &[[f64; 3]]) -> Result<Vec<Target>, String> {
        points
            .iter()
            .map(|p| {
                let hits = locate(before, kind, *p);
                match hits[..] {
                    [(body, i)] => {
                        let b = before.get(body).expect("located on it");
                        Ok(Target {
                            body,
                            reference: Reference::to(&b.shape, kind, i).expect("an element"),
                        })
                    }
                    _ => Err(format!("{} {kind:?} at {p:?}", hits.len())),
                }
            })
            .collect()
    }

    /// A feature's profile as the model keeps it: its sketch whole, some
    /// of its regions, or a face found at `face` on the bodies `before`
    /// (kept as it was made once made).
    fn profile_of(
        &mut self,
        profile: &str,
        regions: &[[f64; 2]],
        face: Option<[f64; 3]>,
        before: &dyn Fn(&mut Scripted) -> Bodies,
        kept: Option<&Profile>,
    ) -> Result<Profile, String> {
        if let Some(p) = face {
            if let Some(k @ Profile::Face { .. }) = kept {
                return Ok(k.clone());
            }
            let b = before(self);
            let t = Self::targets(&b, Kind::Face, &[p])?.remove(0);
            return Ok(Profile::Face {
                face: Pick::Element { target: t },
            });
        }
        let sketch = *self.ids.get(profile).ok_or("no such sketch")?;
        Ok(if regions.is_empty() {
            Profile::Sketch(sketch)
        } else {
            Profile::Regions {
                sketch,
                regions: regions.to_vec(),
                bounds: vec![],
            }
        })
    }

    /// A guide or path curve as the model keeps it: a whole sketch, one of
    /// its curves by its tag, or a body's edge found at `edge` on the
    /// bodies `before` (kept as it was made once made).
    fn curve_of(
        &mut self,
        c: &CurveRef,
        kept: Option<&Pick>,
        before: &dyn Fn(&mut Scripted) -> Bodies,
    ) -> Result<Pick, String> {
        if let Some(p) = c.edge {
            if let Some(k @ Pick::Element { .. }) = kept {
                return Ok(k.clone());
            }
            let b = before(self);
            let t = Self::targets(&b, Kind::Edge, &[p])?.remove(0);
            return Ok(Pick::Element { target: t });
        }
        let sketch = *self
            .ids
            .get(c.sketch.as_deref().unwrap_or(""))
            .ok_or("no such sketch")?;
        Ok(match c.curve {
            Some(tag) => Pick::Curve { sketch, tag },
            None => Pick::Sketch { sketch },
        })
    }

    /// A boundary's curve, a fill's edge or guide as the model keeps it: a
    /// sketch's curve or point by its tag, a body's edge or vertex found
    /// on the bodies `before`, a Projected Curve's edge found on it (each
    /// kept as it was made once made).
    fn meeting_of(
        &mut self,
        c: &CurveRef,
        kept: Option<&Pick>,
        before: &dyn Fn(&mut Scripted) -> Bodies,
    ) -> Result<Pick, String> {
        if let Some(k) = kept
            && matches!(k, Pick::Element { .. } | Pick::Curve3d { .. })
            && (c.edge.is_some() || c.vertex.is_some())
        {
            return Ok(k.clone());
        }
        if let Some(curve) = &c.projected {
            let id = *self.ids.get(curve).ok_or("no such curve")?;
            let _ = before(self);
            let Some(Built::Solid { tool: Some(t), .. }) = self.results.ok(id).map(|b| &**b) else {
                return Err(format!("{curve} did not build"));
            };
            let at = c.edge.ok_or("a curve's edge is found by a point on it")?;
            let mut hits = vec![];
            for i in 1..=t.edges.len() as u32 {
                let d = t
                    .shape
                    .sub_shape(Kind::Edge, i)
                    .and_then(|e| e.distances_of(&[at]))
                    .map(|v| v[0])
                    .unwrap_or(f64::INFINITY);
                if d < 1e-6 {
                    hits.push(i);
                }
            }
            let [i] = hits[..] else {
                return Err(format!("{} edges of {curve} at {at:?}", hits.len()));
            };
            return Ok(Pick::Curve3d {
                curve: id,
                edge: Some(Reference::to(t, Kind::Edge, i).expect("an edge")),
            });
        }
        if let Some(p) = c.vertex {
            let b = before(self);
            let t = Self::targets(&b, Kind::Vertex, &[p])?.remove(0);
            return Ok(Pick::Element { target: t });
        }
        if let Some(tag) = c.point {
            let sketch = *self
                .ids
                .get(c.sketch.as_deref().unwrap_or(""))
                .ok_or("no such sketch")?;
            return Ok(Pick::SketchPoint { sketch, tag, at: 0 });
        }
        self.curve_of(c, kept, before)
    }

    /// A body by the script's name for it: the id of the feature that made
    /// it, and for a second and later body one feature made (a mirror's
    /// images apart, a pattern's or a move's copies) `<feature>.<n>` (`features::named_bodies`); a body no longer
    /// in `bodies` (consumed) by its feature's id.
    fn body_id(&self, bodies: &Bodies, name: &str) -> Result<ObjectId, String> {
        crate::features::body_named(self, bodies, name)
            .or_else(|| self.ids.get(name).copied())
            .ok_or(format!("no such body {name}"))
    }

    /// What a pattern copies: features by their ids, bodies by their names
    /// among `before`, the bodies before it.
    fn pattern_of(
        &self,
        of: &str,
        features: &[String],
        bodies: &[String],
        before: &Bodies,
    ) -> Result<MirrorOf, String> {
        let id = |k: &String| {
            self.ids
                .get(k)
                .copied()
                .ok_or(format!("no such feature {k}"))
        };
        Ok(if of == "bodies" {
            MirrorOf::Bodies {
                bodies: bodies
                    .iter()
                    .map(|b| self.body_id(before, b).map(|body| Pick::Body { body }))
                    .collect::<Result<_, _>>()?,
            }
        } else {
            MirrorOf::Features {
                features: features.iter().map(id).collect::<Result<_, _>>()?,
            }
        })
    }

    /// The part as `features` say, from what it was: features gone
    /// removed, sketches set, new features made (a dress-up's edges found
    /// on the bodies before it then), the others' sizes set, the order as
    /// listed, each solid feature on the one before it; then rebuilt.
    pub fn apply(&mut self, features: &[Spec]) -> Result<cad_model::RebuildReport, String> {
        let wanted: Vec<&str> = features.iter().map(|f| f.id()).collect();
        for (fid, id) in self.ids.clone() {
            if !wanted.contains(&fid.as_str()) {
                self.model.remove(id).map_err(|e| e.to_string())?;
                self.ids.remove(&fid);
                self.specs.remove(&fid);
            }
        }
        let mut order: Vec<ObjectId> = vec![];
        for f in features {
            let old = self.specs.get(f.id()).cloned();
            let existing = self.ids.get(f.id()).copied();
            // what it builds on, as built now (a new dress-up's edges and
            // a new end's face are found there): the part folded so far
            let before = |me: &mut Self| -> Bodies {
                me.model.set_order(order.clone());
                me.model.set_tip(order.last().copied());
                me.rebuild();
                me.bodies_upto(order.len())
            };
            // a join's bases (the engine's rechain's): the last join so far
            // and every solid feature since
            let join = |me: &Self| cad_features::join_bases(&me.model.doc, &order, order.len());
            // a dress-up's base: the last feature to change its body
            let changer = |me: &mut Self, body: ObjectId| -> Option<ObjectId> {
                before(me).get(body).map(|b| b.changed_by)
            };
            let data = match f {
                Spec::Sketch { .. } => Feature::Sketch(Self::sketch_of(f)),
                Spec::Extrude {
                    profile,
                    regions,
                    face,
                    op,
                    end,
                    second,
                    reversed,
                    thin,
                    draft,
                    second_draft,
                    surface,
                    ..
                } => {
                    let kept_profile = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Extrude(x) => Some(x.profile.clone()),
                            _ => None,
                        },
                        None => None,
                    };
                    let profile =
                        self.profile_of(profile, regions, *face, &before, kept_profile.as_ref())?;
                    let made_end =
                        |me: &mut Self, e: &EndSpec, kept: Option<&End>| -> Result<End, String> {
                            Ok(if let Some(l) = e.blind {
                                End::Blind { length: l }
                            } else if let Some(l) = e.mid {
                                End::MidPlane { length: l }
                            } else if e.through.is_some() {
                                End::ThroughAll {
                                    reversed: *reversed,
                                }
                            } else if let Some(p) = e.up_to_face {
                                match kept {
                                    Some(k @ End::UpToSurface { .. }) => k.clone(),
                                    _ => {
                                        let b = before(me);
                                        let t = Self::targets(&b, Kind::Face, &[p])?.remove(0);
                                        End::UpToSurface {
                                            face: Pick::Element { target: t },
                                            reversed: *reversed,
                                        }
                                    }
                                }
                            } else if let Some(p) = e.offset_from_face {
                                let face = match kept {
                                    Some(End::OffsetFromSurface { face, .. }) => face.clone(),
                                    _ => {
                                        let b = before(me);
                                        let t = Self::targets(&b, Kind::Face, &[p])?.remove(0);
                                        Pick::Element { target: t }
                                    }
                                };
                                End::OffsetFromSurface {
                                    face,
                                    offset: e.offset.unwrap_or(0.0),
                                    past: e.past,
                                    reversed: *reversed,
                                }
                            } else if let Some(name) = &e.offset_from_body {
                                let face = match kept {
                                    Some(End::OffsetFromSurface { face, .. }) => face.clone(),
                                    _ => {
                                        let b = before(me);
                                        Pick::Body {
                                            body: me.body_id(&b, name)?,
                                        }
                                    }
                                };
                                End::OffsetFromSurface {
                                    face,
                                    offset: e.offset.unwrap_or(0.0),
                                    past: e.past,
                                    reversed: *reversed,
                                }
                            } else {
                                return Err("an end of no kind".into());
                            })
                        };
                    let kept = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Extrude(x) => Some(x.clone()),
                            _ => None,
                        },
                        None => None,
                    };
                    let end = made_end(self, end, kept.as_ref().map(|x| &x.end))?;
                    let second = match second {
                        Some(s) => Some(made_end(
                            self,
                            s,
                            kept.as_ref().and_then(|x| x.second.as_ref()),
                        )?),
                        None => None,
                    };
                    let has_bodies = !before(self).is_empty();
                    let taper = |t: &Option<TaperSpec>| {
                        t.as_ref().map(|t| Taper {
                            angle: t.angle,
                            outward: t.outward,
                        })
                    };
                    let mut x = Extrude {
                        apart: vec![],
                        only: vec![],
                        direction: None,
                        start: cad_features::Start::Sketch,
                        profile,
                        draft: taper(draft),
                        second_draft: taper(second_draft),
                        bases: vec![],
                        operation: match op.as_str() {
                            "cut" => Operation::Cut,
                            "auto" => Operation::Auto,
                            _ => Operation::Add,
                        },
                        end,
                        second,
                        thin: thin.as_ref().map(|t| Thin {
                            thickness: t.thickness,
                            side: match t.side.as_str() {
                                "inside" => ThinSide::Inside,
                                "mid_plane" => ThinSide::MidPlane,
                                _ => ThinSide::Outside,
                            },
                        }),
                        merge: op != "new",
                        surface: *surface,
                        flip: false,
                    };
                    // merging, cutting, or an end that measures or stops at
                    // the part: it reads the whole part (a join); a surface
                    // only for where it ends or a face it sweeps
                    let joins = if x.surface {
                        x.operation = Operation::Add;
                        x.needs_part()
                    } else {
                        op != "new" || x.needs_part()
                    };
                    if has_bodies && joins {
                        x.bases = join(self);
                    }
                    Feature::Extrude(x)
                }
                Spec::Fillet {
                    edges,
                    radius,
                    radii,
                    ..
                } => {
                    let targets = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Fillet(x) => x.edges.clone(),
                            _ => vec![],
                        },
                        None => {
                            let b = before(self);
                            Self::targets(&b, Kind::Edge, edges)?
                        }
                    };
                    let body = targets
                        .first()
                        .map(|t| t.body)
                        .ok_or("a fillet of no edges")?;
                    Feature::Fillet(Fillet {
                        base: changer(self, body).ok_or("a fillet with nothing to round")?,
                        bases: vec![],
                        edges: targets,
                        radius: *radius,
                        radii: radii.clone(),
                    })
                }
                Spec::Chamfer {
                    edges,
                    size,
                    second,
                    angle,
                    ..
                } => {
                    let targets = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Chamfer(x) => x.edges.clone(),
                            _ => vec![],
                        },
                        None => {
                            let b = before(self);
                            Self::targets(&b, Kind::Edge, edges)?
                        }
                    };
                    let body = targets
                        .first()
                        .map(|t| t.body)
                        .ok_or("a chamfer of no edges")?;
                    Feature::Chamfer(Chamfer {
                        base: changer(self, body).ok_or("a chamfer with nothing to chamfer")?,
                        bases: vec![],
                        edges: targets,
                        size: *size,
                        second: angle.or(*second),
                        angle: angle.is_some(),
                    })
                }
                Spec::Revolve {
                    profile,
                    regions,
                    face,
                    op,
                    axis,
                    angle,
                    end,
                    second,
                    surface,
                    ..
                } => Feature::Revolve(Revolve {
                    apart: vec![],
                    only: vec![],
                    profile: {
                        let kept = match existing.and_then(|id| self.model.doc.get(id)) {
                            Some(o) => match &o.data {
                                Feature::Revolve(r) => Some(r.profile.clone()),
                                _ => None,
                            },
                            None => None,
                        };
                        self.profile_of(profile, regions, *face, &before, kept.as_ref())?
                    },
                    bases: if !before(self).is_empty()
                        && (face.is_some() || (op != "new" && !*surface))
                    {
                        join(self)
                    } else {
                        vec![]
                    },
                    axis: Pick::Axis {
                        point: axis.point,
                        direction: axis.direction,
                    },
                    operation: match op.as_str() {
                        _ if *surface => Operation::Add,
                        "cut" => Operation::Cut,
                        "auto" => Operation::Auto,
                        _ => Operation::Add,
                    },
                    end: match end.as_str() {
                        "mid" => RevolveEnd::MidPlane { angle: *angle },
                        "two" => RevolveEnd::TwoDirections {
                            angle: *angle,
                            second: *second,
                        },
                        _ => RevolveEnd::Blind { angle: *angle },
                    },
                    thin: None,
                    merge: op != "new",
                    surface: *surface,
                }),
                Spec::Loft {
                    profiles,
                    op,
                    surface,
                    ruled,
                    closed,
                    thin,
                    guides,
                    ..
                } => {
                    let kept = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Loft(x) => Some(x.clone()),
                            _ => None,
                        },
                        None => None,
                    };
                    let mut made = vec![];
                    for (k, p) in profiles.iter().enumerate() {
                        let kept_profile = kept.as_ref().and_then(|x| x.profiles.get(k));
                        made.push(self.profile_of(
                            p.sketch.as_deref().unwrap_or(""),
                            &p.regions,
                            p.face,
                            &before,
                            kept_profile,
                        )?);
                    }
                    let mut picks = vec![];
                    for (k, g) in guides.iter().enumerate() {
                        let kept_pick = kept.as_ref().and_then(|x| x.guides.get(k));
                        picks.push(self.curve_of(g, kept_pick, &before)?);
                    }
                    let mut l = Loft {
                        apart: vec![],
                        only: vec![],
                        profiles: made,
                        bases: vec![],
                        operation: if op == "cut" && !*surface {
                            Operation::Cut
                        } else {
                            Operation::Add
                        },
                        surface: *surface,
                        ruled: *ruled,
                        closed: *closed,
                        thin: thin.as_ref().map(thin_of),
                        guides: picks,
                        guide_joins: vec![],
                        merge: op != "new",
                        skin: None,
                    };
                    let joins = if l.surface {
                        l.needs_part()
                    } else {
                        op != "new" || l.operation == Operation::Cut || l.needs_part()
                    };
                    if !before(self).is_empty() && joins {
                        l.bases = join(self);
                    }
                    Feature::Loft(l)
                }
                Spec::Sweep {
                    profile,
                    regions,
                    face,
                    path,
                    op,
                    frenet,
                    thin,
                    surface,
                    ..
                } => {
                    let kept = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Sweep(x) => Some(x.clone()),
                            _ => None,
                        },
                        None => None,
                    };
                    let made = self.profile_of(
                        profile,
                        regions,
                        *face,
                        &before,
                        kept.as_ref().map(|x| &x.profile),
                    )?;
                    let mut picks = vec![];
                    for (k, c) in path.iter().enumerate() {
                        let kept_pick = kept.as_ref().and_then(|x| x.path.get(k));
                        picks.push(self.curve_of(c, kept_pick, &before)?);
                    }
                    let mut x = Sweep {
                        apart: vec![],
                        only: vec![],
                        profile: made,
                        path: picks,
                        bases: vec![],
                        frenet: *frenet,
                        operation: if op == "cut" && !*surface {
                            Operation::Cut
                        } else {
                            Operation::Add
                        },
                        thin: thin.as_ref().map(thin_of),
                        surface: *surface,
                        merge: op != "new",
                    };
                    let joins = if x.surface {
                        x.needs_part()
                    } else {
                        op != "new" || x.operation == Operation::Cut || x.needs_part()
                    };
                    if !before(self).is_empty() && joins {
                        x.bases = join(self);
                    }
                    Feature::Sweep(x)
                }
                Spec::Mirror {
                    plane,
                    merge,
                    of,
                    features,
                    ..
                } => {
                    // the part's every body,
                    // or the features named
                    let b = before(self);
                    let bases = join(self);
                    if bases.is_empty() {
                        return Err("a mirror of nothing".into());
                    }
                    let of = if of.as_deref() == Some("features") {
                        MirrorOf::Features {
                            features: features
                                .iter()
                                .map(|f| self.ids.get(f).copied().ok_or(format!("no feature {f}")))
                                .collect::<Result<Vec<_>, String>>()?,
                        }
                    } else {
                        MirrorOf::Bodies {
                            bodies: b.iter().map(|x| Pick::Body { body: x.id }).collect(),
                        }
                    };
                    Feature::Mirror(Mirror {
                        bases,
                        of,
                        plane: Pick::Plane {
                            origin: plane.origin,
                            normal: plane.normal,
                        },
                        merge: *merge,
                        only: vec![],
                    })
                }
                Spec::Shell {
                    faces,
                    thickness,
                    outward,
                    ..
                } => {
                    let targets = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Shell(x) => x.faces.clone(),
                            _ => vec![],
                        },
                        None => {
                            let b = before(self);
                            Self::targets(&b, Kind::Face, faces)?
                        }
                    };
                    let body = targets
                        .first()
                        .map(|t| t.body)
                        .ok_or("a shell of no faces")?;
                    Feature::Shell(Shell {
                        base: changer(self, body).ok_or("a shell of nothing")?,
                        faces: targets,
                        thickness: *thickness,
                        outward: *outward,
                        solid: vec![],
                        follow: vec![],
                    })
                }
                Spec::Draft {
                    faces,
                    neutral,
                    angle,
                    reversed,
                    ..
                } => {
                    let kept = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Draft(x) => Some(x.clone()),
                            _ => None,
                        },
                        None => None,
                    };
                    let (targets, neutral) = match kept {
                        Some(x) => (x.faces, x.neutral),
                        None => {
                            let b = before(self);
                            let t = Self::targets(&b, Kind::Face, faces)?;
                            let n = match (&neutral.plane, neutral.face) {
                                (Some(p), _) => Pick::Plane {
                                    origin: [0.0; 3],
                                    normal: match p.as_str() {
                                        "XZ" => [0.0, -1.0, 0.0],
                                        "YZ" => [1.0, 0.0, 0.0],
                                        _ => [0.0, 0.0, 1.0],
                                    },
                                },
                                (None, Some(p)) => Pick::Element {
                                    target: Self::targets(&b, Kind::Face, &[p])?.remove(0),
                                },
                                _ => return Err("a draft of no neutral plane".into()),
                            };
                            (t, n)
                        }
                    };
                    let body = targets
                        .first()
                        .map(|t| t.body)
                        .ok_or("a draft of no faces")?;
                    // a neutral face of another body read as that body is
                    // here
                    let neutral_base = match &neutral {
                        Pick::Element { target } if target.body != body => {
                            changer(self, target.body)
                        }
                        _ => None,
                    };
                    Feature::Draft(Draft {
                        base: changer(self, body).ok_or("a draft of nothing")?,
                        faces: targets,
                        neutral,
                        angle: *angle,
                        reversed: *reversed,
                        neutral_base,
                    })
                }
                Spec::Hole {
                    sketch,
                    face,
                    points,
                    hole,
                    size,
                    fit,
                    depth,
                    ..
                } => {
                    let kept = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Hole(x) => Some(x.at.clone()),
                            _ => None,
                        },
                        None => None,
                    };
                    let at = match (sketch, face) {
                        (Some(s), _) => HoleAt::Sketch {
                            sketch: *self.ids.get(s).ok_or("no such sketch")?,
                        },
                        (None, Some(p)) => {
                            // the points put on the face where it is when
                            // they are given, then kept there (they move
                            // with it, as the kernel's sketch of them does)
                            let same = matches!(
                                &old,
                                Some(Spec::Hole { points: was, .. }) if was == points
                            );
                            match kept {
                                Some(k @ HoleAt::Face { .. }) if same => k,
                                k => {
                                    let b = before(self);
                                    let target = match k {
                                        Some(HoleAt::Face { face, .. }) => face,
                                        _ => Self::targets(&b, Kind::Face, &[*p])?.remove(0),
                                    };
                                    let body =
                                        b.get(target.body).ok_or("its face's body is gone")?;
                                    let i = cad_topo::resolve(&target.reference, &body.shape)
                                        .one()
                                        .ok_or("its face is gone")?;
                                    let info = body.shape.topology.faces[i as usize - 1];
                                    let frame = cad_features::flat_face_frame(
                                        info.location,
                                        info.direction,
                                    )
                                    .ok_or("its face has no normal")?;
                                    HoleAt::Face {
                                        face: target,
                                        points: points
                                            .iter()
                                            .map(|q| cad_features::in_frame(&frame, *q))
                                            .collect(),
                                    }
                                }
                            }
                        }
                        _ => return Err("a hole on no sketch and no face".into()),
                    };
                    Feature::Hole(Hole {
                        bases: join(self),
                        at,
                        kind: match hole.as_str() {
                            "counterbore" => HoleKind::Counterbore,
                            "countersink" => HoleKind::Countersink,
                            "tapped" => HoleKind::Tapped,
                            _ => HoleKind::Simple,
                        },
                        size: size.clone(),
                        fit: match fit.as_str() {
                            "close" => HoleFit::Close,
                            "loose" => HoleFit::Loose,
                            _ => HoleFit::Normal,
                        },
                        end: match depth {
                            Some(d) => HoleEnd::Blind { depth: *d },
                            None => HoleEnd::ThroughAll,
                        },
                        only: vec![],
                    })
                }
                Spec::DeleteBody { bodies, .. } => {
                    let now = before(self);
                    Feature::DeleteBody(DeleteBody {
                        bases: join(self),
                        bodies: bodies
                            .iter()
                            .map(|b| self.body_id(&now, b))
                            .collect::<Result<_, _>>()?,
                        labels: vec![],
                    })
                }
                Spec::MoveBodies {
                    bodies,
                    how,
                    translate,
                    along,
                    distance,
                    from,
                    to,
                    axis,
                    about,
                    centre,
                    angle,
                    copy,
                    count,
                    ..
                } => {
                    let point = |p: &Option<[f64; 3]>, what: &str| -> Result<Pick, String> {
                        p.map(|at| Pick::Point { at })
                            .ok_or_else(|| format!("a move with no {what}"))
                    };
                    let axis = axis.as_ref().map(|a| Pick::Axis {
                        point: a.point,
                        direction: a.direction,
                    });
                    let motion = match how.as_str() {
                        "along" => BodyMotion::Along {
                            along: Pick::Axis {
                                point: [0.0; 3],
                                direction: along.ok_or("a move along nothing")?,
                            },
                            distance: *distance,
                        },
                        "point_to_point" => BodyMotion::PointToPoint {
                            from: point(from, "start")?,
                            to: point(to, "end")?,
                        },
                        "rotate" => BodyMotion::Rotate {
                            axis,
                            about: match about.as_deref() {
                                Some("x") => World::X,
                                Some("y") => World::Y,
                                _ => World::Z,
                            },
                            centre: centre.map(|at| Pick::Point { at }),
                            angle: *angle,
                            // the part's own
                            // axes, through the origin where no centre is given
                            frame: None,
                            pivot: None,
                            line: None,
                        },
                        _ => BodyMotion::Translate {
                            by: *translate,
                            axis: None,
                            angle: 0.0,
                            frame: None,
                        },
                    };
                    let now = before(self);
                    Feature::MoveBodies(MoveBodies {
                        bases: join(self),
                        bodies: bodies
                            .iter()
                            .map(|b| self.body_id(&now, b).map(|body| Pick::Body { body }))
                            .collect::<Result<_, _>>()?,
                        faces: vec![],
                        motion,
                        copy: *copy,
                        count: *count,
                    })
                }
                Spec::LinearPattern {
                    of,
                    features,
                    bodies,
                    first,
                    second,
                    skip,
                    ..
                } => {
                    let dir = |d: &DirectionSpec| Direction {
                        direction: Pick::Axis {
                            point: [0.0; 3],
                            direction: d.direction,
                        },
                        spacing: d.spacing,
                        count: d.count,
                        reversed: d.reversed,
                    };
                    let now = before(self);
                    Feature::LinearPattern(LinearPattern {
                        bases: join(self),
                        of: self.pattern_of(of, features, bodies, &now)?,
                        first: dir(first),
                        second: second.as_ref().map(dir),
                        skip: skip.clone(),
                        only: vec![],
                    })
                }
                Spec::CircularPattern {
                    of,
                    features,
                    bodies,
                    axis,
                    count,
                    angle,
                    equal,
                    reversed,
                    skip,
                    ..
                } => {
                    let now = before(self);
                    Feature::CircularPattern(CircularPattern {
                        bases: join(self),
                        of: self.pattern_of(of, features, bodies, &now)?,
                        axis: Pick::Axis {
                            point: axis.point,
                            direction: axis.direction,
                        },
                        count: *count,
                        angle: *angle,
                        equal: *equal,
                        reversed: *reversed,
                        skip: skip.clone(),
                        only: vec![],
                    })
                }
                Spec::Cut {
                    mode,
                    tool,
                    bodies,
                    delete,
                    ..
                } => {
                    let kept = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Cut(x) => Some(x.clone()),
                            _ => None,
                        },
                        None => None,
                    };
                    let now = before(self);
                    let mode = if mode == "mutual" {
                        CutMode::Mutual
                    } else {
                        CutMode::Standard
                    };
                    let tool = match (&kept, tool) {
                        (Some(k), _) if k.tool.is_some() => k.tool.clone(),
                        (_, None) => None,
                        (_, Some(t)) => Some(if let Some(s) = &t.sketch {
                            Pick::Sketch {
                                sketch: *self.ids.get(s).ok_or("no such sketch")?,
                            }
                        } else if let Some(p) = &t.plane {
                            Pick::Plane {
                                origin: p.origin,
                                normal: p.normal,
                            }
                        } else if let Some(b) = &t.body {
                            Pick::Body {
                                body: self.body_id(&now, b)?,
                            }
                        } else if let Some(p) = t.face {
                            Pick::Element {
                                target: Self::targets(&now, Kind::Face, &[p])?.remove(0),
                            }
                        } else {
                            return Err("a cut's tool of no kind".into());
                        }),
                    };
                    let bodies = match &kept {
                        Some(k) if !k.bodies.is_empty() || bodies.is_empty() => k.bodies.clone(),
                        _ => bodies
                            .iter()
                            .map(|b| self.body_id(&now, b))
                            .collect::<Result<_, _>>()?,
                    };
                    Feature::Cut(Cut {
                        bases: join(self),
                        mode,
                        tool,
                        bodies,
                        delete: delete.clone(),
                        deleted: vec![],
                        along: None,
                    })
                }
                Spec::Thicken {
                    bodies,
                    thickness,
                    side,
                    result,
                    ..
                } => {
                    let kept = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Thicken(x) => Some(x.bodies.clone()),
                            _ => None,
                        },
                        None => None,
                    };
                    let ids = match kept {
                        Some(k) => k,
                        None => {
                            let now = before(self);
                            bodies
                                .iter()
                                .map(|b| self.body_id(&now, b))
                                .collect::<Result<_, _>>()?
                        }
                    };
                    Feature::Thicken(Thicken {
                        bases: join(self),
                        bodies: ids,
                        thickness: *thickness,
                        side: match side.as_str() {
                            "side2" => ThickenSide::Side2,
                            "both" => ThickenSide::Both,
                            _ => ThickenSide::Side1,
                        },
                        result: match result.as_str() {
                            "add" => ThickenResult::Add,
                            "cut" => ThickenResult::Cut,
                            _ => ThickenResult::NewBody,
                        },
                        only: vec![],
                    })
                }
                Spec::OffsetSurface {
                    faces, distance, ..
                } => {
                    let targets = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::OffsetSurface(x) => x.faces.clone(),
                            _ => vec![],
                        },
                        None => {
                            let b = before(self);
                            Self::targets(&b, Kind::Face, faces)?
                        }
                    };
                    Feature::OffsetSurface(OffsetSurface {
                        bases: join(self),
                        faces: targets,
                        distance: *distance,
                    })
                }
                Spec::DeleteFace {
                    faces,
                    option,
                    tangent,
                    ..
                } => {
                    let targets = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::DeleteFace(x) => x.faces.clone(),
                            _ => vec![],
                        },
                        None => {
                            let b = before(self);
                            Self::targets(&b, Kind::Face, faces)?
                        }
                    };
                    let body = targets
                        .first()
                        .map(|t| t.body)
                        .ok_or("a delete of no faces")?;
                    let option = match option.as_str() {
                        "patch" => DeleteFaceOption::Patch,
                        "fill" => DeleteFaceOption::Fill,
                        _ => DeleteFaceOption::Delete,
                    };
                    Feature::DeleteFace(DeleteFace {
                        base: changer(self, body).ok_or("a delete of nothing")?,
                        faces: targets,
                        option,
                        tangent: *tangent && option == DeleteFaceOption::Fill,
                    })
                }
                Spec::ExtendSurface {
                    edges,
                    faces,
                    of,
                    distance,
                    extension,
                    ..
                } => {
                    let targets = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::ExtendSurface(x) => x.edges.clone(),
                            _ => vec![],
                        },
                        None => {
                            let b = before(self);
                            let mut t = vec![];
                            if let Some(name) = of {
                                let id = self.body_id(&b, name)?;
                                let body = b.get(id).ok_or("no such body")?;
                                for i in 1..=body.shape.faces.len() as u32 {
                                    t.push(Target {
                                        body: id,
                                        reference: Reference::to(&body.shape, Kind::Face, i)
                                            .ok_or("a face")?,
                                    });
                                }
                            }
                            t.extend(Self::targets(&b, Kind::Edge, edges)?);
                            t.extend(Self::targets(&b, Kind::Face, faces)?);
                            t
                        }
                    };
                    let body = targets
                        .first()
                        .map(|t| t.body)
                        .ok_or("an extension of no edges")?;
                    Feature::ExtendSurface(ExtendSurface {
                        base: changer(self, body).ok_or("an extension of nothing")?,
                        bases: vec![],
                        edges: targets,
                        distance: *distance,
                        extension: if extension == "linear" {
                            SurfaceExtension::Linear
                        } else {
                            SurfaceExtension::SameSurface
                        },
                    })
                }
                Spec::Combine {
                    op, main, bodies, ..
                } => Feature::Combine(Combine {
                    bases: join(self),
                    operation: match op.as_str() {
                        "subtract" => CombineOp::Subtract,
                        "common" => CombineOp::Common,
                        _ => CombineOp::Add,
                    },
                    main: Pick::Body {
                        body: *self.ids.get(main).ok_or("no such body")?,
                    },
                    bodies: bodies
                        .iter()
                        .map(|b| {
                            self.ids
                                .get(b)
                                .map(|body| Pick::Body { body: *body })
                                .ok_or("no such body")
                        })
                        .collect::<Result<_, _>>()?,
                }),
                Spec::Boundary {
                    first,
                    second,
                    fill,
                    ..
                } => {
                    let kept = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Boundary(x) => Some(x.clone()),
                            _ => None,
                        },
                        None => None,
                    };
                    let kept_curves: Vec<Pick> = kept
                        .as_ref()
                        .map(|b| b.curves().map(|c| c.curve.clone()).collect())
                        .unwrap_or_default();
                    let meet = |me: &mut Self, k: usize, c: &CurveRef| -> Result<Meeting, String> {
                        Ok(Meeting {
                            curve: me.meeting_of(c, kept_curves.get(k), &before)?,
                            contact: contact_of(c.contact.as_deref()),
                            joined: None,
                            other_face: false,
                        })
                    };
                    let mut made_first = vec![];
                    for (k, c) in first.iter().enumerate() {
                        made_first.push(meet(self, k, c)?);
                    }
                    let mut made_second = vec![];
                    for (k, c) in second.iter().enumerate() {
                        made_second.push(meet(self, first.len() + k, c)?);
                    }
                    let mut b = Boundary {
                        first: made_first,
                        second: made_second,
                        fill: match fill.as_deref() {
                            Some("stretched") => BoundaryFill::Stretched,
                            Some("coons") => BoundaryFill::Coons,
                            _ => BoundaryFill::Curved,
                        },
                        bases: vec![],
                        skin: None,
                        settled: false,
                    };
                    if !before(self).is_empty() && b.needs_part() {
                        b.bases = join(self);
                    }
                    Feature::Boundary(b)
                }
                Spec::Fill {
                    edges,
                    guides,
                    velar,
                    ..
                } => {
                    let kept = match existing.and_then(|id| self.model.doc.get(id)) {
                        Some(o) => match &o.data {
                            Feature::Fill(x) => Some(x.clone()),
                            _ => None,
                        },
                        None => None,
                    };
                    let mut made = vec![];
                    for (k, c) in edges.iter().enumerate() {
                        let kept_pick =
                            kept.as_ref().and_then(|x| x.edges.get(k)).map(|m| &m.curve);
                        made.push(Meeting {
                            curve: self.meeting_of(c, kept_pick, &before)?,
                            contact: contact_of(c.contact.as_deref()),
                            joined: None,
                            other_face: false,
                        });
                    }
                    let mut through = vec![];
                    for (k, g) in guides.iter().enumerate() {
                        let kept_pick = kept.as_ref().and_then(|x| x.guides.get(k));
                        through.push(self.meeting_of(g, kept_pick, &before)?);
                    }
                    let mut x = Fill {
                        edges: made,
                        velar: *velar,
                        guides: through,
                        guide_joins: vec![],
                        bases: vec![],
                        preview: false,
                        skin: None,
                        relax: None,
                        settled: false,
                    };
                    if !before(self).is_empty() && x.needs_part() {
                        x.bases = join(self);
                    }
                    Feature::Fill(x)
                }
                Spec::Knit { bodies, solid, .. } => {
                    let b = before(self);
                    Feature::Knit(Knit {
                        bodies: bodies
                            .iter()
                            .map(|n| self.body_id(&b, n))
                            .collect::<Result<_, _>>()?,
                        solid: *solid,
                        bases: join(self),
                    })
                }
                Spec::ProjectedCurve { sketches, .. } => Feature::ProjectedCurve(ProjectedCurve {
                    sketches: sketches
                        .iter()
                        .map(|n| self.ids.get(n).copied().ok_or(format!("no sketch {n}")))
                        .collect::<Result<_, _>>()?,
                }),
            };
            let id = match existing {
                Some(id) => {
                    let same = self.model.doc.get(id).is_some_and(|o| o.data == data);
                    if !same || old.as_ref() != Some(f) {
                        self.model
                            .set(id, |o| o.data = data)
                            .map_err(|e| e.to_string())?;
                    }
                    id
                }
                None => {
                    let id = self.model.add(f.id(), f.id(), data, Some(order.len()));
                    self.ids.insert(f.id().to_owned(), id);
                    id
                }
            };
            self.specs.insert(f.id().to_owned(), f.clone());
            order.push(id);
        }
        self.model.set_order(order.clone());
        self.model.set_tip(order.last().copied());
        Ok(self.rebuild())
    }

    /// Saved and opened again: the model through its file form (JSON), its
    /// results dropped, built again from nothing.
    pub fn reopen(&mut self) -> Result<(), String> {
        let text = serde_json::to_string(&self.model.doc).map_err(|e| e.to_string())?;
        let doc: cad_model::Document<Feature> =
            serde_json::from_str(&text).map_err(|e| e.to_string())?;
        self.model = Model::of(doc);
        self.results = Results::default();
        self.rebuild();
        Ok(())
    }
}
