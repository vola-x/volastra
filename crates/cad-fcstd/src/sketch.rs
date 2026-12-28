//! A sketch's curves and relations, as the file writes them.
//!
//! A relation names a curve by its place in the sketch's list, the
//! horizontal axis as -1, the vertical as -2, and a curve brought in from the
//! model from -3 down, in the order the sketch links them.

use crate::value::{number, whole};
use roxmltree::Node;

/// A curve in its sketch's plane, millimetres and radians.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Point([f64; 2]),
    Line([f64; 2], [f64; 2]),
    Circle {
        centre: [f64; 2],
        radius: f64,
    },
    /// Counter-clockwise from `from` to `to`.
    Arc {
        centre: [f64; 2],
        radius: f64,
        from: f64,
        to: f64,
    },
    /// `angle` is the major axis's.
    Ellipse {
        centre: [f64; 2],
        major: f64,
        minor: f64,
        angle: f64,
    },
    /// `from` and `to` are the ellipse's own parameter, from its major axis.
    EllipseArc {
        centre: [f64; 2],
        major: f64,
        minor: f64,
        angle: f64,
        from: f64,
        to: f64,
    },
    Spline {
        poles: Vec<[f64; 2]>,
        weights: Vec<f64>,
        knots: Vec<f64>,
        multiplicities: Vec<u32>,
        degree: u32,
        periodic: bool,
    },
    /// A kind there is no curve for (a parabola, a hyperbola), by its name,
    /// or one whose numbers cannot be read.
    Unknown(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub shape: Shape,
    pub construction: bool,
    /// Held where it is by a Block relation.
    pub blocked: bool,
}

/// Which point of a curve a relation takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum At {
    #[default]
    Curve,
    Start,
    End,
    /// A circle's, an arc's or an ellipse's centre.
    Centre,
}

/// What a relation takes: a curve by its number, and which of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ref {
    pub curve: i64,
    pub at: At,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RelationKind {
    Coincident,
    Horizontal,
    Vertical,
    Parallel,
    Tangent,
    Distance,
    DistanceX,
    DistanceY,
    Angle,
    Perpendicular,
    Radius,
    Equal,
    /// A point on a curve.
    PointOn,
    Symmetric,
    /// Geometry kept for a curve: an ellipse's axes and foci, a spline's
    /// control points and knots.
    Internal,
    Refraction,
    /// The curve does not move.
    Fixed,
    Diameter,
    /// A spline's weight at a control point.
    Weight,
    Unknown(i64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Relation {
    pub kind: RelationKind,
    /// What it takes, in order, those it has none of left out.
    pub refs: Vec<Ref>,
    /// Millimetres, or radians for an angle.
    pub value: Option<f64>,
    pub name: String,
    /// False for a dimension that only measures.
    pub driving: bool,
    pub active: bool,
    /// Where its dimension's text sits, where it says: how far off, and along.
    pub label: Option<[f64; 2]>,
}

const NONE: i64 = -2000;

pub(crate) fn relation(n: Node<'_, '_>) -> Relation {
    use RelationKind as K;
    let refs = [
        ("First", "FirstPos"),
        ("Second", "SecondPos"),
        ("Third", "ThirdPos"),
    ]
    .iter()
    .filter_map(|(geo, pos)| {
        let curve = whole(n, geo)?;
        let at = match whole(n, pos).unwrap_or(0) {
            1 => At::Start,
            2 => At::End,
            3 => At::Centre,
            _ => At::Curve,
        };
        (curve != NONE).then_some(Ref { curve, at })
    })
    .collect();
    let flag = |name: &str| n.attribute(name).is_none_or(|v| v != "0" && v != "false");
    Relation {
        kind: match whole(n, "Type").unwrap_or(0) {
            1 => K::Coincident,
            2 => K::Horizontal,
            3 => K::Vertical,
            4 => K::Parallel,
            5 => K::Tangent,
            6 => K::Distance,
            7 => K::DistanceX,
            8 => K::DistanceY,
            9 => K::Angle,
            10 => K::Perpendicular,
            11 => K::Radius,
            12 => K::Equal,
            13 => K::PointOn,
            14 => K::Symmetric,
            15 => K::Internal,
            16 => K::Refraction,
            17 => K::Fixed,
            18 => K::Diameter,
            19 => K::Weight,
            t => K::Unknown(t),
        },
        refs,
        value: number(n, "Value"),
        name: n.attribute("Name").unwrap_or_default().to_owned(),
        driving: flag("IsDriving"),
        active: flag("IsActive"),
        label: number(n, "LabelDistance")
            .zip(number(n, "LabelPosition"))
            .map(|(d, p)| [d, p]),
    }
}

pub(crate) fn curve(n: Node<'_, '_>) -> Curve {
    let child = |name: &str| n.children().find(|c| c.has_tag_name(name));
    // the flags of the newer form, their last digit the first flag: held, then
    // construction
    let flags = child("GeoExtensions")
        .into_iter()
        .flat_map(|g| g.children())
        .find_map(|e| e.attribute("geometryModeFlags"));
    let flag = |i: usize| flags.is_some_and(|f| f.bytes().rev().nth(i) == Some(b'1'));
    let construction = match child("Construction") {
        Some(c) => whole(c, "value").is_some_and(|v| v != 0),
        None => flag(1),
    };
    let name = n.attribute("type").unwrap_or_default();
    let name = name.rsplit("::").next().unwrap_or(name);
    let shape = shape(n).unwrap_or_else(|| Shape::Unknown(name.to_owned()));
    Curve {
        shape,
        construction,
        blocked: flag(0),
    }
}

fn shape(n: Node<'_, '_>) -> Option<Shape> {
    let c = n.children().find(|c| {
        c.is_element() && !matches!(c.tag_name().name(), "GeoExtensions" | "Construction")
    })?;
    let v = |name: &str| number(c, name);
    let centre = || Some([v("CenterX")?, v("CenterY")?]);
    // a curve seen from behind (its normal down) runs the other way round
    let down = v("NormalZ").is_some_and(|z| z < 0.0);
    // where its own x axis lies: written from 0.18 on, along x before it
    let turn = || {
        let a = v("AngleXU").unwrap_or(0.0);
        if down { std::f64::consts::PI - a } else { a }
    };
    // an arc's two parameters as angles in the sketch, the one before the other
    let run = |by: f64| {
        let (a, b) = (v("StartAngle")?, v("EndAngle")?);
        let (from, mut to) = if down {
            (by - b, by - a)
        } else {
            (by + a, by + b)
        };
        let full = std::f64::consts::TAU;
        while to <= from {
            to += full;
        }
        Some((from, to))
    };
    let positive = |r: f64| (r > 0.0).then_some(r);
    Some(match c.tag_name().name() {
        "GeomPoint" => Shape::Point([v("X")?, v("Y")?]),
        "LineSegment" => Shape::Line([v("StartX")?, v("StartY")?], [v("EndX")?, v("EndY")?]),
        "Circle" => Shape::Circle {
            centre: centre()?,
            radius: positive(v("Radius")?)?,
        },
        "ArcOfCircle" => {
            let (from, to) = run(turn())?;
            Shape::Arc {
                centre: centre()?,
                radius: positive(v("Radius")?)?,
                from,
                to,
            }
        }
        "Ellipse" => Shape::Ellipse {
            centre: centre()?,
            major: positive(v("MajorRadius")?)?,
            minor: positive(v("MinorRadius")?)?,
            angle: turn(),
        },
        "ArcOfEllipse" => {
            let (from, to) = run(0.0)?;
            Shape::EllipseArc {
                centre: centre()?,
                major: positive(v("MajorRadius")?)?,
                minor: positive(v("MinorRadius")?)?,
                angle: turn(),
                from,
                to,
            }
        }
        "BSplineCurve" => {
            let mut poles = vec![];
            let mut weights = vec![];
            let mut knots = vec![];
            let mut multiplicities = vec![];
            for k in c.children().filter(|k| k.is_element()) {
                match k.tag_name().name() {
                    "Pole" => {
                        poles.push([number(k, "X")?, number(k, "Y")?]);
                        weights.push(number(k, "Weight").unwrap_or(1.0));
                    }
                    "Knot" => {
                        knots.push(number(k, "Value")?);
                        multiplicities.push(u32::try_from(whole(k, "Mult")?).ok()?);
                    }
                    _ => {}
                }
            }
            let degree = u32::try_from(whole(c, "Degree")?).ok()?;
            if poles.len() < 2 || knots.len() < 2 || !(1..=25).contains(&degree) {
                return None;
            }
            Shape::Spline {
                poles,
                weights,
                knots,
                multiplicities,
                degree,
                periodic: matches!(c.attribute("IsPeriodic"), Some("1" | "true")),
            }
        }
        _ => return None,
    })
}
