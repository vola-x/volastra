//! Bridge Curve: one curve between two places on the model,
//! each end met in contact, tangency or curvature, with a tension: what a guide
//! curve across a join starts from, as Bridge Curve. No body: a
//! curve of its own, its edge what Loft, Boundary and Velar take as any other.
//!
//! An end is a model's edge (its end nearest what lies across, carried on along
//! the edge unless a face is given), a vertex or a sketch's point. Given a face
//! beside it, the curve leaves in the face's plane, towards what lies across.
//! The curve is one Bezier: a line in contact, a cubic in tangency, a quintic
//! in curvature, as light as what it is asked holds.

use crate::bodies::naming_failure;
use crate::resolve::{Cx, Pick, point_of};
use crate::surface::{Contact, failure, given_edge};
use cad_model::{BuildError, ObjectId};
use cad_occt::fills;
use cad_occt::{Cancel, Kind, Shape};
use cad_topo::{NamedShape, name};
use cad_words::features::bridge as words;
use glam::DVec3;
use serde::{Deserialize, Serialize};

fn one() -> f64 {
    1.0
}

/// One end of a Bridge Curve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BridgeEnd {
    /// A model's edge, a sketch's curve, a vertex or a sketch's point.
    pub at: Pick,
    #[serde(default)]
    pub contact: Contact,
    /// The face it is tangent to, or matches the curvature of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<Pick>,
    /// How long it runs on before it turns, 1 a circular arc.
    #[serde(default = "one")]
    pub tension: f64,
}

/// Bridge Curve (`feature.bridge_curve`'s call).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bridge {
    pub start: BridgeEnd,
    pub end: BridgeEnd,
    /// The whole part at its place: what a body's edge or face is read on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<ObjectId>,
}

impl Bridge {
    fn picks(&self) -> Vec<&Pick> {
        [&self.start, &self.end]
            .into_iter()
            .flat_map(|e| std::iter::once(&e.at).chain(e.face.as_ref()))
            .collect()
    }

    /// Whether it reads the part: a body's edge, vertex or face picked.
    pub fn needs_part(&self) -> bool {
        self.picks()
            .iter()
            .any(|p| matches!(p, Pick::Element { .. }))
    }

    pub fn links(&self) -> Vec<ObjectId> {
        let mut v = self.bases.clone();
        for p in self.picks() {
            if let Some(s) = p.links()
                && !v.contains(&s)
            {
                v.push(s);
            }
        }
        v
    }

    /// The sketches it reads (not absorbed: a sketch is used by others too).
    pub fn sketches(&self) -> Vec<ObjectId> {
        let mut v = vec![];
        for p in self.picks() {
            if let Pick::Curve { sketch, .. } | Pick::SketchPoint { sketch, .. } = p
                && !v.contains(sketch)
            {
                v.push(*sketch);
            }
        }
        v
    }
}

/// An end as read: where it is, and what it offers the way out.
struct Read {
    p: DVec3,
    /// An edge's way on past its end (unit), and its curvature vector there.
    along: Option<(DVec3, DVec3)>,
    /// The face beside it: its normal, and its second fundamental form.
    face: Option<(DVec3, [f64; 6])>,
}

fn v3(p: [f64; 3]) -> DVec3 {
    DVec3::new(p[0], p[1], p[2])
}

fn form_of(w: &[f64; 6], a: DVec3) -> f64 {
    let [xx, xy, xz, yy, yz, zz] = *w;
    a.x * (xx * a.x + xy * a.y + xz * a.z)
        + a.y * (xy * a.x + yy * a.y + yz * a.z)
        + a.z * (xz * a.x + yz * a.y + zz * a.z)
}

/// Where an end is, roughly, before it is known which end of an edge it takes:
/// the middle of an edge, a point itself. `input` is the end's (`start`,
/// `end`), what a refusal is said of.
fn rough(feature: u64, cx: &Cx<'_>, e: &BridgeEnd, input: &str) -> Result<DVec3, BuildError> {
    match &e.at {
        Pick::SketchPoint { .. } => point(cx, &e.at, input),
        Pick::Element { target } if target.kind() == Kind::Vertex => point(cx, &e.at, input),
        pick => {
            let g = given_edge(feature, "bridge.end", cx, pick)
                .map_err(|r| crate::resolve::refusals(&[(input, 0, r)]))?;
            let f = fills::edge_facts(&[&g.edge.shape])
                .map_err(|e| failure(e, words::THAT_CURVE_CANNOT_BE_READ))?;
            Ok(v3(f[0].along[4]))
        }
    }
}

fn point(cx: &Cx<'_>, p: &Pick, input: &str) -> Result<DVec3, BuildError> {
    point_of(cx, p)
        .map(v3)
        .map_err(|r| crate::resolve::refusals(&[(input, 0, r)]))
}

/// A face pick's shape as it is now (`input` the end's face's: `start_face`,
/// `end_face`).
fn face_shape(cx: &Cx<'_>, pick: &Pick, input: &str) -> Result<Shape, BuildError> {
    let Pick::Element { target } = pick else {
        return Err(BuildError::new(
            words::NOT_A_FACE,
            words::AN_END_IS_TANGENT_TO_A,
        ));
    };
    if target.kind() != Kind::Face {
        return Err(BuildError::new(
            words::NOT_A_FACE,
            words::AN_END_IS_TANGENT_TO_A,
        ));
    }
    let (body, i) = crate::resolve::element_of(cx, pick, target, words::THAT_FACE)
        .map_err(|r| crate::resolve::refusals(&[(input, 0, r)]))?;
    body.shape
        .shape
        .sub_shape(Kind::Face, i)
        .map_err(|e| failure(e, words::THAT_FACE_CANNOT_BE_READ))
}

fn read_end(
    feature: u64,
    cx: &Cx<'_>,
    e: &BridgeEnd,
    towards: DVec3,
    input: &str,
) -> Result<Read, BuildError> {
    let mut read = match &e.at {
        Pick::SketchPoint { .. } => Read {
            p: point(cx, &e.at, input)?,
            along: None,
            face: None,
        },
        Pick::Element { target } if target.kind() == Kind::Vertex => Read {
            p: point(cx, &e.at, input)?,
            along: None,
            face: None,
        },
        pick => {
            let g = given_edge(feature, "bridge.end", cx, pick)
                .map_err(|r| crate::resolve::refusals(&[(input, 0, r)]))?;
            let tip = |last: bool| fills::edge_tip(&g.edge.shape, last);
            let (a, b) = (
                tip(false).map_err(|e| failure(e, words::THAT_CURVE_CANNOT_BE_READ))?,
                tip(true).map_err(|e| failure(e, words::THAT_CURVE_CANNOT_BE_READ))?,
            );
            // the end nearer what lies across, carried on past it
            let nearer_last = v3(b.0).distance(towards) <= v3(a.0).distance(towards);
            let (p, way, bend) = if nearer_last {
                (v3(b.0), v3(b.1), v3(b.2))
            } else {
                (v3(a.0), -v3(a.1), v3(a.2))
            };
            // the edge's own surface where it has one face beside it
            let face = match (&g.face, e.face.is_none()) {
                (Some(f), true) if e.contact != Contact::Contact => {
                    let (n, w) = fills::face_frame(f, [p.x, p.y, p.z])
                        .map_err(|e| failure(e, words::ITS_FACE_CANNOT_BE_READ))?;
                    Some((v3(n), w))
                }
                _ => None,
            };
            Read {
                p,
                along: Some((way, bend)),
                face,
            }
        }
    };
    if let Some(pick) = &e.face {
        let f = face_shape(cx, pick, &format!("{input}_face"))?;
        let (n, w) = fills::face_frame(&f, [read.p.x, read.p.y, read.p.z])
            .map_err(|e| failure(e, words::ITS_FACE_CANNOT_BE_READ))?;
        read.face = Some((v3(n), w));
    }
    Ok(read)
}

/// The Bezier's poles between two ends as read, and what each asks.
fn poles_of(a: &Read, ca: Contact, ta: f64, b: &Read, cb: Contact, tb: f64) -> Vec<DVec3> {
    let c = b.p - a.p;
    let chord = c.length();
    let aim = c.normalize_or_zero();
    // the way out of an end towards `to`
    let way = |r: &Read, asked: Contact, to: DVec3| -> Option<DVec3> {
        if asked == Contact::Contact {
            return None;
        }
        match (r.face, r.along) {
            (Some((n, _)), Some((along, _))) => {
                // along the edge where that lies in the face, else in its plane
                let flat = along - n * n.dot(along);
                let flat = if flat.length() > 0.5 {
                    flat
                } else {
                    to - n * n.dot(to)
                };
                Some(flat.normalize_or_zero())
            }
            (Some((n, _)), None) => Some((to - n * n.dot(to)).normalize_or_zero()),
            (None, Some((along, _))) => Some(along),
            (None, None) => None,
        }
    };
    let (wa, wb) = (way(a, ca, aim), way(b, cb, -aim));
    let turn = match (wa, wb) {
        (Some(p), Some(q)) => p.angle_between(-q),
        (Some(p), None) => 2.0 * p.angle_between(aim),
        (None, Some(q)) => 2.0 * q.angle_between(-aim),
        (None, None) => 0.0,
    };
    let turn = if turn.is_finite() { turn } else { 0.0 };
    let quarter = (turn.min(std::f64::consts::PI) / 4.0).cos();
    let speed = chord / (quarter * quarter);
    // the derivatives along the curve, start to end
    let da = wa.map(|w| w * speed * ta);
    let db = wb.map(|w| -w * speed * tb);
    let (da, db) = match (da, db) {
        (Some(p), Some(q)) => (p, q),
        (Some(p), None) => (p, c * 2.0 - p),
        (None, Some(q)) => (c * 2.0 - q, q),
        (None, None) => return vec![a.p, b.p],
    };
    let bend = |r: &Read, d: DVec3, asked: Contact| -> DVec3 {
        if asked != Contact::Curvature {
            return DVec3::ZERO;
        }
        match (r.face, r.along) {
            (Some((n, w)), _) => n * form_of(&w, d),
            (None, Some((_, k))) => k * d.length_squared(),
            _ => DVec3::ZERO,
        }
    };
    if ca == Contact::Curvature || cb == Contact::Curvature {
        let (aa, ab) = (bend(a, da, ca), bend(b, db, cb));
        vec![
            a.p,
            a.p + da / 5.0,
            a.p + da * 2.0 / 5.0 + aa / 20.0,
            b.p - db * 2.0 / 5.0 + ab / 20.0,
            b.p - db / 5.0,
            b.p,
        ]
    } else {
        vec![a.p, a.p + da / 3.0, b.p - db / 3.0, b.p]
    }
}

/// Builds a Bridge Curve as feature `feature`: its own shape, an edge.
pub fn bridge(
    feature: u64,
    b: &Bridge,
    cx: &Cx<'_>,
    _cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    for e in [&b.start, &b.end] {
        let has_way = e.face.is_some()
            || !matches!(&e.at, Pick::SketchPoint { .. })
                && !matches!(&e.at, Pick::Element { target } if target.kind() == Kind::Vertex);
        if e.contact != Contact::Contact && !has_way {
            return Err(BuildError::new(
                words::NO_WAY_OUT,
                words::A_POINT_HAS_NO_DIRECTION_PICK,
            ));
        }
    }
    let (ra, rb) = (
        rough(feature, cx, &b.start, "start")?,
        rough(feature, cx, &b.end, "end")?,
    );
    let a = read_end(feature, cx, &b.start, rb, "start")?;
    let z = read_end(feature, cx, &b.end, ra, "end")?;
    if a.p.distance(z.p) < 1e-6 {
        return Err(BuildError::new(
            words::SAME_PLACE,
            words::ITS_TWO_ENDS_ARE_AT_ONE,
        ));
    }
    let poles = poles_of(
        &a,
        b.start.contact,
        b.start.tension,
        &z,
        b.end.contact,
        b.end.tension,
    );
    let flat: Vec<f64> = poles.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
    let made =
        fills::bezier_edge(&flat).map_err(|e| failure(e, words::THE_CURVE_DOES_NOT_BUILD))?;
    name(feature, "bridge", &[], made).map_err(naming_failure)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64, z: f64) -> Read {
        Read {
            p: DVec3::new(x, y, z),
            along: None,
            face: None,
        }
    }

    #[test]
    fn in_contact_it_is_a_line() {
        let p = poles_of(
            &at(0.0, 0.0, 0.0),
            Contact::Contact,
            1.0,
            &at(10.0, 0.0, 0.0),
            Contact::Contact,
            1.0,
        );
        assert_eq!(p.len(), 2);
    }

    #[test]
    fn in_tangency_it_leaves_along_each_edge_as_a_round_arc() {
        // two edges square to one another, carried on to meet: a quarter round
        let a = Read {
            along: Some((DVec3::X, DVec3::ZERO)),
            ..at(0.0, 0.0, 0.0)
        };
        let b = Read {
            along: Some((DVec3::Y, DVec3::ZERO)),
            ..at(10.0, -10.0, 0.0)
        };
        let p = poles_of(&a, Contact::Tangent, 1.0, &b, Contact::Tangent, 1.0);
        assert_eq!(p.len(), 4);
        assert!((p[1] - p[0]).normalize().distance(DVec3::X) < 1e-9);
        assert!((p[2] - p[3]).normalize().distance(DVec3::Y) < 1e-9);
        // a cubic arc's handle: 0.5523 of the radius
        let handle = (p[1] - p[0]).length();
        assert!((handle - 5.523).abs() < 0.05, "{handle}");
    }

    #[test]
    fn in_curvature_its_bend_at_an_end_is_the_edges() {
        let k = DVec3::new(0.0, 0.05, 0.0);
        let a = Read {
            along: Some((DVec3::X, k)),
            ..at(0.0, 0.0, 0.0)
        };
        let p = poles_of(
            &a,
            Contact::Curvature,
            1.0,
            &at(30.0, 10.0, 0.0),
            Contact::Contact,
            1.0,
        );
        assert_eq!(p.len(), 6);
        // a Bezier's curvature at its start, from its first three poles
        let d1 = (p[1] - p[0]) * 5.0;
        let d2 = (p[2] - p[1] * 2.0 + p[0]) * 20.0;
        let curv = d1.cross(d2).length() / d1.length().powi(3);
        assert!((curv - 0.05).abs() < 1e-9, "{curv}");
    }

    #[test]
    fn tangent_to_a_face_it_stays_in_the_plane() {
        let a = Read {
            face: Some((DVec3::Z, [0.0; 6])),
            ..at(0.0, 0.0, 0.0)
        };
        let p = poles_of(
            &a,
            Contact::Tangent,
            1.0,
            &at(20.0, 0.0, 15.0),
            Contact::Contact,
            1.0,
        );
        assert!((p[1].z).abs() < 1e-9, "{p:?}");
        assert!(p[1].x > 0.0);
    }
}
