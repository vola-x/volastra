//! The app's words for a tool's choices and picks: what
//! `FeatureTool`'s fields hold while a tool runs. They are the app's own,
//! never the wire's: a tool's call (`ToolCall`) carries
//! each choice as its contract's id, which is each word's snake-case name
//! here (`serde`), and the engine reads the call into its own types. They
//! were the protocol's until FeatureSpec went (protocol 3).

use cad_core::ids::ObjectName;
use cad_core::units::Length;
use cad_protocol::methods::feature::ElementRef;
use serde::{Deserialize, Serialize};

/// Where a sheet's thickness goes from its sketch: a
/// closed profile's along its normal, an open one's to its left going
/// along its curves; the other way; half each way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetSide {
    #[default]
    One,
    Two,
    Mid,
}

/// How a Break Corner takes a corner off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CornerKind {
    #[default]
    Chamfer,
    Round,
    Notch,
}

/// The shape a Corner Relief cuts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReliefShape {
    #[default]
    Circular,
    Square,
    Obround,
}

/// The shape a Bend Notch cuts, each `depth` in from the edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotchShape {
    /// Square at its point, twice its depth across at the edge.
    #[default]
    V,
    /// A square, its depth a side.
    Square,
    /// A half circle, its depth the radius.
    Round,
}

/// Where a Sketched Bend's or a Jog's bend sits to its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinePosition {
    /// The line is the middle of the bend.
    #[default]
    Centred,
    /// At 90°, the wall's outer face is at the line.
    MaterialInside,
    /// At 90°, the wall's inner face is at the line.
    MaterialOutside,
}

/// How two flanges meet in a Closed Corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CornerMeet {
    Butt,
    #[default]
    Overlap,
    Underlap,
}

/// Where an Edge Flange's wall stands against its edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlangePosition {
    #[default]
    MaterialInside,
    MaterialOutside,
    BendOutside,
}

/// How a Hem folds an edge back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HemKind {
    #[default]
    Closed,
    Open,
    Teardrop,
    Rolled,
}

/// What an Edge Flange's length is read from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlangeFrom {
    #[default]
    OuterSharp,
    InnerSharp,
    Tangent,
}

/// The shape of a relief where a bend stops inside a panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReliefKind {
    #[default]
    Rectangular,
    Obround,
    Tear,
}

/// Which side of a surface a Thicken goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThickenSide {
    /// Along the surface's normal.
    #[default]
    Side1,
    /// Against it.
    Side2,
    /// Half each way.
    Both,
}

/// What a Thicken makes of its solids.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThickenResult {
    /// Each a body of its own.
    #[default]
    NewBody,
    /// Merged into the solids they touch (a new body each where they
    /// touch none).
    Add,
    /// Taken from the solids they cut into.
    Cut,
}

/// What Delete Face does where the faces were.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteFaceOption {
    /// Nothing: the body is open there (a solid becomes a surface).
    #[default]
    Delete,
    /// The faces round them grow to close the gap (a fillet, a boss
    /// or a hole taken away). A solid, or a closed surface.
    Patch,
    /// A new surface fills the gap; a solid stays one.
    Fill,
}

/// How Extend Surface carries a surface on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceExtension {
    /// The face's own surface, on past its side.
    #[default]
    SameSurface,
    /// Straight on along the surface's tangent.
    Linear,
}

/// What an Import makes a body of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportMake {
    /// Each solid (and each surface model) of the file, named by the
    /// file's names for them.
    #[default]
    Solid,
    /// Each part of the file (a product at one placement), all it
    /// holds as one body, named by its placement.
    Part,
}

/// How a reference axis is placed (Axis).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisMethod {
    /// Along a straight edge or a sketch's line.
    #[default]
    Line,
    /// Where two planes or flat faces meet.
    TwoPlanes,
    /// A round face's or a circular edge's axis.
    Cylinder,
    /// Through two vertices or points.
    TwoPoints,
}

/// How a reference point is placed (Point).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointMethod {
    /// On a vertex or a point.
    #[default]
    Vertex,
    /// A circle's or an arc's centre.
    ArcCentre,
    /// A face's centre.
    FaceCentre,
}

/// What Combine does with its bodies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombineOperation {
    #[default]
    Add,
    Subtract,
    Common,
}

/// How a Cut cuts (Trim Surface names):
/// one tool cutting bodies, or bodies cutting each other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CutMode {
    #[default]
    Standard,
    Mutual,
}

/// How Move/Copy Bodies moves them (Move/Copy Body): one way at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyMove {
    /// By ΔX, ΔY and ΔZ.
    #[default]
    Translate,
    /// A distance along an edge, an axis or a plane's normal.
    Along,
    /// From one point to another.
    PointToPoint,
    /// An angle about an axis.
    Rotate,
}

/// One of the part's own axes, through the origin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldAxis {
    X,
    Y,
    #[default]
    Z,
}

/// How a swept profile turns along its path (Profile
/// twist).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SweepTwist {
    /// Square to the path, turning as little as it can.
    #[default]
    None,
    /// With the path's own twist: round a helix, a thread's profile
    /// keeps to the helix's axis.
    Natural,
}

/// What kind of hole (Hole Type).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoleType {
    /// A clearance hole for the size's screw.
    #[default]
    Simple,
    Counterbore,
    Countersink,
    Tapped,
}

/// How close a clearance hole fits its screw (ISO 273).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoleFit {
    Close,
    #[default]
    Normal,
    Loose,
}

/// How a reference plane is placed, most used first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaneMethod {
    /// `value` mm from a plane or flat face along its normal; negative,
    /// the other side. Refs: the plane.
    #[default]
    Offset,
    /// At `value` degrees to a plane or flat face, about a straight
    /// edge in it. Refs: the plane, the edge.
    Angle,
    /// Through three points. Refs: three vertices.
    ThreePoints,
    /// Parallel to a plane or flat face, through a point. Refs: the
    /// plane, the vertex.
    ParallelThrough,
    /// Midway between two parallel planes or flat faces. Refs: both.
    MidPlane,
    /// Normal to a curve: at a vertex on it, else at its start. Refs:
    /// the curve (an edge or a sketch's curve), the vertex if any.
    NormalToCurve,
    /// Through a straight edge and a point. Refs: the edge, the vertex.
    LineAndPoint,
    /// Tangent to a curved face at a point on it. Refs: the face, the
    /// vertex.
    Tangent,
}

impl PlaneMethod {
    pub const ALL: [PlaneMethod; 8] = [
        PlaneMethod::Offset,
        PlaneMethod::Angle,
        PlaneMethod::ThreePoints,
        PlaneMethod::ParallelThrough,
        PlaneMethod::MidPlane,
        PlaneMethod::NormalToCurve,
        PlaneMethod::LineAndPoint,
        PlaneMethod::Tangent,
    ];
}

/// How a boundary surface fills between its edges (FreeCAD's
/// GeomFill styles).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoundaryFill {
    /// The flattest surface through the edges.
    Stretched,
    /// Coons: blends the edges linearly.
    Coons,
    /// The roundest surface through the edges.
    #[default]
    Curved,
}

/// A curve of a boundary surface and how the surface meets the face
/// beside it there (an open edge of a surface; elsewhere it touches).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoundaryCurve {
    pub curve: ElementRef,
    #[serde(default)]
    pub contact: Contact,
    /// Said of it and the curve before it in its list:
    /// one curve (`Some(true)`), two (`Some(false)`), or as they meet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joined: Option<bool>,
    /// A solid's edge has two faces beside it: the one the surface would
    /// not take of itself.
    #[serde(default, skip_serializing_if = "is_false")]
    pub other_face: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Who solves a fill: the two side by side while
/// Velarium is tried against the engine's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillSolver {
    /// The engine's own fill (FreeCAD's adapter: `Surface::Filling`).
    #[default]
    Engine,
    /// Velarium, the app's surface solver: one surface
    /// trimmed by the edges, any number of them, faired smooth.
    Velarium,
}

impl FillSolver {
    pub fn is_engine(&self) -> bool {
        *self == FillSolver::Engine
    }
}

/// How a surface meets a neighbouring face along an edge (a
/// curvature control).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contact {
    /// Touches it (G0).
    #[default]
    Contact,
    /// Meets it smoothly (G1); needs an edge of a face.
    Tangent,
    /// Meets it with matching curvature (G2); needs an edge of a face.
    Curvature,
}

/// What an extrude sweeps, or a loft passes through.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum Profile {
    /// Closed regions of a sketch; its normal is the sketch's.
    Sketch {
        sketch: ObjectName,
        /// A point inside each picked region, in sketch coordinates
        /// (mm); empty: every closed region. A region is an area the
        /// sketch's curves enclose, split wherever curves meet, cross
        /// or run along each other, so it can be bounded by parts of
        /// curves.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        regions: Vec<[f64; 2]>,
    },
    /// A planar face of a solid; its normal points out of the material.
    Face(ElementRef),
    /// A loft's: one curve of a section (a model's edge, a sketch's
    /// curve, a 3D curve), how it meets the face beside it. Rows that
    /// run on from one another are one section, a whole chain of them.
    Curve(BoundaryCurve),
}

/// A thin feature's wall (Revolve, Sweep and Loft too): `thickness` mm, grown on `side` of the profile's
/// curves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThinWall {
    pub thickness: Length,
    #[serde(default)]
    pub side: ThinSide,
}

/// Which side of its profile a thin wall grows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThinSide {
    /// Outside a closed profile; an open one's side 1.
    #[default]
    Outside,
    /// Inside a closed profile; an open one's side 2.
    Inside,
    /// Half each side.
    MidPlane,
}
