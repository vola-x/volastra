//! The attacher: where a reference plane, axis
//! or point goes from what it is placed by.
//!
//! FreeCAD's attacher is one switch over 57 modes (Attacher.cpp:1449-2403)
//! that takes what it is given in any order and of any kind, reads a
//! reference's role from its position (a TangentPlane through the vertex or
//! in the face, by which comes first), takes a plane or a face where an
//! O-mode wants a vertex and gives nonsense, has no mode for a plane midway
//! between two, and on a failure keeps the old placement
//! (positionBySupport's catch). Here it is a table: each method the app
//! offers is a reference signature (how many references, of which kinds, in
//! which roles, in any order where the roles say which is which) and a mode
//! of FreeCAD's arithmetic (`cad_occt::attach`, its code ported so a frame
//! comes out as FreeCAD's), each frame's convention said below; references
//! that do not fit are refused in the method's words, and a placement that
//! cannot be had fails, saying why.
//!
//! | method | references (roles) | mode | frame |
//! |---|---|---|---|
//! | plane `offset` | a plane | FlatFace, moved `value` along its z | z out of the face, origin the object's projected, x by the legacy rule |
//! | `parallel_through` | a point, a plane | TangentPlane, the point first, its axes `offset`'s ([`along_its_plane`]) | through the point, x, y and z those an offset plane from the same plane has; one made before that changed, x against the plane's u ([`ParallelAxes`]) |
//! | `three_points` | three points, in order | ThreePointsPlane | at their centroid, z (p1-p0)x(p2-p0), y up where it can be |
//! | `line_and_point` | a straight line, a point | ThreePointsPlane | the line's ends and the point |
//! | `normal_to_curve` | a curve, a point on it or none | NormalToEdge reversed | z along the curve at the point (else its start) |
//! | `tangent` | a curved face, a point | TangentPlane, the face first | at the point projected onto the face |
//! | `angle` | a plane, a straight line in it | OXY (a face) or OZX (a plane object), turned `value`° about x | x along the line from its start |
//! | `mid_plane` | two planes, in order | The app's: FlatFace on the second moved half way to the first; two that meet, their bisector | z the second's |
//! | axis `two_planes` | two planes, in order | IntersectionLine | z along their line, origin the first's object's projected onto it |
//! | `line` | a straight line | TwoPointLine | z from its first end to its last, origin the object's projected |
//! | `cylinder` | a round face or a circle | AxisOfCurvature (a face's first circle) | at the centre, z the circle's axis |
//! | `two_points` | two points, in order | TwoPointLine | z from the first to the second |
//! | point `vertex` | a point | Vertex; ObjectOrigin of a point object | the world's axes |
//! | `arc_centre` | a circle or an arc | CenterOfCurvature | at its centre |
//! | `face_centre` | a face | CenterOfMass | at its centre of area |

use crate::sketch::Plane;
use cad_occt::Shape;
use cad_occt::attach::{Attachment, Mode, Placement};
use cad_words::features::attach as words;
use serde::{Deserialize, Serialize};

/// Where an attachment puts what it places: an origin and three unit axes
/// (FreeCAD's placement). A plane's normal, an axis's direction, is its z.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub origin: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
    pub z: [f64; 3],
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let n = norm(a);
    (n.is_finite() && n > 1e-12).then(|| scale(a, 1.0 / n))
}

/// OCCT's Precision::Confusion and its square.
const CONFUSION: f64 = 1e-7;
const SQUARE_CONFUSION: f64 = 1e-14;

impl Frame {
    /// The world's frame.
    pub const WORLD: Frame = Frame {
        origin: [0.0; 3],
        x: [1.0, 0.0, 0.0],
        y: [0.0, 1.0, 0.0],
        z: [0.0, 0.0, 1.0],
    };

    /// As the attacher takes a placement: origin, x, y, z.
    pub fn placement(&self) -> Placement {
        let mut p = [0.0; 12];
        for (k, v) in [self.origin, self.x, self.y, self.z].iter().enumerate() {
            p[3 * k..3 * k + 3].copy_from_slice(v);
        }
        p
    }

    fn of(f: cad_occt::attach::AttachFrame) -> Frame {
        Frame {
            origin: f.origin,
            x: f.x,
            y: f.y,
            z: f.z,
        }
    }

    /// The frame `z` mm along its own z (FreeCAD's `plm *
    /// Placement((0, 0, z), 1)`: an offset plane's AttachmentOffset).
    pub fn moved(&self, z: f64) -> Frame {
        Frame {
            origin: add(self.origin, scale(self.z, z)),
            ..*self
        }
    }

    /// The frame turned `degrees` about its own x (FreeCAD's `plm *
    /// Placement(0, Rotation(Vector(1, 0, 0), degrees))`: a plane at an
    /// angle's AttachmentOffset).
    pub fn turned(&self, degrees: f64) -> Frame {
        let (s, c) = degrees.to_radians().sin_cos();
        Frame {
            origin: self.origin,
            x: self.x,
            y: add(scale(self.y, c), scale(self.z, s)),
            z: add(scale(self.y, -s), scale(self.z, c)),
        }
    }

    /// As a sketch's plane: a sketch on a plane is placed by its frame.
    pub fn plane(&self) -> Plane {
        Plane {
            origin: self.origin,
            x_axis: self.x,
            y_axis: self.y,
            normal: self.z,
        }
    }

    /// Whether every number is one.
    pub fn is_finite(&self) -> bool {
        [self.origin, self.x, self.y, self.z]
            .iter()
            .flatten()
            .all(|v| v.is_finite())
    }
}

/// How a reference plane is placed, most used first; its choice's id in the Plane tool's call is its
/// snake-case name (`cad_tools::PLANE`).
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

/// Which way a plane Parallel Through a Point is set out in its plane: what [`crate::Datum::axes`] keeps of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParallelAxes {
    /// As the plane it is parallel to: x, y and normal those an offset plane
    /// from it has.
    Along,
    /// x against the plane's u, as FreeCAD's TangentPlane has it: x and y
    /// both turned round, so a sketch on it opens upside down. Planes made
    /// before that changed are so and stay so, or what is drawn on them
    /// would move.
    Against,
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

/// How a reference plane, axis or point is placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "method", rename_all = "snake_case")]
pub enum Method {
    Plane(PlaneMethod),
    Axis(AxisMethod),
    Point(PointMethod),
}

/// How the attacher takes a reference: its shape, or an object that has
/// none of its own but is drawn endless (FreeCAD's datumShape).
#[derive(Clone, Debug)]
pub enum Given {
    /// A face, an edge or a vertex (of a body, or a sketch's curve or
    /// point), in the world.
    Shape(Shape),
    /// A plane object: the endless plane through its origin, square to its
    /// z.
    Plane,
    /// An axis object: the endless line along `base` of its own frame (an
    /// origin axis's x, a reference axis's z).
    Line { base: [f64; 3] },
    /// A point object: its origin.
    Point,
}

/// What a reference is, as the table reads its kind.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A plane object (one of the standard planes, a reference plane);
    /// `axis` the line its angle turns from (the kernel's): a standard
    /// plane's origin axis, each running its own + way (so the Front
    /// Plane's, facing -Y, runs +Y), a reference plane's own z.
    PlaneObject { axis: [f64; 3] },
    /// A body's flat face: its normal out of the material (FreeCAD's
    /// FlatFace normal).
    FlatFace { normal: [f64; 3] },
    /// A face that is not flat; `round` a cylinder's or a cone's, whose
    /// axis is its first circular edge's.
    CurvedFace { round: bool },
    /// A straight edge or a sketch's line: its first end and its last
    /// (its curve at its first and last parameters).
    Straight { ends: [[f64; 3]; 2] },
    /// Any other edge or sketch curve; `circle` a circle or an arc of one.
    Curve { circle: bool },
    /// An axis object (an origin axis, a reference axis): a point on it
    /// and its direction.
    LineObject {
        point: [f64; 3],
        direction: [f64; 3],
    },
    /// A vertex, a sketch's point.
    Vertex { at: [f64; 3] },
    /// A point object (the origin, a reference point).
    PointObject { at: [f64; 3] },
}

/// A reference as the table takes it: what it is, how the attacher takes
/// it, and the placement of the object holding it (FreeCAD's `Place`: a
/// body's is the world's, a sketch's its own frame, a plane's, an axis's or
/// a point's its frame), what an origin is projected from and the legacy
/// rule reads.
#[derive(Clone, Debug)]
pub struct Input {
    pub kind: Kind,
    pub given: Given,
    pub placement: Frame,
    /// The same on the same body (a body's element): what an angle's face
    /// and edge must share.
    pub body: Option<cad_model::ObjectId>,
}

impl Input {
    /// A plane object or a flat face (FreeCAD's FlatFace takes either).
    fn plane_like(&self) -> bool {
        matches!(self.kind, Kind::PlaneObject { .. } | Kind::FlatFace { .. })
    }

    /// A vertex, a sketch's point, a point object.
    fn point_like(&self) -> bool {
        matches!(self.kind, Kind::Vertex { .. } | Kind::PointObject { .. })
    }

    /// An edge, a sketch's curve, an axis object.
    fn edge_like(&self) -> bool {
        matches!(
            self.kind,
            Kind::Straight { .. } | Kind::Curve { .. } | Kind::LineObject { .. }
        )
    }

    /// A straight edge, a sketch's line, an axis object.
    fn straight(&self) -> bool {
        matches!(self.kind, Kind::Straight { .. } | Kind::LineObject { .. })
    }

    /// A circle or an arc of one (an edge, a sketch's).
    fn circle(&self) -> bool {
        matches!(self.kind, Kind::Curve { circle: true })
    }

    fn face(&self) -> bool {
        matches!(self.kind, Kind::FlatFace { .. } | Kind::CurvedFace { .. })
    }

    /// A plane's normal (a flat face's out of the material, FreeCAD's
    /// FlatFace normal; a plane object's z).
    fn normal(&self) -> Option<[f64; 3]> {
        match &self.kind {
            Kind::FlatFace { normal, .. } => Some(*normal),
            Kind::PlaneObject { .. } => Some(self.placement.z),
            _ => None,
        }
    }

    /// The point taken for a plane in a mid-plane: a face's centre of mass, a plane
    /// object's origin.
    fn plane_point(&self) -> Result<[f64; 3], cad_words::Text> {
        match (&self.kind, &self.given) {
            (Kind::FlatFace { .. }, Given::Shape(s)) => {
                cad_occt::attach::face_centre_of_mass(s).map_err(words)
            }
            _ => Ok(self.placement.origin),
        }
    }

    /// A straight line's first end and its last: an edge's, a sketch
    /// line's, an axis object's point and a unit along it (its curve at
    /// 0 and 1, as FreeCAD reads an endless line).
    fn ends(&self) -> Option<[[f64; 3]; 2]> {
        match self.kind {
            Kind::Straight { ends } => Some(ends),
            Kind::LineObject { point, direction } => Some([point, add(point, direction)]),
            _ => None,
        }
    }

    fn attach_to(&self, a: &mut Attachment) -> Result<(), cad_words::Text> {
        let p = self.placement.placement();
        match &self.given {
            Given::Shape(s) => a.shape(s, p, false),
            Given::Plane => a.plane(p),
            Given::Line { base } => a.line(p, *base),
            Given::Point => a.point(p),
        }
        .map_err(words)
    }
}

/// An OCCT failure in the attacher's words alone (its type dropped:
/// "Standard_Failure: The points are collinear" says it twice).
fn words(e: cad_occt::OcctError) -> cad_words::Text {
    let text = e.to_string();
    cad_words::Text::verbatim(match text.split_once(": ") {
        Some((kind, rest)) if !kind.contains(' ') => rest.to_owned(),
        _ => text,
    })
}

/// What each method takes, as its refusal says it.
pub fn needs(method: Method) -> cad_words::Msg {
    match method {
        Method::Plane(m) => match m {
            PlaneMethod::Offset => words::OFFSET_TAKES_ONE_PLANE_OR_FLAT,
            PlaneMethod::ParallelThrough => words::PARALLEL_THROUGH_A_POINT_TAKES_A,
            PlaneMethod::ThreePoints => words::THREE_POINTS_TAKES_THREE_VERTICES,
            PlaneMethod::LineAndPoint => words::LINE_AND_POINT_TAKES_A_STRAIGHT,
            PlaneMethod::NormalToCurve => words::NORMAL_TO_A_CURVE_TAKES_A,
            PlaneMethod::Tangent => words::TANGENT_TAKES_A_CURVED_FACE_AND,
            PlaneMethod::Angle => words::ANGLE_TAKES_A_PLANE_OR_FLAT,
            PlaneMethod::MidPlane => words::MID_PLANE_TAKES_TWO_PARALLEL_PLANES,
        },
        Method::Axis(m) => match m {
            AxisMethod::TwoPlanes => words::TWO_PLANES_OR_FLAT_FACES,
            AxisMethod::Line => words::A_STRAIGHT_EDGE_OR_A_SKETCHS,
            AxisMethod::Cylinder => words::A_ROUND_FACE_OR_A_CIRCULAR,
            AxisMethod::TwoPoints => words::TWO_VERTICES_OR_POINTS,
        },
        Method::Point(m) => match m {
            PointMethod::Vertex => words::A_VERTEX_OR_A_POINT,
            PointMethod::ArcCentre => words::A_CIRCLE_OR_AN_ARC,
            PointMethod::FaceCentre => words::A_FACE,
        },
    }
}

/// The two references of a method of two roles, in the roles' order: they
/// may be given in either order (the kernel sorts them by kind), the first
/// that fits the first role taking it.
fn two(
    inputs: &[Input],
    first: impl Fn(&Input) -> bool,
    second: impl Fn(&Input) -> bool,
) -> Option<(&Input, &Input)> {
    match inputs {
        [a, b] if first(a) && second(b) => Some((a, b)),
        [a, b] if first(b) && second(a) => Some((b, a)),
        _ => None,
    }
}

/// What a method does with its references: the mode it runs on them, in
/// the order it takes them, or the app's own.
enum Plan<'a> {
    Mode {
        mode: Mode,
        refs: Vec<&'a Input>,
        reversed: bool,
    },
    /// The first circular edge of a round face, its axis.
    RoundFace(&'a Input),
    /// At an angle to a flat face about a straight edge of the same body
    /// in it.
    AngleToFace {
        face: &'a Input,
        edge: &'a Input,
    },
    /// At an angle to a plane object about a straight line.
    AngleToPlane {
        plane: &'a Input,
        edge: &'a Input,
    },
    MidPlane {
        first: &'a Input,
        second: &'a Input,
    },
}

/// The method's plan for `inputs`, or why they do not fit it.
fn plan<'a>(method: Method, inputs: &'a [Input]) -> Result<Plan<'a>, cad_words::Text> {
    let need = || cad_words::Text::from(needs(method));
    fn mode<'a>(mode: Mode, refs: Vec<&'a Input>, reversed: bool) -> Plan<'a> {
        Plan::Mode {
            mode,
            refs,
            reversed,
        }
    }
    Ok(match method {
        Method::Plane(m) => match m {
            PlaneMethod::Offset => match inputs {
                [p] if p.plane_like() => mode(Mode::FlatFace, vec![p], false),
                _ => return Err(need()),
            },
            // the point first: the plane goes through it (TangentPlane's
            // vertex first)
            PlaneMethod::ParallelThrough => {
                let (point, plane) =
                    two(inputs, Input::point_like, Input::plane_like).ok_or_else(need)?;
                mode(Mode::TangentPlane, vec![point, plane], false)
            }
            PlaneMethod::ThreePoints => match inputs {
                [a, b, c] if [a, b, c].iter().all(|i| i.point_like()) => {
                    mode(Mode::ThreePointsPlane, vec![a, b, c], false)
                }
                _ => return Err(need()),
            },
            PlaneMethod::LineAndPoint => {
                let (line, point) =
                    two(inputs, Input::edge_like, Input::point_like).ok_or_else(need)?;
                if !line.straight() {
                    return Err(words::THAT_EDGE_IS_NOT_STRAIGHT_PICK.into());
                }
                mode(Mode::ThreePointsPlane, vec![line, point], false)
            }
            // NormalToEdge faces back along the curve; reversed, along it
            PlaneMethod::NormalToCurve => match inputs {
                [c] if c.edge_like() => mode(Mode::NormalToEdge, vec![c], true),
                _ => {
                    let (curve, point) =
                        two(inputs, Input::edge_like, Input::point_like).ok_or_else(need)?;
                    mode(Mode::NormalToEdge, vec![curve, point], true)
                }
            },
            // the face first: the plane touches it where the point
            // projects onto it
            PlaneMethod::Tangent => {
                let curved = |i: &Input| matches!(i.kind, Kind::CurvedFace { .. });
                let (face, point) = two(inputs, curved, Input::point_like).ok_or_else(need)?;
                mode(Mode::TangentPlane, vec![face, point], false)
            }
            PlaneMethod::Angle => {
                let (base, edge) =
                    two(inputs, Input::plane_like, Input::edge_like).ok_or_else(need)?;
                if !edge.straight() {
                    return Err(words::THAT_EDGE_IS_NOT_STRAIGHT_PICK.into());
                }
                match base.kind {
                    Kind::FlatFace { .. } => {
                        if !matches!(edge.kind, Kind::Straight { .. })
                            || edge.body.is_none()
                            || edge.body != base.body
                        {
                            return Err(words::ANGLE_TAKES_A_FLAT_FACE_AND.into());
                        }
                        Plan::AngleToFace { face: base, edge }
                    }
                    _ => Plan::AngleToPlane { plane: base, edge },
                }
            }
            PlaneMethod::MidPlane => match inputs {
                [a, b] if a.plane_like() && b.plane_like() => Plan::MidPlane {
                    first: a,
                    second: b,
                },
                _ => return Err(need()),
            },
        },
        Method::Axis(m) => match m {
            AxisMethod::TwoPlanes => match inputs {
                [a, b] if a.plane_like() && b.plane_like() => {
                    mode(Mode::IntersectionLine, vec![a, b], false)
                }
                _ => return Err(need()),
            },
            AxisMethod::Line => match inputs {
                [l] if l.straight() => mode(Mode::TwoPointLine, vec![l], false),
                _ => return Err(need()),
            },
            AxisMethod::Cylinder => match inputs {
                [c] if c.circle() => mode(Mode::AxisOfCurvature, vec![c], false),
                [f] if matches!(f.kind, Kind::CurvedFace { round: true }) => Plan::RoundFace(f),
                _ => return Err(need()),
            },
            AxisMethod::TwoPoints => match inputs {
                [a, b] if a.point_like() && b.point_like() => {
                    mode(Mode::TwoPointLine, vec![a, b], false)
                }
                _ => return Err(need()),
            },
        },
        Method::Point(m) => match m {
            PointMethod::Vertex => match inputs {
                [p] if matches!(p.kind, Kind::PointObject { .. }) => {
                    mode(Mode::ObjectOrigin, vec![p], false)
                }
                [p] if p.point_like() => mode(Mode::Vertex, vec![p], false),
                _ => return Err(need()),
            },
            PointMethod::ArcCentre => match inputs {
                [c] if c.circle() => mode(Mode::CenterOfCurvature, vec![c], false),
                _ => return Err(need()),
            },
            PointMethod::FaceCentre => match inputs {
                [f] if f.face() => mode(Mode::CenterOfMass, vec![f], false),
                _ => return Err(need()),
            },
        },
    })
}

/// Whether `inputs` fit `method`, or why not, in the method's words:
/// nothing is placed (what a request is refused by before anything is
/// made).
pub fn check(method: Method, inputs: &[Input]) -> Result<(), cad_words::Text> {
    plan(method, inputs).map(|_| ())
}

fn run(mode: Mode, refs: &[&Input], reversed: bool) -> Result<Frame, cad_words::Text> {
    let mut a = Attachment::new();
    for r in refs {
        r.attach_to(&mut a)?;
    }
    // MapPathParameter: always 0 (a curve's start), as the kernel sets it
    let f = a.place(mode, reversed, 0.0).map_err(words)?;
    Ok(Frame::of(f))
}

/// Where `method` puts what it places on `inputs` (`value`: an offset's mm,
/// an angle's degrees), or why it cannot.
pub fn place(method: Method, inputs: &[Input], value: f64) -> Result<Frame, cad_words::Text> {
    let frame = match plan(method, inputs)? {
        Plan::Mode {
            mode,
            refs,
            reversed,
        } => run(mode, &refs, reversed)?,
        Plan::RoundFace(face) => {
            let Given::Shape(s) = &face.given else {
                return Err(needs(method).into());
            };
            let edge = cad_occt::attach::first_circle_edge(s)
                .map_err(words)?
                .ok_or(words::THAT_FACE_HAS_NO_CIRCULAR_EDGE)?;
            let circle = Input {
                kind: Kind::Curve { circle: true },
                given: Given::Shape(edge),
                placement: face.placement,
                body: face.body,
            };
            run(Mode::AxisOfCurvature, &[&circle], false)?
        }
        Plan::AngleToFace { face, edge } => angle_to_face(face, edge)?,
        Plan::AngleToPlane { plane, edge } => angle_to_plane(plane, edge)?,
        Plan::MidPlane { first, second } => mid_plane(first, second)?,
    };
    let frame = match method {
        Method::Plane(PlaneMethod::Offset) => frame.moved(value),
        Method::Plane(PlaneMethod::Angle) => frame.turned(value),
        _ => frame,
    };
    if !frame.is_finite() {
        return Err(words::IT_CANNOT_BE_PLACED_ONE_OF.into());
    }
    Ok(frame)
}

/// `frame`, a plane Parallel Through a Point's on `inputs`, with the axes of
/// the plane it is parallel to: an offset plane's from it, so
/// the two are set out alike. For a plane object they are its own; a flat
/// face has no x of its own, and takes the one a plane offset from it and a
/// sketch on it have, from the axes of the object it is on.
pub fn along_its_plane(frame: Frame, inputs: &[Input]) -> Result<Frame, cad_words::Text> {
    let plane = inputs
        .iter()
        .find(|i| i.plane_like())
        .ok_or_else(|| needs(Method::Plane(PlaneMethod::ParallelThrough)))?;
    Ok(Frame {
        origin: frame.origin,
        ..run(Mode::FlatFace, &[plane], false)?
    })
}

/// A vertex at `at`, held as the object at `placement` holds it.
fn vertex_input(at: [f64; 3], placement: Frame) -> Result<Input, cad_words::Text> {
    Ok(Input {
        kind: Kind::Vertex { at },
        given: Given::Shape(cad_occt::sketch::vertex(at).map_err(words)?),
        placement,
        body: None,
    })
}

/// At an angle to a flat face about a straight edge of its body in it
/// (the kernel's `_angle_support`, OXY): the origin the edge's first end,
/// x along the edge, y toward the face's first vertex off the edge's line;
/// reversed where that frame faces against the face. No attacher mode
/// takes a face and an edge (FreeCAD's O-modes take a vertex first and
/// read a face given there as nonsense): the vertices are the table's.
fn angle_to_face(face: &Input, edge: &Input) -> Result<Frame, cad_words::Text> {
    let (Kind::FlatFace { normal }, Given::Shape(shape), Some([a, b])) =
        (&face.kind, &face.given, edge.ends())
    else {
        return Err(needs(Method::Plane(PlaneMethod::Angle)).into());
    };
    // in its own order (FreeCAD's `face.Vertexes`)
    let vertices = cad_occt::attach::face_vertex_points(shape).map_err(words)?;
    let x = unit(sub(b, a)).ok_or(words::THAT_EDGE_HAS_NO_LENGTH_PICK)?;
    let off = vertices
        .iter()
        .find(|v| {
            let d = sub(**v, a);
            norm(sub(d, scale(x, dot(d, x)))) > 1e-6
        })
        .copied()
        .ok_or(words::ANGLE_TAKES_A_FLAT_FACE_AND)?;
    let y = {
        let d = sub(off, a);
        unit(sub(d, scale(x, dot(d, x)))).ok_or(words::THAT_EDGE_IS_NOT_IN_THE)?
    };
    let reversed = dot(cross(x, y), *normal) < 0.0;
    let start = vertex_input(a, face.placement)?;
    let towards = vertex_input(off, face.placement)?;
    run(Mode::Oxy, &[&start, edge, &towards], reversed)
}

/// At an angle to a plane object about a straight line (the kernel's
/// `_angle_support`, OZX): the origin the line's first end, z the line the
/// plane turns from (a standard plane's origin axis, a reference plane's
/// z), x along the line.
fn angle_to_plane(plane: &Input, edge: &Input) -> Result<Frame, cad_words::Text> {
    let (Kind::PlaneObject { axis }, Some([a, _])) = (&plane.kind, edge.ends()) else {
        return Err(needs(Method::Plane(PlaneMethod::Angle)).into());
    };
    let start = vertex_input(a, edge.placement)?;
    // only its direction counts (OZX reads a line's two ends)
    let normal = Input {
        kind: Kind::LineObject {
            point: plane.placement.origin,
            direction: *axis,
        },
        given: Given::Line { base: *axis },
        placement: Frame {
            origin: plane.placement.origin,
            ..Frame::WORLD
        },
        body: None,
    };
    run(Mode::Ozx, &[&start, &normal, edge], false)
}

/// Midway between two planes (the app's mode: FreeCAD has none the
/// kernel can use, which places the second by FlatFace and moves it by an
/// expression naming faces by their numbers alone, `builders._mid_expression`).
/// Parallel ones: the second's FlatFace frame moved half the way to the
/// first along its normal (the first's point: a face's centre of mass, a
/// plane object's origin), as the kernel's. Two that meet: the plane that
/// halves the angle between them and parts their centres (FreeCAD 26.3's
/// mmMidPlane's bisector), its normal the second's way, its origin the
/// second's object's origin projected onto it and its x by the legacy rule
/// on the second's object, as its FlatFace would be.
fn mid_plane(first: &Input, second: &Input) -> Result<Frame, cad_words::Text> {
    let (Some(n1), Some(n2)) = (first.normal(), second.normal()) else {
        return Err(needs(Method::Plane(PlaneMethod::MidPlane)).into());
    };
    let c1 = first.plane_point()?;
    let c2 = second.plane_point()?;
    let at_second = run(Mode::FlatFace, &[second], false)?;
    let sum = add(n1, n2);
    let difference = sub(n1, n2);
    if dot(sum, sum) < SQUARE_CONFUSION || dot(difference, difference) < SQUARE_CONFUSION {
        // parallel: half the distance from the second's plane to the first
        let half = 0.5 * dot(sub(c1, c2), at_second.z);
        return Ok(at_second.moved(half));
    }
    // the dihedral bisectors, n1.(X - c1) = +/- n2.(X - c2); the one that
    // has the centres on opposite sides
    let (o1, o2) = (dot(n1, c1), dot(n2, c2));
    let between = sub(c2, c1);
    let separation = dot(between, n1) * dot(between, n2);
    let (n, offset) = if separation > 0.0
        || (separation == 0.0 && dot(sum, sum) >= dot(difference, difference))
    {
        (sum, o1 + o2)
    } else {
        (difference, o1 - o2)
    };
    let length = norm(n);
    let mut z = scale(n, 1.0 / length);
    let mut d = offset / length;
    if dot(z, at_second.z) < 0.0 {
        z = scale(z, -1.0);
        d = -d;
    }
    let reference = second.placement;
    let origin = add(reference.origin, scale(z, d - dot(z, reference.origin)));
    Ok(legacy_frame(origin, z, &reference))
}

/// placementFactory's legacy flat face orientation (Attacher.cpp:507): the
/// x axis from the reference's axis nearest the normal, the first of
/// equals.
fn legacy_frame(origin: [f64; 3], z: [f64; 3], place: &Frame) -> Frame {
    let cosines = [dot(z, place.x), dot(z, place.y), dot(z, place.z)];
    let mut pos = 0;
    for k in 1..3 {
        if cosines[k].abs() > cosines[pos].abs() {
            pos = k;
        }
    }
    let hint = match pos {
        0 if cosines[0] > 0.0 => place.y,
        0 => scale(place.y, -1.0),
        1 if cosines[1] > 0.0 => scale(place.x, -1.0),
        1 => place.x,
        _ => place.x,
    };
    // gp_Ax3(origin, z, hint): x is the hint made square to z
    let x = unit(cross(z, cross(hint, z))).unwrap_or(place.x);
    Frame {
        origin,
        x,
        y: cross(z, x),
        z,
    }
}

/// OCCT's Precision::Confusion, for callers that compare as the attacher
/// does.
pub const PRECISION: f64 = CONFUSION;

#[cfg(test)]
mod tests {
    use super::*;

    fn standard(origin: [f64; 3], x: [f64; 3], y: [f64; 3], z: [f64; 3]) -> Frame {
        Frame { origin, x, y, z }
    }

    fn plane_object(f: Frame) -> Input {
        Input {
            kind: Kind::PlaneObject { axis: f.z },
            given: Given::Plane,
            placement: f,
            body: None,
        }
    }

    fn point_object(at: [f64; 3]) -> Input {
        Input {
            kind: Kind::PointObject { at },
            given: Given::Point,
            placement: Frame {
                origin: at,
                ..Frame::WORLD
            },
            body: None,
        }
    }

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
    }

    const XY: Frame = Frame::WORLD;

    fn xz() -> Frame {
        standard([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0])
    }

    #[test]
    fn an_offset_plane_moves_along_its_normal_and_keeps_its_axes() {
        let f = place(
            Method::Plane(PlaneMethod::Offset),
            &[plane_object(xz())],
            10.0,
        )
        .unwrap();
        assert!(near(f.origin, [0.0, -10.0, 0.0]), "{f:?}");
        assert!(near(f.x, [1.0, 0.0, 0.0]) && near(f.z, [0.0, -1.0, 0.0]));
    }

    #[test]
    fn two_standard_planes_meet_on_the_x_axis_through_the_origin() {
        let f = place(
            Method::Axis(AxisMethod::TwoPlanes),
            &[plane_object(XY), plane_object(xz())],
            0.0,
        )
        .unwrap();
        // FreeCAD 26.3: origin (0,0,0), z (1,0,0), x (0,1,0)
        assert!(near(f.origin, [0.0; 3]), "{f:?}");
        assert!(near(f.z, [1.0, 0.0, 0.0]), "{f:?}");
        assert!(near(f.x, [0.0, 1.0, 0.0]), "{f:?}");
    }

    #[test]
    fn parallel_planes_meet_nowhere_and_say_so() {
        let up = XY.moved(5.0);
        let e = place(
            Method::Axis(AxisMethod::TwoPlanes),
            &[plane_object(XY), plane_object(up)],
            0.0,
        )
        .unwrap_err();
        assert!(e.contains("don't intersect"), "{e}");
    }

    #[test]
    fn references_that_do_not_fit_are_refused_in_the_methods_words() {
        // an offset of a point, three points of two, a line of a plane:
        // refused before anything is placed, never an old placement kept
        let p = point_object([1.0, 2.0, 3.0]);
        assert_eq!(
            check(Method::Plane(PlaneMethod::Offset), std::slice::from_ref(&p)).unwrap_err(),
            "Select one plane or flat face for Offset"
        );
        assert_eq!(
            check(
                Method::Plane(PlaneMethod::ThreePoints),
                &[p.clone(), p.clone()]
            )
            .unwrap_err(),
            "Select three vertices for Three points"
        );
        assert_eq!(
            check(Method::Axis(AxisMethod::Line), &[plane_object(XY)]).unwrap_err(),
            "A straight edge or a sketch's line"
        );
        assert_eq!(
            check(Method::Point(PointMethod::FaceCentre), &[plane_object(XY)]).unwrap_err(),
            "A face"
        );
    }

    #[test]
    fn three_points_in_a_line_make_no_plane() {
        let e = place(
            Method::Plane(PlaneMethod::ThreePoints),
            &[
                point_object([0.0; 3]),
                point_object([1.0, 1.0, 1.0]),
                point_object([2.0, 2.0, 2.0]),
            ],
            0.0,
        )
        .unwrap_err();
        assert!(e.contains("collinear"), "{e}");
    }

    #[test]
    fn a_plane_through_a_point_parallel_to_another_whichever_comes_first() {
        // FreeCAD reads TangentPlane's roles from their order (the vertex
        // first: through it); the table from their kinds
        let p = point_object([3.0, 4.0, 7.0]);
        let a = place(
            Method::Plane(PlaneMethod::ParallelThrough),
            &[plane_object(XY), p.clone()],
            0.0,
        )
        .unwrap();
        let b = place(
            Method::Plane(PlaneMethod::ParallelThrough),
            &[p, plane_object(XY)],
            0.0,
        )
        .unwrap();
        assert_eq!(a, b);
        assert!(
            near(a.origin, [3.0, 4.0, 7.0]) && near(a.z, [0.0, 0.0, 1.0]),
            "{a:?}"
        );
    }

    #[test]
    fn a_plane_through_a_point_is_set_out_as_the_plane_it_is_parallel_to() {
        // A sketch on it opened upside down against its plane
        let yz = standard([0.0; 3], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let p = point_object([3.0, 4.0, 7.0]);
        for base in [XY, xz(), yz, xz().turned(30.0).moved(5.0)] {
            let inputs = [plane_object(base), p.clone()];
            let before = place(Method::Plane(PlaneMethod::ParallelThrough), &inputs, 0.0).unwrap();
            let f = along_its_plane(before, &inputs).unwrap();
            let offset = place(Method::Plane(PlaneMethod::Offset), &inputs[..1], 10.0).unwrap();
            assert_eq!((f.x, f.y, f.z), (offset.x, offset.y, offset.z), "{f:?}");
            assert!(near(f.x, base.x) && near(f.y, base.y) && near(f.z, base.z));
            assert!(near(f.origin, [3.0, 4.0, 7.0]), "{f:?}");
            // and one made before: both turned round, the same plane
            assert!(near(before.x, scale(base.x, -1.0)) && near(before.y, scale(base.y, -1.0)));
            assert!(near(before.z, base.z) && before.origin == f.origin);
        }
    }

    #[test]
    fn a_mid_plane_of_parallel_planes_is_half_way_with_the_seconds_frame() {
        let f = place(
            Method::Plane(PlaneMethod::MidPlane),
            &[plane_object(XY.moved(20.0)), plane_object(XY)],
            0.0,
        )
        .unwrap();
        assert!(
            near(f.origin, [0.0, 0.0, 10.0]) && near(f.z, [0.0, 0.0, 1.0]),
            "{f:?}"
        );
    }

    #[test]
    fn a_mid_plane_of_planes_that_meet_bisects_their_angle() {
        // FreeCAD's AttachExtension gtest testMidPlaneBisectsFaceAngle:
        // z = 0 and y = 0 meet on the X axis; the bisector holds it and
        // its normal halves the two
        let turned = standard(
            [0.0, 0.0, 10.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, -1.0, 0.0],
        );
        let f = place(
            Method::Plane(PlaneMethod::MidPlane),
            &[plane_object(XY), plane_object(turned)],
            0.0,
        )
        .unwrap();
        let s = 0.5f64.sqrt();
        assert!(near(f.z, [0.0, -s, s]) || near(f.z, [0.0, s, -s]), "{f:?}");
        for p in [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]] {
            assert!(dot(f.z, sub(p, f.origin)).abs() < 1e-9, "{f:?}");
        }
        // its normal the second's way
        assert!(dot(f.z, turned.z) > 0.0);
    }

    #[test]
    fn an_angle_turns_about_the_frames_x() {
        let f = Frame::WORLD.turned(90.0);
        assert!(near(f.x, [1.0, 0.0, 0.0]) && near(f.y, [0.0, 0.0, 1.0]));
        assert!(near(f.z, [0.0, -1.0, 0.0]), "{f:?}");
    }
}
