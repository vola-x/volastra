//! Sketch geometry and constraints in the app's terms: the
//! relations a user adds (Collinear, Midpoint, Fix), not the encodings a
//! particular solver needs; each engine adapter translates.
//!
//! Coordinates are 2D in the sketch plane, millimetres. Geometry ids are the
//! sketch's geometry indices (stable until a deletion renumbers them; the
//! kernel returns the full state after every mutation so the UI never holds a
//! stale id across a mutation).

use crate::methods::feature::ElementRef;
use cad_core::ids::{ElementName, ObjectName};
use serde::{Deserialize, Serialize};

pub type Point2 = [f64; 2];
pub type Point3 = [f64; 3];

/// Where ids naming a sketch-in-space's planes begin ([`GeoId::plane`]): clear
/// of externals, axes, and a batch's pending ids.
const PLANES: i32 = -2_000_000;

/// Where a batch's pending ids begin ([`pending_geo`], [`pending_external`]):
/// clear of the externals a sketch may link above them, half a million, and of
/// the ids the app gives the model under a sketch below them (-1,000,000).
/// They began at -1000 and -10,000, which are externals of a sketch that
/// links a thousand edges: a line drawn in one was read as an edge of the
/// model.
const PENDING_GEOMETRY: i32 = -500_000;
const PENDING_EXTERNALS: i32 = -750_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GeoId(pub i32);

impl GeoId {
    /// The protocol's convention (FreeCAD's numbering, so its adapter maps
    /// ids 1:1): -1 is the horizontal axis, -2 the vertical axis, -3 and
    /// below are external geometry.
    pub const H_AXIS: GeoId = GeoId(-1);
    pub const V_AXIS: GeoId = GeoId(-2);

    pub fn is_external(self) -> bool {
        self.0 <= -3 && self.0 > PLANES
    }

    /// The plane of a sketch in space that a relation is read on
    /// ([`Space::planes`], by its place): a relation's `third`.
    pub fn plane(index: usize) -> GeoId {
        GeoId(PLANES - index as i32)
    }

    /// Which of [`Space::planes`] this names, if it names one.
    pub fn as_plane(self) -> Option<usize> {
        (self.0 <= PLANES).then(|| (PLANES - self.0) as usize)
    }

    pub fn is_axis(self) -> bool {
        self.0 == -1 || self.0 == -2
    }

    /// Which `AddGeometry` op of its batch this names, if it is a
    /// [`pending_geo`].
    pub fn as_pending_geo(self) -> Option<usize> {
        (self.0 <= PENDING_GEOMETRY && self.0 > PENDING_EXTERNALS)
            .then(|| (PENDING_GEOMETRY - self.0) as usize)
    }

    /// Which `AddExternal` op of its batch this names, if it is a
    /// [`pending_external`] (or an id below them that no batch may hold, the
    /// app's own of the model under the sketch: no op linked it).
    pub fn as_pending_external(self) -> Option<usize> {
        (self.0 <= PENDING_EXTERNALS && self.as_plane().is_none())
            .then(|| (PENDING_EXTERNALS - self.0) as usize)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConstraintId(pub u32);

/// Which point of a geometry a constraint refers to; `None` means the
/// curve itself (an edge).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointPos {
    #[default]
    None,
    Start,
    End,
    /// Centre of circles / arcs, midpoint for lines.
    Mid,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Geometry {
    Point {
        at: Point2,
    },
    Line {
        start: Point2,
        end: Point2,
    },
    Circle {
        center: Point2,
        radius: f64,
    },
    /// Counter-clockwise from `start_angle` to `end_angle`, radians.
    Arc {
        center: Point2,
        radius: f64,
        start_angle: f64,
        end_angle: f64,
    },
    Ellipse {
        center: Point2,
        major_radius: f64,
        minor_radius: f64,
        /// Angle of the major axis, radians.
        angle: f64,
    },
    /// A piece of an ellipse (Partial Ellipse):
    /// counter-clockwise from `start_angle` to `end_angle`, each the
    /// ellipse's own parameter (the eccentric angle from its major axis:
    /// the point `center + a cos t u + b sin t v`, `u` along the major
    /// axis, `v` across), radians, as FreeCAD's ArcOfEllipse.
    EllipticalArc {
        center: Point2,
        major_radius: f64,
        minor_radius: f64,
        /// Angle of the major axis, radians.
        angle: f64,
        start_angle: f64,
        end_angle: f64,
    },
    BSpline {
        poles: Vec<Point2>,
        #[serde(default)]
        weights: Vec<f64>,
        knots: Vec<f64>,
        multiplicities: Vec<u32>,
        degree: u32,
        periodic: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeometryItem {
    pub id: GeoId,
    pub geometry: Geometry,
    pub construction: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintKind {
    Coincident,
    Horizontal,
    Vertical,
    Parallel,
    Perpendicular,
    /// Two curves touching smoothly, any two but two lines, which are
    /// `Collinear`: by their edges (wherever they touch), an end and an edge
    /// (the end on it, tangent there), two ends (joined, tangent there), or
    /// two edges and an end of one (its direction there only).
    Tangent,
    /// Two lines on one infinite line (`first`, `second`: edges).
    Collinear,
    /// Two arcs or circles about one centre (`first`, `second`: edges).
    Concentric,
    /// Equal Curvature (G2): two curves joined
    /// end to end (`first`, `second`: the ends), tangent there and their
    /// curvature equal, any two, a line only with a spline; FreeCAD's
    /// `Curvature` (the app's patch 0007). It joins and makes them tangent
    /// itself, so it takes the place of a coincident or an end-to-end
    /// tangent between those ends. Or `first` an end and `second` an edge:
    /// the end on it, tangent there and as bent as it is there.
    Curvature,
    /// Flow (G3): as `Curvature`, and its bend changing alike along the two
    /// (the curvature vector's rate by arc length the same, read the way the
    /// end runs on), so a highlight runs across without a kink. `first` a
    /// curve's end and `second` another's end or edge, in a 3D sketch or on
    /// a plane (there the signed curvature's rate): it takes the place of a
    /// tangent or an equal curvature there. A face takes none (it has no one
    /// rate), and nor does FreeCAD's engine.
    Flow,
    /// On Plane: the
    /// point or curve `first` lies on the plane `third` (one of
    /// [`Space::planes`], [`GeoId::plane`]): a point, or each point that makes
    /// the curve (a line's ends, a spline's control points, an arc's ends and
    /// centre). A 3D sketch's alone, the plane where it was when the relation
    /// was added. On a plane, malformed.
    OnPlane,
    Equal,
    /// The point `first` at the middle of the line `second` (an edge).
    Midpoint,
    /// The points `first` and `second` mirror each other about the line
    /// `third` (an edge), or about the point `third`.
    Symmetric,
    /// The point `first` on the curve `second` (an edge).
    PointOnCurve,
    /// The geometry `first` does not move.
    Fix,
    /// Distance between two points, a point and a line, or a line's length
    /// (`first` an edge, no `second`). To an arc's or circle's rim where
    /// it comes nearest (Min arc condition):
    /// `first` a point and `second` the curve (an edge), or `first` the
    /// curve and `second` a line or another arc or circle (edges); a
    /// centre is a point (`pos` mid).
    Distance,
    DistanceX,
    DistanceY,
    Radius,
    /// An arc's or circle's diameter (`first` its edge, no `second`); or
    /// the whole width about a centreline (a
    /// diameter dimension to a centreline): `first` a point (a line by its
    /// start), `second` the centreline (a line's edge), the value twice the
    /// point's distance from it.
    Diameter,
    Angle,
    /// Geometry the engine keeps for a curve, held to it (`first` it,
    /// `second` the curve), never shown as a relation: a B-spline's control
    /// point (a circle, `first.pos` mid) or knot (a point, start), which
    /// one by its order among the curve's; an ellipse's major or minor axis
    /// (a line, whichever its length fits) or a focus (a point; the one on
    /// the major axis's side first). The Ellipse tool adds an ellipse's own.
    InternalAlignment,
    /// A pattern's copy held to its original: the curve
    /// `second` (an edge) is the curve `first` (an edge, the same kind)
    /// moved along the step line `third` (an edge) `value` times its
    /// length, or turned about the step arc `third`'s centre `value` times
    /// its sweep, so the copy follows every change to the original and the
    /// step. `value` is the copy's place in the pattern (1, 2, …, negative
    /// the other way), not a dimension. Linear and Circular Sketch Pattern
    /// add them; FreeCAD's engine has no such tie and leaves the copy free.
    Pattern,
    /// Offset Entities' relation:
    /// the curve `second` (an edge) is the curve `first` (an edge) offset
    /// `|value|` mm, to the left of the way `first` runs where `value` is
    /// more than 0 (into an arc, a circle or an ellipse, which run
    /// counter-clockwise), to its right where less: a line parallel at that
    /// distance, an arc or circle about the same centre that much larger
    /// or smaller, a B-spline that far from a B-spline, an ellipse or an
    /// elliptical arc all along it (at its control points' Greville
    /// places, on its source's parameter, which an offset is fitted on).
    /// An end of `second` no other relation names stays abreast of
    /// `first`'s; one another relation names (a corner where two offsets
    /// cross) is that relation's. With `first` a point (a curve's end)
    /// `second` is the round an outside corner takes: an arc about it,
    /// `value` round, its ends square to the curves meeting there,
    /// `first`'s curve's and `third`'s (the other curve's end there). One
    /// offset is one relation, one tie a curve: each curve's `third` is the
    /// offset's first curve (an edge; a round's, its curve's), all of them
    /// `|value|` alike, which the app changes and deletes together (each
    /// keeping its sign), the first curve's tie the one dimension it shows.
    Offset,
    Other,
}

impl ConstraintKind {
    /// Dimensional constraints carry a value and are drawn as dimensions.
    pub fn is_dimensional(self) -> bool {
        matches!(
            self,
            ConstraintKind::Distance
                | ConstraintKind::DistanceX
                | ConstraintKind::DistanceY
                | ConstraintKind::Radius
                | ConstraintKind::Diameter
                | ConstraintKind::Angle
                | ConstraintKind::Offset
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GeoRef {
    pub geo: GeoId,
    #[serde(default)]
    pub pos: PointPos,
}

impl GeoRef {
    /// A sketch's point as an element of the sketch, outside it (an
    /// `ElementRef` a feature takes): a curve's start
    /// `StartN` (a point's own point too) or its end `EndN`, N the curve's
    /// id. Its curves are `GeoN`; no other point is named.
    pub fn element(self) -> Option<ElementName> {
        let name = match self.pos {
            PointPos::Start => "Start",
            PointPos::End => "End",
            _ => return None,
        };
        (self.geo.0 >= 0).then(|| ElementName(format!("{name}{}", self.geo.0)))
    }

    /// The sketch's point `element` names (`element`'s inverse).
    pub fn of_element(element: &ElementName) -> Option<GeoRef> {
        let e = element.as_str();
        let (pos, digits) = match e.strip_prefix("Start") {
            Some(d) => (PointPos::Start, d),
            None => (PointPos::End, e.strip_prefix("End")?),
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(GeoRef {
            geo: GeoId(digits.parse().ok()?),
            pos,
        })
    }
}

/// One of a relation's references, by its place: `first`, `second` or
/// `third` (an `add_constraint`'s `picked_first`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefSlot {
    #[default]
    First,
    Second,
    Third,
}

impl RefSlot {
    /// Its place among the references, from 0.
    pub fn index(self) -> usize {
        match self {
            RefSlot::First => 0,
            RefSlot::Second => 1,
            RefSlot::Third => 2,
        }
    }

    /// The slot at place `i` (from 0), if there is one.
    pub fn at(i: usize) -> Option<RefSlot> {
        [RefSlot::First, RefSlot::Second, RefSlot::Third]
            .get(i)
            .copied()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Constraint {
    pub id: ConstraintId,
    pub kind: ConstraintKind,
    pub first: GeoRef,
    #[serde(default)]
    pub second: Option<GeoRef>,
    #[serde(default)]
    pub third: Option<GeoRef>,
    /// Dimensional value: mm for distances, degrees for angles.
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub name: Option<String>,
    /// A non-driving dimension is a reference dimension (reports, does not constrain).
    #[serde(default = "default_true")]
    pub driving: bool,
    #[serde(default = "default_true")]
    pub active: bool,
    /// Where a dimension's value sits, if the user placed it; `None` lets
    /// the app choose. Relative to what it measures, so it moves with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<DimLabel>,
    /// A dimension bound to the part's variables: its expression as the
    /// user typed it (`=width/2`, `cad_core::expr`); `value` is what
    /// it comes to now, and follows the variables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expression: Option<String>,
}

impl Constraint {
    /// Whether the app shows it as a dimension: a dimensional relation,
    /// and of an offset's ties only its first curve's (its `third` the
    /// curve it ties), the one dimension an offset has.
    pub fn is_dimension(&self) -> bool {
        self.kind.is_dimensional()
            && (self.kind != ConstraintKind::Offset
                || (self.first.pos == PointPos::None
                    && self
                        .third
                        .is_some_and(|t| Some(t.geo) == self.second.map(|s| s.geo))))
    }
}

/// A dimension's label place, relative to what it measures: for a linear
/// dimension `distance` off the middle of the measured points across the
/// measuring direction and `position` along it (mm); for an angle the
/// distance from the vertex and the angle from the bisector (radians); for
/// a radius or diameter the distance from the centre and the angle from
/// the sketch's x axis (radians).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DimLabel {
    pub distance: f64,
    pub position: f64,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SolveStatus {
    #[default]
    Ok,
    Conflicting,
    Redundant,
    PartiallyRedundant,
    Malformed,
    Failed,
}

/// Solver report after any mutation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SolveReport {
    pub status: SolveStatus,
    /// Remaining degrees of freedom; 0 means fully constrained.
    pub dof: i32,
    #[serde(default)]
    pub conflicting: Vec<ConstraintId>,
    #[serde(default)]
    pub redundant: Vec<ConstraintId>,
    #[serde(default)]
    pub partially_redundant: Vec<ConstraintId>,
    #[serde(default)]
    pub malformed: Vec<ConstraintId>,
    /// Geometry that still has free parameters, for under-constrained
    /// colouring (FreeCAD `getGeometryWithDependentParameters`). `pos: none`
    /// means "some parameter of this geometry"; that is all the real kernel
    /// can say (FreeCAD 1.1.4 reports every vertex as its start point).
    /// `start` / `end` / `mid` name the free point and
    /// come only from the mock kernel today. Treat the list as per geometry.
    #[serde(default)]
    pub free: Vec<GeoRef>,
    #[serde(with = "cad_words::wire::option", default)]
    pub message: Option<cad_words::Text>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SketchState {
    pub geometry: Vec<GeometryItem>,
    pub constraints: Vec<Constraint>,
    /// External (projected) geometry, ids -3 and below.
    #[serde(default)]
    pub external: Vec<GeometryItem>,
    /// The model element each external comes from, and how, in id order:
    /// what a [`SketchOp::Restore`] puts back. One link can give several
    /// ids (an arc crossing the plane twice), each listed.
    #[serde(default)]
    pub external_links: Vec<ExternalLink>,
    /// Always sent by the engine; a state the app sends
    /// (`sketch.solve_state`) may leave it out.
    #[serde(default)]
    pub solve: SolveReport,
    /// A 3D sketch (`SketchSupport::Space`): where its curves really are.
    /// `geometry` and `external` are then these seen along some direction,
    /// from the engine straight down (the Top Plane's coordinates), in the
    /// app along the view, and only `space` is the truth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<Box<Space>>,
    /// Its entities: curves that move as one, a text or a
    /// sketch entity template put down. Their curves and points are
    /// `geometry`'s own, each entity naming its; kept in step with
    /// `geometry` as curves go and come (`cad_sketch::ops`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<SketchEntity>,
    /// The sketch entity templates its entities were put down from, each once, by [`TemplateCopy::key`]: what a copy's
    /// curves are worked out from again as its values change, so the part
    /// needs no file. One no entity uses goes.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub templates: std::collections::BTreeMap<String, TemplateCopy>,
}

/// A sketch entity template as a sketch keeps it: its
/// one sketch, its origin at 0, 0, and its variables, each text the default
/// a copy put down starts from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TemplateCopy {
    pub name: String,
    /// The template file's lasting identity and the save this was read
    /// from (its manifest's `uid` and `stamp`): which version it is.
    #[serde(default)]
    pub uid: String,
    #[serde(default)]
    pub stamp: String,
    pub state: SketchState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<TemplateVariable>,
    /// The organisation's: which of its templates and
    /// which version, so a copy can pick another; none for a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<SharedTemplate>,
    /// One the part keeps itself: `uid` is its identity
    /// among the part's, `stamp` which change of it this is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_part: bool,
    /// Each curve of `state`'s lasting tag, in its order: the same curve has
    /// the same tag in every save and version of a template, so a copy
    /// brought up to date keeps what is related to it. Empty where the
    /// engine that read it knew none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<u64>,
}

/// Which of the organisation's templates a copy is, and which version.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedTemplate {
    pub entry: String,
    pub revision: u32,
}

impl TemplateCopy {
    /// What a sketch keeps it by: the organisation's template and version,
    /// else the save it was read from.
    pub fn key(&self) -> String {
        match &self.shared {
            Some(s) => format!("{}@{}", s.entry, s.revision),
            None if self.stamp.is_empty() => self.name.clone(),
            None => self.stamp.clone(),
        }
    }
}

/// A template's variable: its name and its text as the template has it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TemplateVariable {
    pub name: String,
    pub text: String,
}

impl Geometry {
    /// An offset's round that its distance has used up: an
    /// arc of radius 0, to the bit, at the corner the curves either side of
    /// it meet at. Only the solver makes one, and it is the round again when
    /// the distance leaves it a radius. Its ends and its centre are places as
    /// any curve's; it is no curve to draw, pick, build from or write out.
    pub fn is_dot(&self) -> bool {
        matches!(self, Geometry::Arc { radius, .. } if *radius == 0.0)
    }

    /// A curve's two ends, where it has them: a line's, an arc's, an
    /// elliptical arc's, an open spline's (its first and last poles, as a
    /// clamped spline's are).
    pub fn ends(&self) -> Option<(Point2, Point2)> {
        match self {
            Geometry::Line { start, end } => Some((*start, *end)),
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => {
                let at = |a: f64| [center[0] + radius * a.cos(), center[1] + radius * a.sin()];
                Some((at(*start_angle), at(*end_angle)))
            }
            Geometry::EllipticalArc {
                center,
                major_radius,
                minor_radius,
                angle,
                start_angle,
                end_angle,
            } => {
                let (s, c) = angle.sin_cos();
                let at = |t: f64| {
                    let (x, y) = (major_radius * t.cos(), minor_radius * t.sin());
                    [center[0] + x * c - y * s, center[1] + x * s + y * c]
                };
                Some((at(*start_angle), at(*end_angle)))
            }
            Geometry::BSpline {
                poles, periodic, ..
            } if !periodic => Some((*poles.first()?, *poles.last()?)),
            _ => None,
        }
    }

    /// The curve moved by a similarity: each point through
    /// `to`, turned `rotation` degrees counter-clockwise and scaled `scale`
    /// (more than 0) as `to` does, so every kind stays its own kind exactly.
    pub fn placed(&self, to: impl Fn(Point2) -> Point2, rotation: f64, scale: f64) -> Geometry {
        let turn = rotation.to_radians();
        match self {
            Geometry::Point { at } => Geometry::Point { at: to(*at) },
            Geometry::Line { start, end } => Geometry::Line {
                start: to(*start),
                end: to(*end),
            },
            Geometry::Circle { center, radius } => Geometry::Circle {
                center: to(*center),
                radius: radius * scale,
            },
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => Geometry::Arc {
                center: to(*center),
                radius: radius * scale,
                start_angle: start_angle + turn,
                end_angle: end_angle + turn,
            },
            Geometry::Ellipse {
                center,
                major_radius,
                minor_radius,
                angle,
            } => Geometry::Ellipse {
                center: to(*center),
                major_radius: major_radius * scale,
                minor_radius: minor_radius * scale,
                angle: angle + turn,
            },
            Geometry::EllipticalArc {
                center,
                major_radius,
                minor_radius,
                angle,
                start_angle,
                end_angle,
            } => Geometry::EllipticalArc {
                center: to(*center),
                major_radius: major_radius * scale,
                minor_radius: minor_radius * scale,
                angle: angle + turn,
                start_angle: *start_angle,
                end_angle: *end_angle,
            },
            Geometry::BSpline {
                poles,
                weights,
                knots,
                multiplicities,
                degree,
                periodic,
            } => Geometry::BSpline {
                poles: poles.iter().map(|p| to(*p)).collect(),
                weights: weights.clone(),
                knots: knots.clone(),
                multiplicities: multiplicities.clone(),
                degree: *degree,
                periodic: *periodic,
            },
        }
    }
}

/// A sketch entity: curves that move as one,
/// placed by a base point. Its curves are `local` turned by `rotation`,
/// scaled by `scale` and moved to its base point, which is all of it the
/// solver moves (`cad_gcs`), so a free entity counts two degrees of
/// freedom. A template's curves, their ends and centres, and its construction
/// take relations and dimensions as any of the sketch's do, each moving the
/// entity whole; a text's take
/// none, its base point and box points do. Deleting any of its geometry
/// deletes it all; Explode Entities leaves its curves the sketch's own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SketchEntity {
    /// Its number in the sketch, from 1, never reused while it is there.
    pub id: u32,
    /// What it was made from.
    pub source: EntitySource,
    /// Degrees, counter-clockwise: its own frame's turn from the sketch's x.
    #[serde(default)]
    pub rotation: f64,
    /// Its own frame's size, 1 as made.
    #[serde(default = "default_one")]
    pub scale: f64,
    /// Its scale is the solver's to find: a point of
    /// it dragged resizes it about its base point, and a dimension between
    /// its points drives it. Off, its scale is as typed, and such a
    /// dimension can only measure.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free_scale: bool,
    /// Its curves in its own frame, the base point at 0, 0, before the turn
    /// and the scale: what [`SketchEntity::curves`] are placed from, so a
    /// sketch builds the same without what made them (a font).
    pub local: Vec<Geometry>,
    /// The box its box points are on, in its own frame: its lowest and its
    /// highest corner. A text's runs from its baseline's start to its
    /// capitals' height at the end of its last letter.
    pub bounds: [Point2; 2],
    /// Its base point, a construction point of `geometry`: where its own
    /// frame's 0, 0 is.
    pub base: GeoId,
    /// A text's box points, construction points of `geometry`: the box's
    /// corners, the middles of its sides and its centre, those not where the
    /// base point is. A template has none of its own but those of a copy
    /// placed before its curves took relations, which stay while a relation
    /// names them.
    #[serde(default)]
    pub points: Vec<EntityPoint>,
    /// Its curves, `geometry`'s, in `local`'s order.
    pub curves: Vec<GeoId>,
    /// Those of its curves, by their places in `local`, its template no
    /// longer has, kept while a relation or dimension of the sketch names
    /// them, so it is there to be put on another curve or deleted: construction, never built from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<u32>,
}

impl SketchEntity {
    /// Its curves and points.
    pub fn owns(&self, geo: GeoId) -> bool {
        self.base == geo || self.curves.contains(&geo) || self.points.iter().any(|p| p.geo == geo)
    }

    /// Where a place on its box is, in its own frame; a curve's end where
    /// that curve's end is (at the base point where the curve is gone, until
    /// the ops drop the point).
    pub fn at(&self, place: BoxPlace) -> Point2 {
        match place {
            BoxPlace::CurveEnd { curve, pos } => self
                .local
                .get(curve as usize)
                .and_then(Geometry::ends)
                .map_or(
                    [0.0, 0.0],
                    |(a, b)| if pos == PointPos::End { b } else { a },
                ),
            _ => place.on(self.bounds),
        }
    }

    /// Where one of its own frame's points is in the sketch, its base point
    /// at `base`.
    pub fn to_sketch(&self, base: Point2, p: Point2) -> Point2 {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let (x, y) = (p[0] * self.scale, p[1] * self.scale);
        [base[0] + x * cos - y * sin, base[1] + x * sin + y * cos]
    }

    /// Its curves and box points put where its base point is in `geometry`
    /// (ids as places): what the solver does after every solve, and the ops
    /// after every change to it. A base point that is not a point leaves
    /// all as it is.
    pub fn place(&self, geometry: &mut [GeometryItem]) {
        let Some(Geometry::Point { at: base }) = geometry
            .get(self.base.0.max(0) as usize)
            .filter(|_| self.base.0 >= 0)
            .map(|g| g.geometry.clone())
        else {
            return;
        };
        for (g, local) in self.curves.iter().zip(&self.local) {
            if let Some(item) = usize::try_from(g.0).ok().and_then(|i| geometry.get_mut(i)) {
                item.geometry =
                    local.placed(|p| self.to_sketch(base, p), self.rotation, self.scale);
            }
        }
        for p in &self.points {
            if let Some(item) = usize::try_from(p.geo.0)
                .ok()
                .and_then(|i| geometry.get_mut(i))
            {
                item.geometry = Geometry::Point {
                    at: self.to_sketch(base, self.at(p.place)),
                };
            }
        }
    }

    /// Its name, as a user reads it: a text's `Text1`, a template's its own.
    pub fn name(&self) -> String {
        match &self.source {
            EntitySource::Text { .. } => format!("Text{}", self.id),
            EntitySource::Template { name, .. } => name.clone(),
        }
    }
}

/// A box point of an entity: which place on its box, and its point.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntityPoint {
    pub place: BoxPlace,
    pub geo: GeoId,
}

/// A place on an entity's box: a corner, a side's middle, the centre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoxPlace {
    BottomLeft,
    Bottom,
    BottomRight,
    Right,
    TopRight,
    Top,
    TopLeft,
    Left,
    Centre,
    /// Not on the box: an end of one of a template's curves, `local[curve]`'s start or end,
    /// as some older copies have them; now the curve's own end takes the relations. Where
    /// it is is its curve's ([`SketchEntity::at`]), never the box's.
    CurveEnd {
        curve: u32,
        pos: PointPos,
    },
}

impl BoxPlace {
    pub const ALL: [BoxPlace; 9] = [
        BoxPlace::BottomLeft,
        BoxPlace::Bottom,
        BoxPlace::BottomRight,
        BoxPlace::Right,
        BoxPlace::TopRight,
        BoxPlace::Top,
        BoxPlace::TopLeft,
        BoxPlace::Left,
        BoxPlace::Centre,
    ];

    /// Where it is on a box given by its lowest and highest corner.
    pub fn on(self, [lo, hi]: [Point2; 2]) -> Point2 {
        let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        match self {
            BoxPlace::BottomLeft => lo,
            BoxPlace::Bottom => [mid[0], lo[1]],
            BoxPlace::BottomRight => [hi[0], lo[1]],
            BoxPlace::Right => [hi[0], mid[1]],
            BoxPlace::TopRight => hi,
            BoxPlace::Top => [mid[0], hi[1]],
            BoxPlace::TopLeft => [lo[0], hi[1]],
            BoxPlace::Left => [lo[0], mid[1]],
            // its curve's, which only the entity knows: `SketchEntity::at`
            BoxPlace::Centre | BoxPlace::CurveEnd { .. } => mid,
        }
    }
}

/// What a sketch entity was made from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EntitySource {
    /// Text: its words in a font, its capitals `height` mm tall.
    Text {
        words: String,
        /// The font's family, as the computer names it.
        font: String,
        /// The font's style in that family (Regular, Bold, …); empty, its
        /// regular.
        #[serde(default)]
        style: String,
        height: f64,
    },
    /// A sketch entity template put down, by its
    /// name: `key` names its copy in [`SketchState::templates`], `values`
    /// the texts typed for this one of its variables, by name (the rest at
    /// the template's).
    Template {
        name: String,
        #[serde(default)]
        key: String,
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        values: std::collections::BTreeMap<String, String>,
    },
}

fn default_one() -> f64 {
    1.0
}

/// A curve of a 3D sketch where it is, world millimetres. What is not here
/// cannot be drawn in one yet. An arc and a whole circle each carry their
/// plane: an arc's is what its three points make it, a whole circle's its
/// `normal`, as its one point on it cannot say.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SpaceShape {
    Point {
        at: Point3,
    },
    Line {
        start: Point3,
        end: Point3,
    },
    /// Not periodic: a closed curve holds its end on its start.
    BSpline {
        poles: Vec<Point3>,
        #[serde(default)]
        weights: Vec<f64>,
        knots: Vec<f64>,
        multiplicities: Vec<u32>,
        degree: u32,
    },
    /// A control point's handle (`SketchOp::ShowControlPoints`), its radius
    /// the point's weight as on a plane.
    Circle {
        center: Point3,
        radius: f64,
    },
    /// An arc of a circle, from `start` to `end` counter-clockwise seen from the
    /// tip of `normal`. Its plane is what its three points make it: `normal` says
    /// which way round it runs, and which way that plane faces where the three
    /// points cannot say (a half circle).
    Arc {
        start: Point3,
        center: Point3,
        end: Point3,
        normal: Point3,
    },
    /// A whole circle: one closed curve round `center` through
    /// `start`, where it starts and ends (its seam, the edge's vertex),
    /// counter-clockwise seen from the tip of `normal`, which is its plane: a
    /// unit, square to `start - center`. Its radius is how far `start` is.
    WholeCircle {
        start: Point3,
        center: Point3,
        normal: Point3,
    },
    /// A face of the model that relations hold to: an external only, with
    /// no shape of its own in the sketch, read from the model when solved.
    Face,
}

/// `a` less `b`.
fn minus(a: Point3, b: Point3) -> Point3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: Point3, b: Point3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: Point3, b: Point3) -> Point3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// An arc's axes in its plane, how long its radius is, and how far round it runs.
struct ArcFrame {
    center: Point3,
    u: Point3,
    v: Point3,
    radius: f64,
    sweep: f64,
}

fn arc_frame(start: Point3, center: Point3, end: Point3, normal: Point3) -> Option<ArcFrame> {
    use std::f64::consts::TAU;
    let from = minus(start, center);
    let radius = dot3(from, from).sqrt();
    if radius < 1e-12 {
        return None;
    }
    let u = from.map(|x| x / radius);
    let l = dot3(normal, normal).sqrt().max(1e-300);
    let n = normal.map(|x| x / l);
    let v = cross3(n, u);
    let to = minus(end, center);
    let sweep = dot3(to, v).atan2(dot3(to, u)).rem_euclid(TAU);
    Some(ArcFrame {
        center,
        u,
        v,
        radius,
        // a whole circle's ends coincide: no sweep at all is no arc
        sweep: if sweep < 1e-9 { TAU } else { sweep },
    })
}

/// The axes of a whole circle's plane where none is known yet, from its
/// `normal` (a unit): the world's X laid on the plane, its Y where the plane
/// faces more along X than along Y, and the second square to both.
pub fn circle_axes(normal: Point3) -> (Point3, Point3) {
    let axis = if normal[0].abs() > normal[1].abs() {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let along = dot3(axis, normal);
    let u = minus(axis, normal.map(|x| x * along));
    let l = dot3(u, u).sqrt().max(1e-300);
    let u = u.map(|x| x / l);
    (u, cross3(normal, u))
}

impl SpaceShape {
    /// A whole circle round `center` of `radius` on the plane of `normal`, its
    /// seam where [`circle_axes`] put it.
    pub fn whole_circle(center: Point3, normal: Point3, radius: f64) -> SpaceShape {
        let l = dot3(normal, normal).sqrt().max(1e-300);
        let normal = normal.map(|x| x / l);
        let (u, _) = circle_axes(normal);
        SpaceShape::WholeCircle {
            start: [
                center[0] + radius * u[0],
                center[1] + radius * u[1],
                center[2] + radius * u[2],
            ],
            center,
            normal,
        }
    }

    /// A whole circle's point a quarter round from its seam (its seam
    /// turned about its normal): with its seam and centre, its plane.
    pub fn circle_quarter(&self) -> Option<Point3> {
        let SpaceShape::WholeCircle {
            start,
            center,
            normal,
        } = self
        else {
            return None;
        };
        let l = dot3(*normal, *normal).sqrt().max(1e-300);
        let q = cross3(normal.map(|x| x / l), minus(*start, *center));
        Some([center[0] + q[0], center[1] + q[1], center[2] + q[2]])
    }

    /// A whole circle's radius.
    pub fn circle_radius(&self) -> Option<f64> {
        let SpaceShape::WholeCircle { start, center, .. } = self else {
            return None;
        };
        let d = minus(*start, *center);
        Some(dot3(d, d).sqrt())
    }

    /// The points that define it, in order: what moves when it moves. A whole
    /// circle's are its seam and its centre, its plane turned apart
    /// (`SpaceTransform::apply_to`) as an arc's way round is.
    pub fn points(&self) -> Vec<Point3> {
        match self {
            SpaceShape::Point { at } => vec![*at],
            SpaceShape::Line { start, end } => vec![*start, *end],
            SpaceShape::BSpline { poles, .. } => poles.clone(),
            SpaceShape::Circle { center, .. } => vec![*center],
            SpaceShape::Arc {
                start, center, end, ..
            } => vec![*start, *center, *end],
            SpaceShape::WholeCircle { start, center, .. } => vec![*start, *center],
            SpaceShape::Face => vec![],
        }
    }

    /// Halfway round an arc.
    pub fn arc_middle(&self) -> Option<Point3> {
        let SpaceShape::Arc {
            start,
            center,
            end,
            normal,
        } = self
        else {
            return None;
        };
        let f = arc_frame(*start, *center, *end, *normal)?;
        let (x, y) = (
            f.radius * (f.sweep / 2.0).cos(),
            f.radius * (f.sweep / 2.0).sin(),
        );
        Some([
            f.center[0] + x * f.u[0] + y * f.v[0],
            f.center[1] + x * f.u[1] + y * f.v[1],
            f.center[2] + x * f.u[2] + y * f.v[2],
        ])
    }

    /// The arc or whole circle as a rational B-spline, exactly: what a view of
    /// it, the engine's edge and its comb read where it is no circle to them (a
    /// whole circle's closed at its seam, four quarters). Anything else as it is.
    pub fn as_spline(&self) -> SpaceShape {
        if let SpaceShape::WholeCircle {
            start,
            center,
            normal,
        } = self
        {
            // an arc whose ends are one runs all the way round
            return SpaceShape::Arc {
                start: *start,
                center: *center,
                end: *start,
                normal: *normal,
            }
            .as_spline();
        }
        let SpaceShape::Arc {
            start,
            center,
            end,
            normal,
        } = self
        else {
            return self.clone();
        };
        let Some(f) = arc_frame(*start, *center, *end, *normal) else {
            return SpaceShape::Line {
                start: *start,
                end: *end,
            };
        };
        use std::f64::consts::FRAC_PI_2;
        let spans = ((f.sweep / FRAC_PI_2).ceil() as usize).clamp(1, 4);
        let step = f.sweep / spans as f64;
        let w = (step / 2.0).cos();
        let at = |a: f64, r: f64| -> Point3 {
            let (x, y) = (r * a.cos(), r * a.sin());
            [
                f.center[0] + x * f.u[0] + y * f.v[0],
                f.center[1] + x * f.u[1] + y * f.v[1],
                f.center[2] + x * f.u[2] + y * f.v[2],
            ]
        };
        let (mut poles, mut weights) = (vec![*start], vec![1.0]);
        let mut knots = vec![0.0];
        let mut multiplicities = vec![3];
        for k in 0..spans {
            let a = step * k as f64;
            poles.push(at(a + step / 2.0, f.radius / w));
            weights.push(w);
            poles.push(if k + 1 == spans {
                *end
            } else {
                at(a + step, f.radius)
            });
            weights.push(1.0);
            knots.push((k + 1) as f64 / spans as f64);
            multiplicities.push(if k + 1 == spans { 3 } else { 2 });
        }
        SpaceShape::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree: 2,
        }
    }

    /// The same curve with its defining points replaced, in [`Self::points`]'
    /// order.
    pub fn with_points(&self, points: &[Point3]) -> SpaceShape {
        let mut out = self.clone();
        match &mut out {
            SpaceShape::Point { at } => *at = points[0],
            SpaceShape::Line { start, end } => {
                *start = points[0];
                *end = points[1];
            }
            SpaceShape::BSpline { poles, .. } => poles.copy_from_slice(points),
            SpaceShape::Circle { center, .. } => *center = points[0],
            SpaceShape::Arc {
                start,
                center,
                end,
                normal,
            } => {
                *start = points[0];
                *center = points[1];
                *end = points[2];
                // its plane where its points now put it, facing as it did;
                // at a half circle, or within a sine of 1e-6 of one (the
                // solver's `HALF_CIRCLE`), they cannot say it, their cross
                // product the noise in them, and it keeps its facing as it
                // was: laid anew it took the solve's noise, and a slot's two
                // half circles, no longer facing alike, held its lines square
                // to two planes
                let from = minus(*start, *center);
                let across = cross3(from, minus(*end, *center));
                let l = dot3(across, across).sqrt();
                if l > 1e-6 * dot3(from, from) {
                    let way = if dot3(across, *normal) < 0.0 {
                        -1.0
                    } else {
                        1.0
                    };
                    *normal = across.map(|x| way * x / l);
                }
            }
            SpaceShape::WholeCircle {
                start,
                center,
                normal,
            } => {
                *start = points[0];
                *center = points[1];
                // its plane as near as it was, through where its seam now is
                let r = minus(*start, *center);
                let rr = dot3(r, r);
                if rr > 1e-18 {
                    let off = dot3(*normal, r) / rr;
                    let n = minus(*normal, r.map(|x| x * off));
                    let l = dot3(n, n).sqrt();
                    if l > 1e-9 {
                        *normal = n.map(|x| x / l);
                    }
                }
            }
            SpaceShape::Face => {}
        }
        out
    }

    /// As a sketch sees it through `to`: a parallel view of a B-spline is the
    /// B-spline of its control points seen.
    pub fn seen(&self, to: impl Fn(Point3) -> Point2 + Copy) -> Geometry {
        match self {
            SpaceShape::Point { at } => Geometry::Point { at: to(*at) },
            SpaceShape::Line { start, end } => Geometry::Line {
                start: to(*start),
                end: to(*end),
            },
            SpaceShape::BSpline {
                poles,
                weights,
                knots,
                multiplicities,
                degree,
            } => Geometry::BSpline {
                poles: poles.iter().map(|p| to(*p)).collect(),
                weights: weights.clone(),
                knots: knots.clone(),
                multiplicities: multiplicities.clone(),
                degree: *degree,
                periodic: false,
            },
            SpaceShape::Circle { center, radius } => Geometry::Circle {
                center: to(*center),
                radius: *radius,
            },
            // an arc seen square on from its front, as a sketch's arc, its
            // radius and centre there to dimension; else what it looks like
            SpaceShape::Arc {
                start,
                center,
                end,
                normal,
            } => {
                let square_on = arc_frame(*start, *center, *end, *normal).and_then(|f| {
                    let c = to(f.center);
                    let by = |d: Point3, r: f64| {
                        let q = to([
                            f.center[0] + r * d[0],
                            f.center[1] + r * d[1],
                            f.center[2] + r * d[2],
                        ]);
                        [q[0] - c[0], q[1] - c[1]]
                    };
                    let (a, b) = (by(f.u, f.radius), by(f.v, f.radius));
                    let (la, lb) = (a[0].hypot(a[1]), b[0].hypot(b[1]));
                    let dot = a[0] * b[0] + a[1] * b[1];
                    let front = a[0] * b[1] - a[1] * b[0] > 0.0;
                    let same = (la - lb).abs() < 1e-6 * la.max(1e-9) && dot.abs() < 1e-6 * la * lb;
                    (front && same).then(|| {
                        let from = a[1].atan2(a[0]);
                        Geometry::Arc {
                            center: c,
                            radius: la,
                            start_angle: from,
                            end_angle: from + f.sweep,
                        }
                    })
                });
                square_on.unwrap_or_else(|| self.as_spline().seen(to))
            }
            // a whole circle seen square on, from either side, as a sketch's
            // circle, its radius and centre there to dimension; else what it
            // looks like
            SpaceShape::WholeCircle {
                start,
                center,
                normal,
            } => {
                let square_on = arc_frame(*start, *center, *start, *normal).and_then(|f| {
                    let c = to(f.center);
                    let by = |d: Point3, r: f64| {
                        let q = to([
                            f.center[0] + r * d[0],
                            f.center[1] + r * d[1],
                            f.center[2] + r * d[2],
                        ]);
                        [q[0] - c[0], q[1] - c[1]]
                    };
                    let (a, b) = (by(f.u, f.radius), by(f.v, f.radius));
                    let (la, lb) = (a[0].hypot(a[1]), b[0].hypot(b[1]));
                    let dot = a[0] * b[0] + a[1] * b[1];
                    let same = (la - lb).abs() < 1e-6 * la.max(1e-9) && dot.abs() < 1e-6 * la * lb;
                    same.then_some(Geometry::Circle {
                        center: c,
                        radius: la,
                    })
                });
                square_on.unwrap_or_else(|| self.as_spline().seen(to))
            }
            // nothing to see of it: a point no one snaps to, where it reads
            SpaceShape::Face => Geometry::Point { at: to([0.0; 3]) },
        }
    }

    /// Straight down: the Top Plane's coordinates, as the engine keeps the
    /// sketch's own `geometry`.
    pub fn top(&self) -> Geometry {
        self.seen(|p| [p[0], p[1]])
    }

    /// A curve of a sketch seen straight down, at height `z`: what a tool
    /// makes on the Top Plane.
    pub fn of_top(g: &Geometry, z: f64) -> Option<SpaceShape> {
        let up = |p: &Point2| [p[0], p[1], z];
        Some(match g {
            Geometry::Point { at } => SpaceShape::Point { at: up(at) },
            Geometry::Line { start, end } => SpaceShape::Line {
                start: up(start),
                end: up(end),
            },
            Geometry::BSpline {
                poles,
                weights,
                knots,
                multiplicities,
                degree,
                ..
            } => SpaceShape::BSpline {
                poles: poles.iter().map(up).collect(),
                weights: weights.clone(),
                knots: knots.clone(),
                multiplicities: multiplicities.clone(),
                degree: *degree,
            },
            Geometry::Circle { center, radius } => SpaceShape::Circle {
                center: up(center),
                radius: *radius,
            },
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => SpaceShape::Arc {
                start: [
                    center[0] + radius * start_angle.cos(),
                    center[1] + radius * start_angle.sin(),
                    z,
                ],
                center: up(center),
                end: [
                    center[0] + radius * end_angle.cos(),
                    center[1] + radius * end_angle.sin(),
                    z,
                ],
                normal: [0.0, 0.0, 1.0],
            },
            _ => return None,
        })
    }
}

/// A plane a 3D sketch's relation is read on: the plane the view was normal to
/// when it was added. Horizontal, Vertical and dimensions mean nothing in space
/// without one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpacePlane {
    /// The reference plane it is, which it then follows; none for the
    /// plane of a face, kept where it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<ObjectName>,
    /// What it is called where it is named to the user.
    pub label: String,
    /// `[origin, x, y, normal]`.
    pub frame: [Point3; 4],
}

impl SpacePlane {
    /// Whether two are one plane: the same frame, near enough.
    pub fn same(&self, other: &SpacePlane) -> bool {
        self.frame
            .iter()
            .flatten()
            .zip(other.frame.iter().flatten())
            .all(|(a, b)| (a - b).abs() < 1e-9)
    }
}

/// What makes a [`SketchState`] a 3D sketch, by the same positions as its
/// lists.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Space {
    pub geometry: Vec<SpaceShape>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub external: Vec<SpaceShape>,
    /// The planes its relations are read on ([`GeoId::plane`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planes: Vec<SpacePlane>,
    /// Every relation as the engine holds it, with the plane it is read on, in
    /// what a view of the sketch shows, whose `constraints` are the same with no
    /// plane named, and so what it sends back has them all. Empty in what the
    /// engine holds, where `constraints` are all of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<Constraint>,
    /// Which of its curves are joined (Freeform's Join, curves end to end
    /// that are one curve, selected, listed, picked and built as one): a
    /// number per curve in `geometry`'s order, the curves of one number
    /// joined, 0 none; shorter than `geometry` where the rest are none, empty
    /// where none are. Kept in step with `geometry` as curves go and come
    /// (`cad_sketch::ops`), so a curve deleted leaves its join, and a join
    /// whose curves no longer meet parts into the runs they make.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joined: Vec<u32>,
    /// The plane each curve was drawn on, by its normal: the plane the view was normal to as it was
    /// drawn, else the view's own direction then; turned with the curve. What
    /// an extrude of one line, or of curves in no one plane, goes along unasked
    /// (`cad_core::frame::curves_lie_drawn`). One per curve in
    /// `geometry`'s order, none where it is not known (a curve made before it
    /// was kept, a bridge); shorter than `geometry` where the rest are none,
    /// empty where none is known. Kept in step as `joined` is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drawn: Vec<Option<Point3>>,
}

impl Space {
    /// The normal of the plane curve `geo` was drawn on, where it is known.
    pub fn drawn_on(&self, geo: GeoId) -> Option<Point3> {
        let i = usize::try_from(geo.0).ok()?;
        self.drawn.get(i).copied().flatten()
    }

    /// The curves joined with curve `geo` (it among them), or none where it
    /// is joined to nothing.
    pub fn joined_with(&self, geo: GeoId) -> Vec<GeoId> {
        let Ok(i) = usize::try_from(geo.0) else {
            return vec![];
        };
        match self.joined.get(i) {
            Some(&n) if n != 0 => self
                .joined
                .iter()
                .enumerate()
                .filter(|(_, m)| **m == n)
                .map(|(k, _)| GeoId(k as i32))
                .collect(),
            _ => vec![],
        }
    }
}

/// What an external of a sketch is of the model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalLink {
    pub object: ObjectName,
    pub element: ElementName,
    #[serde(default)]
    pub mode: ExternalMode,
    /// What it comes from is gone from the model, or no longer crosses
    /// the plane: the engine keeps the external where it
    /// was, and what holds to it holds to nothing real. The sketch then
    /// says "missing geometry".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
}

impl ExternalLink {
    pub fn projected(source: &ElementRef) -> Self {
        Self {
            object: source.object.clone(),
            element: source.element.clone(),
            mode: ExternalMode::Projection,
            missing: false,
        }
    }

    /// Whether it projects `source` (Project Geometry has brought it in);
    /// a link the model lost projects nothing.
    pub fn projects(&self, source: &ElementRef) -> bool {
        self.object == source.object
            && self.element == source.element
            && self.mode != ExternalMode::Intersection
            && !self.missing
    }
}

/// How a linked element comes into a sketch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalMode {
    /// Projected onto the sketch plane (Project Geometry).
    #[default]
    Projection,
    /// Where it crosses the sketch plane: a face or a surface gives
    /// curves (Intersection Curve), an edge points (Pierce).
    Intersection,
    /// Both, from one link.
    Both,
}

impl SketchState {
    pub fn fully_constrained(&self) -> bool {
        self.solve.status == SolveStatus::Ok && self.solve.dof == 0
    }
}

/// Mutations batched into `sketch.apply` (and `sketch.solve_state`, which
/// refuses the ones that link the model: `add_external`, `project`,
/// `intersect`, `pierce`, `delete_external`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SketchOp {
    AddGeometry {
        geometry: Geometry,
        #[serde(default)]
        construction: bool,
    },
    /// A curve of a 3D sketch, where it is: its `pending_geo` as an
    /// [`Self::AddGeometry`]'s, whose place in the batch it takes.
    AddSpace {
        shape: SpaceShape,
        #[serde(default)]
        construction: bool,
    },
    /// A 3D sketch's curve's new place ([`Self::SetGeometry`]'s).
    SetSpace {
        geo: GeoId,
        shape: SpaceShape,
    },
    /// The relations after it in the batch that need a plane (Horizontal,
    /// Vertical, dimensions) are read on this one; `None`, in space, which
    /// only a length and an angle can be.
    OnPlane {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plane: Option<SpacePlane>,
    },
    /// A 3D sketch's curves joined, one curve: with what
    /// each was joined to already, all one join, parted into the runs end to
    /// end it makes.
    Join {
        geos: Vec<GeoId>,
    },
    /// The joins of a 3D sketch's curves parted, every curve of each.
    Unjoin {
        geos: Vec<GeoId>,
    },
    /// Puts a sketch entity down ([`SketchEntity`]): its
    /// base point at `at`, a text's box points, and its curves placed from
    /// `local`, the next free number its id. Its curves are the batch's
    /// geometry after its points: the base point first, then a text's box
    /// points in [`BoxPlace::ALL`]'s order, then the curves.
    AddEntity {
        source: EntitySource,
        local: Vec<Geometry>,
        bounds: [Point2; 2],
        at: Point2,
        #[serde(default)]
        rotation: f64,
        #[serde(default = "default_one")]
        scale: f64,
        /// Its scale the solver's ([`SketchEntity::free_scale`]).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        free_scale: bool,
        /// A template's copy, kept by the sketch under its key unless it
        /// has it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copy: Option<Box<TemplateCopy>>,
        /// Which of `local` are construction, by their places in it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        construction: Vec<u32>,
    },
    /// Changes a sketch entity: what is given replaces what it had, its
    /// curves are placed again from its base point where that is, and its
    /// points stay, with their relations. Each of new `local` curves takes the
    /// place of one it had, whose relations stay with it: the one `was` names,
    /// without `was` the one at its place in `local` where that is the same
    /// kind of curve. One that takes no curve's place is new geometry, and one
    /// whose place is not taken goes, its relations with it.
    SetEntity {
        id: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<EntitySource>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        local: Option<Vec<Geometry>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bounds: Option<[Point2; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotation: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<f64>,
        /// Its scale the solver's, or as typed ([`SketchEntity::free_scale`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        free_scale: Option<bool>,
        /// The copy a new template `source` names, kept by the sketch under
        /// its key unless it has it (another version).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copy: Option<Box<TemplateCopy>>,
        /// Which of `local` are construction, by their places in it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        construction: Vec<u32>,
        /// Per curve of `local`, the one it had that it takes the place of, by
        /// its place in what `local` was.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        was: Option<Vec<Option<u32>>>,
    },
    /// Explode Entities: the entity's curves become the sketch's own, free,
    /// each end held Coincident to the ends it meets; its base point and box
    /// points go, with their relations.
    ExplodeEntity {
        id: u32,
    },
    /// The plane a 3D sketch's curves were drawn on, by its normal
    /// ([`Space::drawn`]); `None`, not known. A curve made
    /// in the batch by its `pending_geo`.
    Drawn {
        geos: Vec<GeoId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        normal: Option<Point3>,
    },
    /// Deletes a curve with the relations on it, and what the engine holds
    /// to it (a spline's control points and knots, an ellipse's axes and
    /// foci); what follows renumbers.
    DeleteGeometry {
        geo: GeoId,
    },
    SetConstruction {
        geo: GeoId,
        construction: bool,
    },
    AddConstraint {
        kind: ConstraintKind,
        first: GeoRef,
        #[serde(default)]
        second: Option<GeoRef>,
        #[serde(default)]
        third: Option<GeoRef>,
        #[serde(default)]
        value: Option<f64>,
        #[serde(default = "default_true")]
        driving: bool,
        /// A relation the user adds between what they picked (the
        /// relation command, not a tool's inference): which of its
        /// references they picked first. That one stays put and the rest
        /// turns or slides to meet the relation, keeping its lengths and
        /// radii where it can. Absent, the relation is solved as any edit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        picked_first: Option<RefSlot>,
    },
    DeleteConstraint {
        constraint: ConstraintId,
    },
    SetDatum {
        constraint: ConstraintId,
        value: f64,
    },
    SetDriving {
        constraint: ConstraintId,
        driving: bool,
    },
    /// Binds a dimension to an expression of the part's variables
    /// (`=width/2`), or with `None` unbinds it, keeping its value. The
    /// engine evaluates it and keeps the dimension following it.
    SetExpression {
        constraint: ConstraintId,
        #[serde(default)]
        expression: Option<String>,
    },
    /// Places a dimension's value ([`Constraint::label`]). Kept with the
    /// sketch, so it is where the user left it next time.
    SetLabel {
        constraint: ConstraintId,
        label: DimLabel,
    },
    /// Trim (trim to closest): the piece of curve `geo`
    /// between the crossings round `at` goes: the whole curve when nothing
    /// crosses it, an end piece (the end moves to the crossing, held on
    /// the curve that crosses there), or a middle piece (the curve splits
    /// in two, the new piece last). Relations on what went go.
    Trim {
        geo: GeoId,
        at: Point2,
    },
    /// Split Entities: curve `geo` cut in two
    /// at its point nearest `at`. The piece up to it keeps the id; the
    /// piece from it is new, last, joined to it end to end (two lines
    /// tangent there, so in line; two arcs, or two elliptical arcs, about
    /// one centre), what held the old end holding its end, and a line's
    /// length dimension measuring the two together (FreeCAD's split, 26.3).
    /// A circle or an ellipse opens there into one arc instead.
    Split {
        geo: GeoId,
        at: Point2,
    },
    /// Extend: the end `pos` of curve `geo` carried on to `to`, a point on
    /// its line or circle beyond that end.
    Extend {
        geo: GeoId,
        to: Point2,
        pos: PointPos,
    },
    /// Sketch Fillet at a corner: `first` and `second` are the ends of two
    /// curves meeting there; each is cut back and an arc of `radius` joins
    /// them, tangent to both. With `chamfer`, a straight line `radius`
    /// back along each instead. A corner of two construction curves is
    /// filleted in construction.
    Fillet {
        first: GeoRef,
        second: GeoRef,
        radius: f64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        chamfer: bool,
    },
    /// A curve's new shape, the same kind of curve (Move, Rotate and Scale
    /// Entities): its id, construction and relations stay, and the solver
    /// then holds them.
    SetGeometry {
        geo: GeoId,
        geometry: Geometry,
    },
    /// Replaces the sketch's whole geometry and constraint lists, in one op:
    /// in-sketch undo and redo send a previous [`SketchState`]'s lists back
    /// verbatim. Ids come from list order (the `id` fields are ignored);
    /// construction flags, values, `driving`, `active`, labels and names are kept.
    /// Geometry is restored where it was, so nothing moves unless the lists
    /// disagree with each other.
    Restore {
        geometry: Vec<GeometryItem>,
        constraints: Vec<Constraint>,
        /// The external links to have, in order ([`SketchState::external_links`],
        /// one entry per id: the engine links each run of equal entries
        /// once); `None` leaves them as they are.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        external: Option<Vec<ExternalLink>>,
        /// A 3D sketch's curves and planes to have ([`SketchState::space`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        space: Option<Box<Space>>,
        /// The entities to have ([`SketchState::entities`]); `None`, those
        /// there are kept.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entities: Option<Vec<SketchEntity>>,
        /// The templates' copies to have ([`SketchState::templates`]);
        /// `None`, those there are kept.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        templates: Option<std::collections::BTreeMap<String, TemplateCopy>>,
    },
    /// Project Geometry: links a model element (a vertex, an edge, or a
    /// face's edges) into the sketch as external geometry, projected onto
    /// its plane. On the part it means the part's shape before the sketch
    /// (nothing after the sketch can be referred to), as a feature's
    /// `ElementRef` does. An element already linked is not linked twice.
    /// Constraints in the same batch refer to it through
    /// [`pending_external`] (a face: its first edge).
    AddExternal {
        object: ObjectName,
        element: ElementName,
    },
    /// Project Geometry: projects a model element as [`Self::AddExternal`]
    /// does, then adds construction geometry on top of each projection,
    /// held to it so it is fully defined and follows the model (Convert
    /// Entities, "On Edge"). The copies are the sketch's own: they
    /// delete, change to profile geometry and take relations like any
    /// geometry; their ids are in `new_geometry`. A projection a
    /// construction curve of the sketch lies on already gets no second copy.
    Project {
        object: ObjectName,
        element: ElementName,
    },
    /// Intersection Curve: links where the model crosses the
    /// sketch plane, `element` a face, or empty for every face of `object`
    /// (a body, a surface) that crosses it, and adds the sketch's own
    /// geometry on each crossing, held to it (as [`Self::Project`]'s, but
    /// profile geometry, not construction); their ids are in
    /// `new_geometry`. A crossing no simpler than a B-spline comes as a
    /// B-spline with its ends held. Refused when nothing crosses.
    Intersect {
        object: ObjectName,
        element: ElementName,
    },
    /// Pierce: holds a point of the sketch (`point`: an end, a
    /// centre or a point) where an edge of the model or of another sketch
    /// crosses the sketch plane, the crossing nearest it. The constraint is
    /// in `new_constraints`. Refused when the edge does not cross.
    Pierce {
        point: GeoRef,
        object: ObjectName,
        element: ElementName,
    },
    /// A B-spline's control points as geometry of the sketch, held to the
    /// curve, so they drag and take dimensions (the Bezier tool): a
    /// construction circle centred on each control point and a point at
    /// each end, with `internal_alignment` constraints the engine manages
    /// (FreeCAD's internal geometry); then its control polygon, a
    /// construction line along each leg held by `coincident` to the two
    /// centres, to take relations as any line. On a curve
    /// shown already, only the legs it lacks. `geo` may be a pending id of
    /// the batch.
    ShowControlPoints {
        geo: GeoId,
    },
    /// Holds B-spline `copy` as the mirror of B-spline `original` about
    /// the line `axis` (Mirror's copy, live): each shows
    /// its control points where it does not (as `ShowControlPoints`), and
    /// each control point of the copy's is held symmetric about `axis` to
    /// the original's of the same place (its circle's centre, `pos:
    /// mid`). `copy` may be a pending id of the batch, `axis` a pending
    /// external.
    HoldMirror {
        original: GeoId,
        copy: GeoId,
        axis: GeoId,
    },
    /// Unlinks an external (its id, -3 and below); the externals after it
    /// renumber, and the constraints on it go.
    DeleteExternal {
        geo: GeoId,
    },
    /// Geometry added by a tool in a batch can be referenced by constraints in
    /// the same batch through [`pending_geo`]; the kernel rewrites them.
    /// (`index` is the position of the `AddGeometry` op within the batch.)
    Placeholder,
}

/// Id that refers to the `index`-th `AddGeometry` op of the current batch.
pub fn pending_geo(index: usize) -> GeoId {
    GeoId(PENDING_GEOMETRY - index as i32)
}

/// Id that refers to the external the `index`-th `AddExternal` op of the
/// current batch linked.
pub fn pending_external(index: usize) -> GeoId {
    GeoId(PENDING_EXTERNALS - index as i32)
}

/// The model under a sketch, projected into it (`sketch.underlay`): what
/// drawing snaps to and Project Geometry picks from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnderlayItem {
    /// The element it projects, to link with [`SketchOp::AddExternal`].
    pub source: ElementRef,
    /// In sketch coordinates; a vertex is a point.
    pub geometry: Geometry,
    /// It lies in the sketch plane (an edge of the face the sketch is on),
    /// not just projects onto it.
    #[serde(default)]
    pub in_plane: bool,
    /// A curve off the plane that crosses it, points of it on both sides:
    /// what Pierce holds a point to, so it is offered only where it can be
    /// (one that only ends on the plane or touches it does not).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crosses: bool,
    /// Under a 3D sketch: where it really is. `geometry` is then the Top
    /// Plane's, and what a view of it sees comes from this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<SpaceShape>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_json_is_tagged() {
        let g = Geometry::Line {
            start: [0.0, 0.0],
            end: [10.0, 0.0],
        };
        assert_eq!(
            serde_json::to_string(&g).unwrap(),
            r#"{"type":"line","start":[0.0,0.0],"end":[10.0,0.0]}"#
        );
    }

    #[test]
    fn a_sketch_point_is_named_by_its_curve_and_end() {
        let end = GeoRef {
            geo: GeoId(3),
            pos: PointPos::End,
        };
        let name = end.element().unwrap();
        assert_eq!(name.as_str(), "End3");
        assert_eq!(GeoRef::of_element(&name), Some(end));
        assert_eq!(
            GeoRef::of_element(&ElementName("Start0".into())).map(|r| (r.geo, r.pos)),
            Some((GeoId(0), PointPos::Start))
        );
        for other in ["Geo3", "Edge3", "End", "End+3", "Endless", "Vertex1"] {
            assert_eq!(
                GeoRef::of_element(&ElementName(other.into())),
                None,
                "{other}"
            );
        }
        // a centre, the curve itself and the axes have no such name
        let mid = GeoRef {
            pos: PointPos::Mid,
            ..end
        };
        assert_eq!(mid.element(), None);
        let axis = GeoRef {
            geo: GeoId::H_AXIS,
            pos: PointPos::Start,
        };
        assert_eq!(axis.element(), None);
    }

    #[test]
    fn constraint_defaults() {
        let c: Constraint = serde_json::from_str(
            r#"{"id":3,"kind":"coincident","first":{"geo":0,"pos":"end"},"second":{"geo":1,"pos":"start"}}"#,
        )
        .unwrap();
        assert!(c.driving);
        assert!(c.active);
        assert_eq!(c.second.unwrap().geo, GeoId(1));
        assert!(!c.kind.is_dimensional());
    }

    #[test]
    fn restore_op_json() {
        let op = SketchOp::Restore {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Point { at: [1.0, 2.0] },
                construction: true,
            }],
            constraints: vec![],
            external: None,
            space: None,
            entities: Default::default(),
            templates: None,
        };
        let json = serde_json::to_string(&op).unwrap();
        assert_eq!(
            json,
            r#"{"op":"restore","geometry":[{"id":0,"geometry":{"type":"point","at":[1.0,2.0]},"construction":true}],"constraints":[]}"#
        );
        assert_eq!(serde_json::from_str::<SketchOp>(&json).unwrap(), op);
    }

    #[test]
    fn add_external_json() {
        let op = SketchOp::AddExternal {
            object: "Pad".into(),
            element: cad_core::ids::ElementName::new(cad_core::ids::ElementKind::Face, 6),
        };
        let json = serde_json::to_string(&op).unwrap();
        assert_eq!(
            json,
            r#"{"op":"add_external","object":"Pad","element":"Face6"}"#
        );
        assert_eq!(serde_json::from_str::<SketchOp>(&json).unwrap(), op);
    }

    /// `missing` is said only when true: a link the engine
    /// still has reads as before.
    #[test]
    fn external_link_says_missing_only_when_it_is() {
        let link: ExternalLink = serde_json::from_str(
            r#"{"object":"Pad","element":"Edge2","mode":"intersection","missing":true}"#,
        )
        .unwrap();
        assert!(link.missing);
        let kept = ExternalLink {
            missing: false,
            ..link
        };
        assert_eq!(
            serde_json::to_string(&kept).unwrap(),
            r#"{"object":"Pad","element":"Edge2","mode":"intersection"}"#
        );
        let old: ExternalLink =
            serde_json::from_str(r#"{"object":"Pad","element":"Edge2"}"#).unwrap();
        assert!(!old.missing);
    }

    #[test]
    fn set_label_json_and_unplaced_constraints() {
        let op = SketchOp::SetLabel {
            constraint: ConstraintId(3),
            label: DimLabel {
                distance: -6.5,
                position: 1.25,
            },
        };
        let json = serde_json::to_string(&op).unwrap();
        assert_eq!(
            json,
            r#"{"op":"set_label","constraint":3,"label":{"distance":-6.5,"position":1.25}}"#
        );
        assert_eq!(serde_json::from_str::<SketchOp>(&json).unwrap(), op);
        let c: Constraint = serde_json::from_str(
            r#"{"id":0,"kind":"distance","first":{"geo":0,"pos":"none"},"value":10.0}"#,
        )
        .unwrap();
        assert_eq!(c.label, None, "no label: the app places it");
    }

    #[test]
    fn pending_ids_are_distinct_from_real_ones() {
        assert!(pending_geo(0).0 < -2);
        assert!(!pending_geo(0).is_axis());
        // each named by its own place in the batch, and by nothing else
        for i in [0, 999, 100_000] {
            assert_eq!(pending_geo(i).as_pending_geo(), Some(i));
            assert_eq!(pending_geo(i).as_pending_external(), None);
            assert_eq!(pending_external(i).as_pending_external(), Some(i));
            assert_eq!(pending_external(i).as_pending_geo(), None);
        }
        // the externals of a sketch that links a big part's every edge are
        // no batch's
        for k in [0, 997, 1_997, 9_997, 100_000] {
            assert_eq!(GeoId(-3 - k).as_pending_geo(), None);
            assert_eq!(GeoId(-3 - k).as_pending_external(), None);
        }
        assert_eq!(GeoId::plane(0).as_pending_external(), None);
    }
}
