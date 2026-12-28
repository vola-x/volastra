//! Hole (Hole Wizard kept simple), as the app's kernel builds it
//! (`holes.build_hole`) over FreeCAD's `PartDesign::Hole`
//! (FeatureHole.cpp, `execute` 1772): only what the app's Hole offers, an
//! ISO metric size and fit, a clearance hole, a counterbore (for a socket
//! head cap screw, ISO 4762), a countersink (for a flat head screw, ISO
//! 10642) or a tapped hole drilled at the tap size (its thread cosmetic:
//! not modelled), blind with FreeCAD's 118° drill point or through all,
//! at a sketch's points and circles' centres or at points on a flat face.
//!
//! Ported: the sizes (FreeCAD's tables: ISO 273's clearance holes, ISO
//! 2306's tap drills, ISO 4762's counterbores, ISO 10642's countersinks,
//! and its rules of thumb where a table has no row), the profile turned
//! into one hole (`execute`, 1838-2075), a hole at each place (`findHoles`
//! 2250) and the cut, refined (`refineShapeIfActive`, FreeCAD's default
//! RefineModel). The drilling way as the kernel's: against the profile's
//! normal unless only the other way meets material.

use crate::bodies::{Bodies, box_of, naming_failure, occt_failure};
use crate::resolve::{Cx, Pick};
use crate::target::Target;
use cad_model::{BuildError, ObjectId};
use cad_occt::geom::Curve;
use cad_occt::{Boolean, Cancel, Shape};
use cad_topo::{NamedShape, name};
use cad_words::features::hole as words;
use serde::{Deserialize, Serialize};

/// What kind of hole (the protocol's `HoleType`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoleKind {
    /// A clearance hole for the size's screw.
    #[default]
    Simple,
    Counterbore,
    Countersink,
    Tapped,
}

/// How close a clearance hole fits its screw (ISO 273: Fine, Medium,
/// Coarse; FreeCAD's ThreadFit).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoleFit {
    Close,
    #[default]
    Normal,
    Loose,
}

/// How deep it goes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "end", rename_all = "snake_case")]
pub enum HoleEnd {
    /// `depth` mm from where it starts to the drill point's shoulder.
    Blind {
        depth: f64,
    },
    ThroughAll,
}

/// Where its holes go. (A face's reference is big; a hole has one.)
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum HoleAt {
    /// At every point and every circle's centre of a sketch (construction
    /// ones left out).
    Sketch { sketch: ObjectId },
    /// At points on a flat face, kept in the frame FreeCAD attaches the
    /// kernel's sketch of them to the face by ([`flat_face_frame`]), so
    /// they move with the face as they do there.
    Face { face: Target, points: Vec<[f64; 2]> },
    /// At points clicked on a flat face, kept in a sketch of its own on the
    /// face (absorbed under it), where they can be dimensioned: built as a
    /// sketch's points, edited as clicks on the face.
    Positions { sketch: ObjectId },
}

impl HoleAt {
    /// The sketch its places are read from, its own or the user's.
    pub fn sketch(&self) -> Option<ObjectId> {
        match self {
            HoleAt::Sketch { sketch } | HoleAt::Positions { sketch } => Some(*sketch),
            HoleAt::Face { .. } => None,
        }
    }
}

/// A hole feature: holes of one size and kind at places, drilled into the
/// body under them. A join: it reads the part where it is (which body is
/// under its first place), and changes that body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hole {
    /// The features whose bodies make the part at its place.
    pub bases: Vec<ObjectId>,
    pub at: HoleAt,
    /// Kept as `type`: a feature's `kind` is its own (`Feature`'s tag).
    #[serde(default, rename = "type")]
    pub kind: HoleKind,
    /// An ISO metric size: "M6".
    pub size: String,
    #[serde(default)]
    pub fit: HoleFit,
    pub end: HoleEnd,
    /// The bodies its holes may cut, and no others (a feature
    /// scope): none, every body they take from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<ObjectId>,
}

impl Hole {
    pub fn links(&self) -> Vec<ObjectId> {
        let mut v = self.bases.clone();
        if let Some(sketch) = self.at.sketch()
            && !v.contains(&sketch)
        {
            v.push(sketch);
        }
        v
    }

    /// Its name, but its number (the kernel's
    /// `label_base`): "M6 Clearance Hole", "M6 Counterbore", "M6
    /// Countersink", "M6x1.0 Tapped Hole".
    pub fn label_base(&self) -> String {
        match self.kind {
            HoleKind::Counterbore => format!("{} Counterbore", self.size),
            HoleKind::Countersink => format!("{} Countersink", self.size),
            HoleKind::Tapped => format!(
                "{} Tapped Hole",
                thread(&self.size).map_or(self.size.as_str(), |t| t.name)
            ),
            HoleKind::Simple => format!("{} Clearance Hole", self.size),
        }
    }
}

/// One ISO metric coarse thread (FreeCAD's `threadDescription`, ISO 2306's
/// tap drills): its name, diameter, pitch and tap drill.
#[derive(Clone, Copy, Debug)]
pub struct Thread {
    pub name: &'static str,
    pub diameter: f64,
    pub pitch: f64,
    pub tap_drill: f64,
}

const fn t(name: &'static str, diameter: f64, pitch: f64, tap_drill: f64) -> Thread {
    Thread {
        name,
        diameter,
        pitch,
        tap_drill,
    }
}

/// FeatureHole.cpp:121-143, ISO metric regular.
pub const THREADS: [Thread; 40] = [
    t("M1x0.25", 1.0, 0.25, 0.75),
    t("M1.1x0.25", 1.1, 0.25, 0.85),
    t("M1.2x0.25", 1.2, 0.25, 0.95),
    t("M1.4x0.3", 1.4, 0.30, 1.10),
    t("M1.6x0.35", 1.6, 0.35, 1.25),
    t("M1.8x0.35", 1.8, 0.35, 1.45),
    t("M2x0.4", 2.0, 0.40, 1.60),
    t("M2.2x0.45", 2.2, 0.45, 1.75),
    t("M2.5x0.45", 2.5, 0.45, 2.05),
    t("M3x0.5", 3.0, 0.50, 2.50),
    t("M3.5x0.6", 3.5, 0.60, 2.90),
    t("M4x0.7", 4.0, 0.70, 3.30),
    t("M4.5x0.75", 4.5, 0.75, 3.70),
    t("M5x0.8", 5.0, 0.80, 4.20),
    t("M6x1.0", 6.0, 1.00, 5.00),
    t("M7x1.0", 7.0, 1.00, 6.00),
    t("M8x1.25", 8.0, 1.25, 6.80),
    t("M9x1.25", 9.0, 1.25, 7.80),
    t("M10x1.5", 10.0, 1.50, 8.50),
    t("M11x1.5", 11.0, 1.50, 9.50),
    t("M12x1.75", 12.0, 1.75, 10.20),
    t("M14x2.0", 14.0, 2.00, 12.00),
    t("M16x2.0", 16.0, 2.00, 14.00),
    t("M18x2.5", 18.0, 2.50, 15.50),
    t("M20x2.5", 20.0, 2.50, 17.50),
    t("M22x2.5", 22.0, 2.50, 19.50),
    t("M24x3.0", 24.0, 3.00, 21.00),
    t("M27x3.0", 27.0, 3.00, 24.00),
    t("M30x3.5", 30.0, 3.50, 26.50),
    t("M33x3.5", 33.0, 3.50, 29.50),
    t("M36x4.0", 36.0, 4.00, 32.00),
    t("M39x4.0", 39.0, 4.00, 35.00),
    t("M42x4.5", 42.0, 4.50, 37.50),
    t("M45x4.5", 45.0, 4.50, 40.50),
    t("M48x5.0", 48.0, 5.00, 43.00),
    t("M52x5.0", 52.0, 5.00, 47.00),
    t("M56x5.5", 56.0, 5.50, 50.50),
    t("M60x5.5", 60.0, 5.50, 54.50),
    t("M64x6.0", 64.0, 6.00, 58.00),
    t("M68x6.0", 68.0, 6.00, 62.00),
];

/// ISO 273's clearance holes: (screw, fine, medium, coarse), FeatureHole.cpp:368.
pub const CLEARANCE: [[f64; 4]; 51] = [
    [1.0, 1.1, 1.2, 1.3],
    [1.2, 1.3, 1.4, 1.5],
    [1.4, 1.5, 1.6, 1.8],
    [1.6, 1.7, 1.8, 2.0],
    [1.8, 2.0, 2.1, 2.2],
    [2.0, 2.2, 2.4, 2.6],
    [2.5, 2.7, 2.9, 3.1],
    [3.0, 3.2, 3.4, 3.6],
    [3.5, 3.7, 3.9, 4.2],
    [4.0, 4.3, 4.5, 4.8],
    [4.5, 4.8, 5.0, 5.3],
    [5.0, 5.3, 5.5, 5.8],
    [6.0, 6.4, 6.6, 7.0],
    [7.0, 7.4, 7.6, 8.0],
    [8.0, 8.4, 9.0, 10.0],
    [10.0, 10.5, 11.0, 12.0],
    [12.0, 13.0, 13.5, 14.5],
    [14.0, 15.0, 15.5, 16.5],
    [16.0, 17.0, 17.5, 18.5],
    [18.0, 19.0, 20.0, 21.0],
    [20.0, 21.0, 22.0, 24.0],
    [22.0, 23.0, 24.0, 26.0],
    [24.0, 25.0, 26.0, 28.0],
    [27.0, 28.0, 30.0, 32.0],
    [30.0, 31.0, 33.0, 35.0],
    [33.0, 34.0, 36.0, 38.0],
    [36.0, 37.0, 39.0, 42.0],
    [39.0, 40.0, 42.0, 45.0],
    [42.0, 43.0, 45.0, 48.0],
    [45.0, 46.0, 48.0, 52.0],
    [48.0, 50.0, 52.0, 56.0],
    [52.0, 54.0, 56.0, 62.0],
    [56.0, 58.0, 62.0, 66.0],
    [60.0, 62.0, 66.0, 70.0],
    [64.0, 66.0, 70.0, 74.0],
    [68.0, 70.0, 74.0, 78.0],
    [72.0, 74.0, 78.0, 82.0],
    [76.0, 78.0, 82.0, 86.0],
    [80.0, 82.0, 86.0, 91.0],
    [85.0, 87.0, 91.0, 96.0],
    [90.0, 93.0, 96.0, 101.0],
    [95.0, 98.0, 101.0, 107.0],
    [100.0, 104.0, 107.0, 112.0],
    [105.0, 109.0, 112.0, 117.0],
    [110.0, 114.0, 117.0, 122.0],
    [115.0, 119.0, 122.0, 127.0],
    [120.0, 124.0, 127.0, 132.0],
    [125.0, 129.0, 132.0, 137.0],
    [130.0, 134.0, 137.0, 144.0],
    [140.0, 144.0, 147.0, 155.0],
    [150.0, 155.0, 158.0, 165.0],
];

/// ISO 4762's counterbores: (thread, diameter, depth), FreeCAD's
/// Resources/Hole/iso4762.json.
pub const COUNTERBORES: [(&str, f64, f64); 24] = [
    ("M1.6x0.35", 3.5, 1.7),
    ("M2x0.4", 4.3, 2.1),
    ("M2.5x0.45", 5.0, 3.0),
    ("M3x0.5", 6.0, 3.4),
    ("M3.5x0.6", 6.5, 3.9),
    ("M4x0.7", 8.0, 4.4),
    ("M5x0.8", 10.0, 5.4),
    ("M6x1.0", 11.0, 6.4),
    ("M8x1.25", 15.0, 8.6),
    ("M10x1.5", 18.0, 10.6),
    ("M12x1.75", 20.0, 12.6),
    ("M14x2.0", 24.0, 14.6),
    ("M16x2.0", 26.0, 16.6),
    ("M18x2.5", 30.0, 18.6),
    ("M20x2.5", 33.0, 20.6),
    ("M22x2.5", 36.0, 22.8),
    ("M24x3.0", 40.0, 24.8),
    ("M30x3.5", 50.0, 31.0),
    ("M33x3.5", 54.0, 34.0),
    ("M36x4.0", 58.0, 37.0),
    ("M42x4.5", 69.0, 43.0),
    ("M48x5.0", 78.0, 49.0),
    ("M56x5.5", 90.0, 57.0),
    ("M64x6.0", 103.0, 65.0),
];

/// ISO 10642's countersinks (90°): (thread, diameter), FreeCAD's
/// Resources/Hole/iso10642.json.
pub const COUNTERSINKS: [(&str, f64); 12] = [
    ("M2x0.4", 4.7),
    ("M2.5x0.45", 5.9),
    ("M3x0.5", 6.7),
    ("M4x0.7", 9.0),
    ("M5x0.8", 11.2),
    ("M6x1.0", 13.4),
    ("M8x1.25", 17.9),
    ("M10x1.5", 22.4),
    ("M12x1.75", 26.9),
    ("M14x2.0", 30.8),
    ("M16x2.0", 33.6),
    ("M20x2.5", 40.3),
];

/// The thread an ISO metric size names ("M6" is "M6x1.0"; the kernel's
/// `_thread_size`: the first whose name or diameter part is the size).
pub fn thread(size: &str) -> Option<&'static Thread> {
    THREADS
        .iter()
        .find(|t| t.name == size || t.name.split('x').next() == Some(size))
}

/// A hole's sizes, as FreeCAD's Hole works them out (`determineDiameter`
/// 1053, `updateHoleCutParams` 693, `calculateAndSetCounterbore` 2568,
/// `calculateAndSetCountersink` 2579): its diameter, and a counterbore's
/// or countersink's diameter, depth and full angle (degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    pub diameter: f64,
    pub cut: Option<(f64, f64, f64)>,
}

pub fn sizes(kind: HoleKind, size: &str, fit: HoleFit) -> Result<Sizes, cad_words::Text> {
    let th = thread(size).ok_or_else(|| words::size_is_not_an_iso_metric(size))?;
    let diameter = if kind == HoleKind::Tapped {
        // drilled at the tap size (ModelThread off: no clearance added)
        th.tap_drill
    } else {
        // ISO 273, or FreeCAD's factors where it has no row (M2.2, M9 ...)
        let (column, factor) = match fit {
            HoleFit::Normal => (2, 1.10),
            HoleFit::Close => (1, 1.06),
            HoleFit::Loose => (3, 1.16),
        };
        CLEARANCE
            .iter()
            .find(|r| r[0] == th.diameter)
            .map_or(th.diameter * factor, |r| r[column])
    };
    let cut = match kind {
        HoleKind::Counterbore => Some(match COUNTERBORES.iter().find(|(n, ..)| *n == th.name) {
            Some((_, d, k)) => (*d, *k, 90.0),
            // FreeCAD's rule of thumb, from the hole's diameter
            None => (1.5 * diameter + 1.0, diameter, 90.0),
        }),
        HoleKind::Countersink => Some(match COUNTERSINKS.iter().find(|(n, _)| *n == th.name) {
            Some((_, d)) => (*d, 0.0, 90.0),
            None => (2.24 * diameter, 0.0, 90.0),
        }),
        _ => None,
    };
    Ok(Sizes { diameter, cut })
}

/// FreeCAD's drill point (`DrillPoint` Angled, `DrillPointAngle` 118°,
/// the point not counted in the depth: `DrillForDepth` off).
const DRILL_POINT: f64 = 118.0;

/// Where two lines in the profile's plane meet (FeatureHole.cpp's
/// `computeIntersection` 1671, its arithmetic): the line through `a` and
/// `b`, the line through `c` and `d`; none when they are parallel.
fn intersection(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<[f64; 2]> {
    let (vx1, vy1) = (a[0] - b[0], a[1] - b[1]);
    let (vx2, vy2) = (c[0] - d[0], c[1] - d[1]);
    let (x1, y1, x2, y2) = (a[0], a[1], c[0], c[1]);
    let det = (vx1 * -vy2) - (-vx2 * vy1);
    if det == 0.0 {
        return None;
    }
    let f = 1.0 / det;
    let t1 = -vy2 * f * (x2 - x1) + vx2 * f * (y2 - y1);
    Some([x1 + t1 * vx1, y1 + t1 * vy1])
}

/// The hole's half profile, (x out from the axis, z along it, the hole
/// going to negative z), as FreeCAD's `execute` lays it out (1872-2016):
/// from the axis at the top out to the counterbore's or countersink's
/// edge or the hole's wall, down the counterbore, the countersink's cone to
/// the wall, down the wall, across the drill point to the axis; joined
/// back to the start by `hole_proto`. FreeCAD's words when it does not
/// fit.
pub fn profile(sizes: &Sizes, length: f64) -> Result<Vec<[f64; 2]>, cad_words::Msg> {
    // not tapered: the taper's angle a right angle (its tan huge, not
    // infinite: FreeCAD's arithmetic)
    let taper = 90f64.to_radians();
    let radius = sizes.diameter / 2.0;
    let radius_bottom = radius - length / taper.tan();
    let mut pts: Vec<[f64; 2]> = vec![[0.0, 0.0]];
    if let Some((cut_diameter, cut_depth, angle)) = sizes.cut {
        let cut_radius = cut_diameter / 2.0;
        // a counterbore is drawn as a countersink of 90 degrees; a
        // countersink has no depth of its own
        let counterbore = cut_depth > 0.0;
        let sink = if counterbore {
            90f64.to_radians()
        } else {
            (angle / 2.0).to_radians()
        };
        let depth = if counterbore { cut_depth } else { 0.0 };
        if cut_radius < radius {
            return Err(words::HOLE_ERROR_HOLE_CUT_DIAMETER_TOO);
        }
        if depth > length {
            return Err(words::HOLE_ERROR_HOLE_CUT_DEPTH_MUST);
        }
        pts.push([cut_radius, 0.0]);
        if depth > 0.0 {
            pts.push([cut_radius, -depth]);
        }
        let at = intersection(
            [cut_radius, -depth],
            [cut_radius - sink.sin(), -sink.cos() - depth],
            [radius, 0.0],
            [radius_bottom, -length],
        )
        .ok_or(words::HOLE_ERROR_INVALID_COUNTERSINK)?;
        if -length > at[1] {
            return Err(words::HOLE_ERROR_INVALID_COUNTERSINK);
        }
        pts.push(at);
    } else {
        pts.push([radius, 0.0]);
    }
    let drill = ((180.0 - DRILL_POINT) / 2.0).to_radians();
    pts.push([radius_bottom, -length]);
    pts.push([0.0, -length - radius * drill.tan()]);
    Ok(pts)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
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

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let n = dot(v, v).sqrt();
    (n.is_finite() && n > 1e-12).then(|| [v[0] / n, v[1] / n, v[2] / n])
}

/// FreeCAD's `computePerpendicular` (2212): the profile's x direction,
/// square to the hole's axis.
fn perpendicular(z: [f64; 3]) -> [f64; 3] {
    const CONFUSION: f64 = 1e-7;
    let x = if (z[2] - z[0]).abs() > CONFUSION {
        [z[2], 0.0, -z[0]]
    } else if (z[2] - z[1]).abs() > CONFUSION {
        [z[1], -z[0], 0.0]
    } else {
        [0.0, -z[2], z[1]]
    };
    unit(x).unwrap_or([1.0, 0.0, 0.0])
}

/// The frame FreeCAD attaches a sketch to a flat face by (Attacher.cpp,
/// `mmFlatFace` 1652 and `placementFactory` 447, its support's placement
/// the part's own): its normal the face's, out of the material; its origin
/// the part's origin brought onto the face's plane; its x the support's
/// axis the normal is nearest put square to it (+Y or -Y nearest X, -X or
/// +X nearest Y, +X nearest Z, the first of a tie). (origin, x, y, normal).
pub fn flat_face_frame(on_plane: [f64; 3], normal: [f64; 3]) -> Option<[[f64; 3]; 4]> {
    let n = unit(normal)?;
    let along = dot(n, on_plane);
    let origin = [n[0] * along, n[1] * along, n[2] * along];
    let a = [n[0].abs(), n[1].abs(), n[2].abs()];
    let near = if a[0] >= a[1] && a[0] >= a[2] {
        0
    } else if a[1] >= a[2] {
        1
    } else {
        2
    };
    let vx = match near {
        0 if n[0] > 0.0 => [0.0, 1.0, 0.0],
        0 => [0.0, -1.0, 0.0],
        1 if n[1] > 0.0 => [-1.0, 0.0, 0.0],
        1 => [1.0, 0.0, 0.0],
        _ => [1.0, 0.0, 0.0],
    };
    // gp_Ax3(origin, n, vx): x is vx put square to n
    let x = unit(cross(n, cross(vx, n)))?;
    let y = cross(n, x);
    if !origin.iter().all(|v| v.is_finite()) {
        return None;
    }
    Some([origin, x, y, n])
}

/// A straight edge between two points.
fn segment(a: [f64; 3], b: [f64; 3]) -> Option<Shape> {
    let h = Curve::segment(a, b)?.to_occt().ok()?;
    let (f, l, _, _) = h.range().ok()?;
    h.edge(f, l).ok()
}

/// Whether the segment from `a` to `b` meets the box `lo`..`hi` (slabs).
fn segment_meets_box(a: [f64; 3], b: [f64; 3], lo: [f64; 3], hi: [f64; 3]) -> bool {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for k in 0..3 {
        let d = b[k] - a[k];
        if d.abs() < 1e-15 {
            if a[k] < lo[k] || a[k] > hi[k] {
                return false;
            }
            continue;
        }
        let (mut u, mut v) = ((lo[k] - a[k]) / d, (hi[k] - a[k]) / d);
        if u > v {
            std::mem::swap(&mut u, &mut v);
        }
        t0 = t0.max(u);
        t1 = t1.min(v);
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// Whether the line from `a` to `b` touches `body` (the kernel's
/// `distToShape(...)[0] < 1e-6`): its box first, then where the line
/// crosses a face, then, for a line that may only graze one, the distance.
fn line_meets(body: &NamedShape, a: [f64; 3], b: [f64; 3]) -> bool {
    let (mut lo, mut hi) = box_of(body);
    for k in 0..3 {
        lo[k] -= 1e-6;
        hi[k] += 1e-6;
    }
    if !segment_meets_box(a, b, lo, hi) {
        return false;
    }
    if cad_occt::solids::line_hits(&body.shape, a, b) {
        return true;
    }
    segment(a, b)
        .and_then(|l| l.distance_to(&body.shape).ok())
        .is_some_and(|x| x < 1e-6)
}

/// Whether the line from just off `point` along `d` meets `body`'s
/// material (the kernel's `_meets`).
fn meets(body: &NamedShape, point: [f64; 3], d: [f64; 3]) -> bool {
    let start = [
        point[0] + 0.01 * d[0],
        point[1] + 0.01 * d[1],
        point[2] + 0.01 * d[2],
    ];
    let end = [
        start[0] + 1e4 * d[0],
        start[1] + 1e4 * d[1],
        start[2] + 1e4 * d[2],
    ];
    line_meets(body, start, end)
}

/// Where a hole feature's holes go now: each place and its lasting key
/// (its sketch curve's tag, its point's place in the list), the normal of
/// the plane they are on, and their body where it is said: the face's
/// picked (`picked`, which no other body stands in for), or the face's
/// their sketch is on.
struct Places {
    points: Vec<([f64; 3], u64)>,
    normal: [f64; 3],
    body: Option<ObjectId>,
    picked: bool,
}

/// Where a sketch puts holes: its points and its circles' centres,
/// construction left out (FreeCAD's BaseProfileType 3, the kernel's
/// `_points_of`), in the sketch's order, each with its curve's tag.
pub fn hole_places(s: &crate::Sketch) -> Vec<([f64; 3], u64)> {
    use cad_protocol::sketch::Geometry as G;
    let mut points = vec![];
    for (item, tag) in s.state.geometry.iter().zip(&s.tags) {
        if item.construction {
            continue;
        }
        match &item.geometry {
            G::Point { at } => points.push((s.plane.place(*at), *tag)),
            G::Circle { center, .. } => points.push((s.plane.place(*center), *tag)),
            _ => {}
        }
    }
    points
}

/// A point of a flat face's frame (`flat_face_frame`'s) in the model.
pub fn on_frame(frame: &[[f64; 3]; 4], p: [f64; 2]) -> [f64; 3] {
    let [origin, x, y, _] = frame;
    [
        origin[0] + p[0] * x[0] + p[1] * y[0],
        origin[1] + p[0] * x[1] + p[1] * y[1],
        origin[2] + p[0] * x[2] + p[1] * y[2],
    ]
}

/// A point of the model in a flat face's frame (on its plane: its height
/// over it dropped).
pub fn in_frame(frame: &[[f64; 3]; 4], p: [f64; 3]) -> [f64; 2] {
    let [origin, x, y, _] = frame;
    let d = sub(p, *origin);
    [dot(d, *x), dot(d, *y)]
}

fn places(cx: &Cx<'_>, at: &HoleAt) -> Result<Places, BuildError> {
    match at {
        HoleAt::Sketch { sketch } | HoleAt::Positions { sketch } => {
            let s = (cx.sketch)(*sketch).ok_or_else(|| {
                BuildError::new(words::MISSING_GEOMETRY, words::THE_SKETCH_OF_ITS_PLACES_IS)
            })?;
            Ok(Places {
                points: hole_places(&s),
                normal: s.plane.normal,
                body: s
                    .on
                    .as_ref()
                    .map(|o| o.face.on(cx.bodies).0.map_or(o.face.body, |b| b.id)),
                picked: false,
            })
        }
        HoleAt::Face { face, points } => {
            let pick = Pick::Element {
                target: face.clone(),
            };
            let (body, i) = crate::resolve::one("face", crate::resolve::flat_face(cx, &pick))?;
            let f = body.shape.topology.faces[i as usize - 1];
            let frame = flat_face_frame(f.location, f.direction).ok_or_else(|| {
                BuildError::new(words::NO_NORMAL, words::THE_FACE_THE_HOLES_GO_ON)
            })?;
            let points = points
                .iter()
                .enumerate()
                .map(|(k, p)| (on_frame(&frame, *p), k as u64))
                .collect();
            Ok(Places {
                points,
                normal: frame[3],
                body: Some(body.id),
                picked: true,
            })
        }
    }
}

/// The way a hole's drill goes at `first` (its first place) on a plane of
/// normal `n`, into `body`: what its handle shows.
pub fn drill_direction(body: Option<&NamedShape>, first: [f64; 3], n: [f64; 3]) -> [f64; 3] {
    let n = unit(n).unwrap_or([0.0, 0.0, 1.0]);
    let z = body.map_or(n, |b| drill_axis(b, first, n));
    z.map(|c| -c)
}

/// The body a hole's places go into: the solid whose face the places are
/// on, where they say one (`on`: the face its sketch is on; every hole
/// clicked on a face keeps its places so) and the line through `point`
/// along `n` meets it, else the first solid that line meets
/// ([`body_under`]). Of two bodies stacked, the line meets both, and the
/// first made was taken for the one the holes were clicked on; a face's body the places have left (cut away from
/// under them) gives way to the one under them, as before.
pub fn body_of_places<'a>(
    bodies: impl IntoIterator<Item = &'a crate::Body>,
    on: Option<ObjectId>,
    point: [f64; 3],
    n: [f64; 3],
) -> Option<&'a crate::Body> {
    let bodies: Vec<&crate::Body> = bodies.into_iter().collect();
    on.and_then(|id| {
        bodies
            .iter()
            .copied()
            .filter(|b| b.id == id && b.shape.topology.solids > 0)
            .find(|b| on_line(b, point, n))
    })
    .or_else(|| body_under(bodies, point, n))
}

/// The first solid body the line through `point` along `n` meets (the
/// kernel's `_body_under`).
pub fn body_under<'a>(
    bodies: impl IntoIterator<Item = &'a crate::Body>,
    point: [f64; 3],
    n: [f64; 3],
) -> Option<&'a crate::Body> {
    bodies
        .into_iter()
        .filter(|x| x.shape.topology.solids > 0)
        .find(|x| on_line(x, point, n))
}

/// Whether the line through `point` along `n`, either way, meets `body`.
fn on_line(body: &crate::Body, point: [f64; 3], n: [f64; 3]) -> bool {
    let a = [
        point[0] - 1e4 * n[0],
        point[1] - 1e4 * n[1],
        point[2] - 1e4 * n[2],
    ];
    let b = [
        point[0] + 1e4 * n[0],
        point[1] + 1e4 * n[1],
        point[2] + 1e4 * n[2],
    ];
    line_meets(&body.shape, a, b)
}

/// The hole's axis, the drill going against it (FreeCAD's zDir): the
/// plane's normal, turned (`Reversed`) when only that way meets the body's
/// material (the kernel's rule).
fn drill_axis(body: &NamedShape, first: [f64; 3], n: [f64; 3]) -> [f64; 3] {
    let minus = [-n[0], -n[1], -n[2]];
    let reversed = !meets(body, first, minus) && meets(body, first, n);
    if reversed { minus } else { n }
}

/// Builds a hole feature on the bodies before it (`cx`'s): the bodies
/// after it (its body cut), its holes as one shape (its tool: what it
/// cuts), and what its references found.
///
/// Not carried: FreeCAD keeps the first solid of what its hole leaves
/// (`Feature::getSolid`, Feature.cpp:197; outside a Body too, its single
/// solid rule then enforced, 383), so a hole that cuts its body in two
/// drops a piece without a word. Every piece stays here, the body's, as a
/// cut's do. And a hole that takes nothing from the body (a sketch above
/// it, too shallow to reach it) is refused, where FreeCAD makes nothing
/// of it and says nothing.
pub fn hole(
    feature: u64,
    h: &Hole,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, NamedShape, crate::Resolved), BuildError> {
    let before = cx.bodies;
    let sizes =
        sizes(h.kind, &h.size, h.fit).map_err(|e| BuildError::new(words::NO_SUCH_SIZE, e))?;
    let places = places(cx, &h.at)?;
    let verdicts = cx.take_verdicts();
    let Some(&(first, _)) = places.points.first() else {
        return Err(BuildError::new(
            words::NO_PLACES,
            match h.at {
                HoleAt::Sketch { .. } => words::ITS_SKETCH_HAS_NO_POINTS_TO,
                HoleAt::Face { .. } | HoleAt::Positions { .. } => {
                    words::CLICK_ON_THE_FACE_WHERE_EACH
                }
            },
        ));
    };
    if places
        .points
        .iter()
        .any(|(p, _)| p.iter().any(|x| !x.is_finite()))
    {
        return Err(BuildError::new(
            words::NOT_A_PLACE,
            words::A_HOLES_PLACE_IS_NOT_A,
        ));
    }
    let n = unit(places.normal)
        .ok_or_else(|| BuildError::new(words::NO_NORMAL, words::THE_PLANE_THE_HOLES_ARE_ON))?;
    let body = match places.body {
        Some(id) if places.picked => before.get(id),
        on => body_of_places(before.iter(), on, first, n),
    }
    .filter(|b| b.shape.topology.solids > 0)
    .ok_or_else(|| BuildError::new(words::NOTHING_UNDER_IT, words::NO_SOLID_BODY_IS_UNDER_THE))?;
    let z = drill_axis(&body.shape, first, n);
    // the bodies the holes may cut: one named that is gone passed over,
    // refused where all of them are
    if !h.only.is_empty() {
        before.reached(&h.only)?;
    }
    let reaches = |id: ObjectId| h.only.is_empty() || h.only.contains(&id);
    let length = match h.end {
        HoleEnd::Blind { depth } => {
            if !depth.is_finite() {
                return Err(BuildError::new(
                    words::NO_DEPTH,
                    words::ITS_DEPTH_IS_NOT_A_NUMBER,
                ));
            }
            if depth < 1e-6 {
                return Err(BuildError::new(
                    words::NO_DEPTH,
                    words::A_HOLE_NEEDS_A_DEPTH,
                ));
            }
            depth
        }
        HoleEnd::ThroughAll => {
            // ProfileBased::getThroughAllLength (FeatureSketchBased.cpp
            // 1111): twice the diagonal of the body's and its places' box,
            // and a hundredth more
            let (mut lo, mut hi) = box_of(&body.shape);
            for (p, _) in &places.points {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            // and every other body it may cut that a drill line runs into,
            // so it goes through all of them; none, the
            // length as it was
            let reach = |b: &&crate::bodies::Body| b.id != body.id && reaches(b.id);
            let (mut alo, mut ahi) = (lo, hi);
            for b in before.solids().filter(reach) {
                let (blo, bhi) = box_of(&b.shape);
                for k in 0..3 {
                    alo[k] = alo[k].min(blo[k]);
                    ahi[k] = ahi[k].max(bhi[k]);
                }
            }
            let far = 2.02 * dot(sub(ahi, alo), sub(ahi, alo)).sqrt();
            let r = sizes.diameter.max(sizes.cut.map_or(0.0, |c| c.0)) / 2.0;
            for b in before.solids().filter(reach) {
                let (mut blo, mut bhi) = box_of(&b.shape);
                for k in 0..3 {
                    blo[k] -= r;
                    bhi[k] += r;
                }
                let on_line = places.points.iter().any(|(p, _)| {
                    let end = [p[0] - far * z[0], p[1] - far * z[1], p[2] - far * z[2]];
                    segment_meets_box(*p, end, blo, bhi)
                });
                if on_line {
                    let (blo, bhi) = box_of(&b.shape);
                    for k in 0..3 {
                        lo[k] = lo[k].min(blo[k]);
                        hi[k] = hi[k].max(bhi[k]);
                    }
                }
            }
            2.02 * dot(sub(hi, lo), sub(hi, lo)).sqrt()
        }
    };
    let pts = profile(&sizes, length).map_err(|e| {
        let message = if e == words::HOLE_ERROR_HOLE_CUT_DEPTH_MUST {
            words::THE_COUNTERBORE_IS_DEEPER_THAN_THE
        } else {
            words::THE_HOLE_DOES_NOT_FIT_THERE
        };
        BuildError::new(words::DOES_NOT_FIT, message).detail(e.text())
    })?;
    let x = perpendicular(z);
    let one = cad_occt::solids::hole_proto(&pts, z, x)
        .map_err(|e| occt_failure(e, words::DOES_NOT_FIT, words::THE_HOLE_DOES_NOT_FIT_THERE))?;
    let seed = cad_topo::IdHasher::new("hole").number(feature).finish().0 as u64;
    let proto = NamedShape::roots(seed, one)
        .map_err(naming_failure)?
        .owned_by(feature);
    // a hole at each place, each named by its place's lasting key (a
    // sketch's curve, a face's point), so one added or taken away renames
    // none of the others
    let mut holes: Vec<NamedShape> = Vec::with_capacity(places.points.len());
    for (p, key) in &places.points {
        if cancel.is_cancelled() {
            return Err(BuildError::cancelled());
        }
        holes.push(
            cad_topo::moved(
                feature,
                &format!("hole.{key}"),
                &proto,
                cad_occt::translation(*p),
                true,
            )
            .map_err(naming_failure)?,
        );
    }
    // the holes as one shape: its tool (what a pattern of it copies), and
    // what the cut's history is read against
    let tools: Vec<&NamedShape> = holes.iter().collect();
    let shapes: Vec<&Shape> = holes.iter().map(|x| &x.shape).collect();
    let tool = {
        let all = cad_occt::compound_of(&shapes, &[]).map_err(|e| {
            occt_failure(e, words::DOES_NOT_FIT, words::THE_HOLE_DOES_NOT_FIT_THERE)
        })?;
        name(feature, "hole.tool", &tools, all).map_err(naming_failure)?
    };
    // the body the holes are on first, as it always was, then every other
    // they take from
    let mut out = before.clone();
    let mut any = false;
    if reaches(body.id) {
        match drilled(feature, &body.shape, &tool, &shapes, false, cancel)? {
            Drilled::Missed => {
                return Err(BuildError::new(
                    words::DOES_NOT_TOUCH,
                    words::THE_HOLES_DO_NOT_REACH_THE,
                ));
            }
            Drilled::Cut(done) => out = out.with(body.id, feature, done),
            Drilled::Gone => out = out.without(&[body.id]),
        }
        any = true;
    }
    let boxes: Vec<_> = holes.iter().map(box_of).collect();
    for b in before.solids().filter(|b| b.id != body.id && reaches(b.id)) {
        let bb = box_of(&b.shape);
        if !boxes.iter().any(|h| crate::bodies::boxes_meet(*h, bb)) {
            continue;
        }
        match drilled(feature, &b.shape, &tool, &shapes, true, cancel)? {
            Drilled::Missed => {}
            Drilled::Cut(done) => {
                out = out.with(b.id, feature, done);
                any = true;
            }
            Drilled::Gone => {
                out = out.without(&[b.id]);
                any = true;
            }
        }
    }
    if !any {
        return Err(BuildError::new(
            words::DOES_NOT_TOUCH,
            words::THE_HOLES_DO_NOT_REACH_THE_2,
        ));
    }
    Ok((out, tool, verdicts))
}

/// What the holes did to a body ([`drilled`]).
enum Drilled {
    /// They take nothing from it.
    Missed,
    /// What is left of it, refined.
    Cut(NamedShape),
    /// They take the whole of it: it goes.
    Gone,
}

/// What the holes do to `body`: what is left, refined; gone where they take
/// the whole of it; missed where they take nothing from it: no face of a hole left in it, and for another body than the one
/// the holes are on (`volume`), no volume taken, so a bore ending on its face
/// leaves it as it was. Each hole a tool of its own, as FreeCAD's boolean
/// takes the holes' compound (makeElementBoolean expands it); PartDesign's: no
/// fuzzy.
fn drilled(
    feature: u64,
    body: &NamedShape,
    tool: &NamedShape,
    shapes: &[&Shape],
    volume: bool,
    cancel: &Cancel,
) -> Result<Drilled, BuildError> {
    let made = cad_occt::solids::boolean_plain(Boolean::Cut, &[&body.shape], shapes, cancel)
        .map_err(|e| occt_failure(e, words::DOES_NOT_BUILD, words::THE_HOLES_COULD_NOT_BE_CUT))?;
    // nothing of a hole in what is left: it took nothing from the body
    let reached = made
        .links
        .iter()
        .any(|l| l.input == 1 && l.to_kind == cad_occt::Kind::Face as u8);
    let cut = name(feature, "hole", &[body, tool], made).map_err(naming_failure)?;
    if crate::bodies::gone(&cut) {
        return Ok(Drilled::Gone);
    }
    if !reached || volume && !crate::bodies::took(tool, body, &cut, cancel) {
        return Ok(Drilled::Missed);
    }
    // FreeCAD's PartDesign refines what it makes (RefineModel's default),
    // unchecked (CheckModel is a Part boolean's)
    let made = cad_occt::refine(&cut.shape)
        .map_err(|e| occt_failure(e, words::DOES_NOT_BUILD, words::THE_HOLES_COULD_NOT_BE_CUT))?;
    Ok(Drilled::Cut(
        name(feature, "hole.refine", &[&cut], made).map_err(naming_failure)?,
    ))
}
