//! A sketch as the model keeps it, and its wires.
//!
//! Its geometry and relations are the protocol's (`SketchState`: ids are
//! list positions, the protocol's convention), each curve with a lasting
//! tag beside it (`tags`, minted once, never renumbered), which its edges'
//! ids are made from: an edge keeps its id however the curves before it
//! are deleted or reordered (cad-topo's roots).

use cad_model::BuildError;
use cad_occt::geom::{Curve, Frame};
use cad_protocol::sketch::{Geometry, SketchState, SpaceShape};
use cad_topo::{NamedShape, name_sketch};
use cad_words::features::sketch as words;
use serde::{Deserialize, Serialize};

/// The id of the edge sketch `sketch`'s curve `tag` is in its wires
/// (`cad_topo::name_sketch`'s: a curve's lasting tag makes it).
pub fn curve_edge_id(sketch: u64, tag: u64) -> cad_topo::ElementId {
    cad_topo::IdHasher::new("sketch.edge")
        .number(sketch)
        .number(tag)
        .finish()
}

/// A sketch's plane: where its origin is and which ways its axes run.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plane {
    pub origin: [f64; 3],
    pub x_axis: [f64; 3],
    pub y_axis: [f64; 3],
    pub normal: [f64; 3],
}

impl Plane {
    /// The plane of a frame `[origin, x, y, normal]` (`RefPlane::frame`).
    pub fn of(frame: [[f64; 3]; 4]) -> Plane {
        Plane {
            origin: frame[0],
            x_axis: frame[1],
            y_axis: frame[2],
            normal: frame[3],
        }
    }

    /// A sketch point in model space.
    pub fn place(&self, p: [f64; 2]) -> [f64; 3] {
        let mut out = self.origin;
        for (i, o) in out.iter_mut().enumerate() {
            *o += p[0] * self.x_axis[i] + p[1] * self.y_axis[i];
        }
        out
    }

    /// A sketch direction in model space.
    pub fn turn(&self, d: [f64; 2]) -> [f64; 3] {
        let mut out = [0.0; 3];
        for (i, o) in out.iter_mut().enumerate() {
            *o = d[0] * self.x_axis[i] + d[1] * self.y_axis[i];
        }
        out
    }
}

/// A sketch: its plane, its geometry and relations as the protocol has
/// them (solved), and each curve's lasting tag; and what it reads of the
/// model ([`crate::placed`]): the face it is on, its external geometry's
/// links.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sketch {
    /// Its plane: a standard plane's; on a face, where it was when it was
    /// last placed or edited (the last good, where the face is lost).
    pub plane: Plane,
    /// Which plane it is on, as the protocol named it (`XY`, a face).
    pub support: serde_json::Value,
    /// Its geometry and relations, solved; `external` the model's
    /// geometry as it was when it was last edited (the last good, where a
    /// link is lost).
    pub state: SketchState,
    /// `tags[i]` is geometry `i`'s.
    pub tags: Vec<u64>,
    pub next_tag: u64,
    /// The face it is on, found again at every build; none on a
    /// plane that does not move.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<crate::placed::OnFace>,
    /// Its external geometry's links (the sketch solver's link table),
    /// in the order of the externals they give.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<crate::placed::ModelLink>,
    /// The reference plane it is on, found again at every build: it
    /// follows the plane, and where the plane fails or goes it stays where
    /// it was, saying so. None on a standard plane or a face.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_plane: Option<cad_model::ObjectId>,
}

impl Sketch {
    pub fn new(plane: Plane, support: serde_json::Value) -> Sketch {
        Sketch {
            plane,
            support,
            state: SketchState::default(),
            tags: vec![],
            next_tag: 1,
            on: None,
            links: vec![],
            on_plane: None,
        }
    }

    /// Whether it reads the model: it is on a face or a reference plane, or
    /// it links some of it.
    pub fn reads_model(&self) -> bool {
        self.on.is_some() || self.on_plane.is_some() || !self.links.is_empty()
    }

    /// A tag for a new curve.
    pub fn mint(&mut self) -> u64 {
        let t = self.next_tag;
        self.next_tag += 1;
        t
    }
}

/// A sketch curve as cad-occt's geometry placed on the sketch's plane, with
/// the range of it the sketch uses: the sketch's geometry persisted as the
/// protocol's (`SketchState`), made into OCCT's only here. A line as
/// FreeCAD's `GC_MakeSegment` makes it, an arc as `GC_MakeArcOfCircle`, a
/// circle and an ellipse whole, a B-spline as its poles, weights and knots.
/// A point is no curve, nor is an offset's round absorbed into a corner
/// (`Geometry::is_dot`): the curves either side of it meet.
pub fn placed_curve(plane: &Plane, g: &Geometry) -> Option<(Curve, f64, f64)> {
    let frame = |center: [f64; 2], angle: f64| {
        Frame::new(
            plane.place(center),
            plane.normal,
            plane.turn([angle.cos(), angle.sin()]),
        )
    };
    let tau = std::f64::consts::TAU;
    match g {
        Geometry::Point { .. } => None,
        _ if g.is_dot() => None,
        Geometry::Line { start, end } => {
            let c = Curve::segment(plane.place(*start), plane.place(*end))?;
            let Curve::Trimmed { last, .. } = &c else {
                return None;
            };
            let last = *last;
            Some((c, 0.0, last))
        }
        Geometry::Circle { center, radius } => Some((
            Curve::Circle {
                frame: frame(*center, 0.0),
                radius: *radius,
            },
            0.0,
            tau,
        )),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            // counter-clockwise from the start to the end: OCCT's trimmed
            // curve puts the angles in its period, as GC_MakeArcOfCircle
            let (first, last) = (*start_angle, *end_angle);
            Some((
                Curve::Trimmed {
                    basis: Box::new(Curve::Circle {
                        frame: frame(*center, 0.0),
                        radius: *radius,
                    }),
                    first,
                    last,
                },
                first,
                last,
            ))
        }
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } => Some((
            Curve::Ellipse {
                frame: frame(*center, *angle),
                major: *major_radius,
                minor: *minor_radius,
            },
            0.0,
            tau,
        )),
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            start_angle,
            end_angle,
        } => {
            let (first, last) = (*start_angle, *end_angle);
            Some((
                Curve::Trimmed {
                    basis: Box::new(Curve::Ellipse {
                        frame: frame(*center, *angle),
                        major: *major_radius,
                        minor: *minor_radius,
                    }),
                    first,
                    last,
                },
                first,
                last,
            ))
        }
        Geometry::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
            periodic,
        } => {
            let c = Curve::BSpline {
                degree: *degree,
                poles: poles.iter().map(|p| plane.place(*p)).collect(),
                weights: if weights.iter().all(|w| (w - 1.0).abs() < 1e-15) {
                    vec![]
                } else {
                    weights.clone()
                },
                knots: knots.clone(),
                multiplicities: multiplicities.clone(),
                periodic: *periodic,
            };
            let (first, last) = (*knots.first()?, *knots.last()?);
            Some((c, first, last))
        }
    }
}

/// A 3D sketch's curve as cad-occt's geometry: only what has a shape of its own.
pub fn space_curve(shape: &SpaceShape) -> Option<(Curve, f64, f64)> {
    match shape {
        SpaceShape::Line { start, end } => {
            let c = Curve::segment(*start, *end)?;
            let Curve::Trimmed { last, .. } = &c else {
                return None;
            };
            let last = *last;
            Some((c, 0.0, last))
        }
        SpaceShape::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
        } => {
            let (first, last) = (*knots.first()?, *knots.last()?);
            Some((
                Curve::BSpline {
                    degree: *degree,
                    poles: poles.clone(),
                    weights: if weights.iter().all(|w| (*w - 1.0).abs() < 1e-12) {
                        vec![]
                    } else {
                        weights.clone()
                    },
                    knots: knots.clone(),
                    multiplicities: multiplicities.clone(),
                    periodic: false,
                },
                first,
                last,
            ))
        }
        // as the rational curve it exactly is
        SpaceShape::Arc { .. } => space_curve(&shape.as_spline()),
        // one closed circle, its seam at its start, as a
        // sketch's circle on a plane is
        SpaceShape::WholeCircle {
            start,
            center,
            normal,
        } => {
            let r = [0, 1, 2].map(|k| start[k] - center[k]);
            let radius = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
            if radius < 1e-12 {
                return None;
            }
            Some((
                Curve::Circle {
                    frame: Frame::new(*center, *normal, r.map(|x| x / radius)),
                    radius,
                },
                0.0,
                std::f64::consts::TAU,
            ))
        }
        _ => None,
    }
}

/// Curve `i` of a sketch as cad-occt's geometry, where it really is: on its
/// plane, or in space for a 3D sketch.
pub fn sketch_curve(sketch: &Sketch, i: usize) -> Option<(Curve, f64, f64)> {
    match sketch.state.space.as_deref() {
        Some(space) => space_curve(space.geometry.get(i)?),
        None => placed_curve(&sketch.plane, &sketch.state.geometry.get(i)?.geometry),
    }
}

/// A sketch's wires, named by its curves' tags (as FreeCAD's
/// `SketchObject::buildShape` joins them); none when it has no curves.
/// Construction geometry and points are left out.
pub fn sketch_wires(id: u64, sketch: &Sketch) -> Result<Option<NamedShape>, BuildError> {
    let bad = |e: String| {
        BuildError::new(words::INVALID_SKETCH, words::ITS_SKETCHS_CURVES_DO_NOT_MAKE).detail(e)
    };
    let mut edges = vec![];
    let mut tags = vec![];
    for (i, (item, tag)) in sketch.state.geometry.iter().zip(&sketch.tags).enumerate() {
        if item.construction {
            continue;
        }
        let Some((curve, _, _)) = sketch_curve(sketch, i) else {
            continue;
        };
        let handle = curve.to_occt().map_err(|e| bad(e.to_string()))?;
        // over the curve's own range, as FreeCAD's toShape (a trimmed
        // curve's as OCCT put it in its period)
        let (first, last, _, _) = handle.range().map_err(|e| bad(e.to_string()))?;
        edges.push(handle.edge(first, last).map_err(|e| bad(e.to_string()))?);
        tags.push(*tag);
    }
    if edges.is_empty() {
        return Ok(None);
    }
    let joined = cad_occt::join_wires(&edges).map_err(|e| bad(e.to_string()))?;
    let mut edge_tags = vec![0u64; joined.shape.count(cad_occt::Kind::Edge) as usize];
    for l in &joined.links {
        if let (Some(slot), Some(tag)) = (
            edge_tags.get_mut(l.to as usize - 1),
            tags.get(l.from as usize - 1),
        ) {
            *slot = *tag;
        }
    }
    let named = name_sketch(id, joined.shape, &edge_tags).map_err(|e| {
        BuildError::new(words::INVALID_SKETCH, words::ITS_SKETCH_COULD_NOT_BE_NAMED)
            .detail(e.to_string())
    })?;
    Ok(Some(named))
}
