//! Geometry: curves and surfaces as Rust enums ([`Curve`],
//! [`Surface`]), made into OCCT's (`Geom_Curve`, `Geom_Surface`)
//! and read back from them through their handles
//! ([`CurveHandle`], [`SurfaceHandle`]).
//!
//! FreeCAD has 54 Geometry classes (Geometry.cpp, Geometry2d.cpp, 12.8K
//! lines), each of which saves, restores, copies and reaches Python on its
//! own, 1.9K lines of persistence alone. Here a curve is a value: its
//! enum is what is saved (serde, one place), compared and sent, and OCCT's
//! object is made from it when an edge or a face needs one. A sketch's
//! geometry is placed into these by the sketch (cad-features).
//!
//! Every description is checked ([`Curve::check`]) before OCCT sees it:
//! FreeCAD's `GeomBSplineCurve::setPole` drops a weight that is not above
//! zero and keeps a weight sum that no longer holds (Geometry.cpp:1521,
//! 1539-1557); a B-spline with such a weight is refused here, saying which.

use crate::ops_ffi::ffi as sys;
use crate::{OcctError, Result, Shape, failed};
use cad_words::occt::geom as words;
use serde::{Deserialize, Serialize};

/// A frame: where it is, its main direction (z) and its x; right-handed
/// (its y is z by x) unless `left`, where its y is x by z. A mirror image's
/// planes, cylinders, cones, spheres and tori are on left-handed frames,
/// their parameters running the other way round: a face's surface
/// described keeps that, else made again it faces the other way. Curves are on right-handed frames only.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub origin: [f64; 3],
    pub z: [f64; 3],
    pub x: [f64; 3],
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left: bool,
}

impl Frame {
    /// The world's frame moved to `origin`.
    pub fn at(origin: [f64; 3]) -> Frame {
        Frame {
            origin,
            z: [0.0, 0.0, 1.0],
            x: [1.0, 0.0, 0.0],
            left: false,
        }
    }

    /// A right-handed frame at `origin` with its z and x.
    pub fn new(origin: [f64; 3], z: [f64; 3], x: [f64; 3]) -> Frame {
        Frame {
            origin,
            z,
            x,
            left: false,
        }
    }

    fn flat(&self) -> [f64; 9] {
        let [a, b, c] = self.origin;
        let [d, e, f] = self.z;
        let [g, h, i] = self.x;
        [a, b, c, d, e, f, g, h, i]
    }

    fn of(f: [f64; 9]) -> Frame {
        Frame::new([f[0], f[1], f[2]], [f[3], f[4], f[5]], [f[6], f[7], f[8]])
    }
}

/// A curve in space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Curve {
    /// Infinite: the point at parameter 0 and its unit direction.
    Line {
        origin: [f64; 3],
        direction: [f64; 3],
    },
    /// Parameter the angle from `frame.x` about `frame.z`.
    Circle {
        frame: Frame,
        radius: f64,
    },
    /// `major` along `frame.x`.
    Ellipse {
        frame: Frame,
        major: f64,
        minor: f64,
    },
    Hyperbola {
        frame: Frame,
        major: f64,
        minor: f64,
    },
    Parabola {
        frame: Frame,
        focal: f64,
    },
    Bezier {
        poles: Vec<[f64; 3]>,
        /// None: not rational.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        weights: Vec<f64>,
    },
    BSpline {
        degree: u32,
        poles: Vec<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        weights: Vec<f64>,
        knots: Vec<f64>,
        multiplicities: Vec<u32>,
        #[serde(default)]
        periodic: bool,
    },
    /// `basis` from parameter `first` to `last`.
    Trimmed {
        basis: Box<Curve>,
        first: f64,
        last: f64,
    },
    /// `basis` offset `distance` square to it and to `direction`.
    Offset {
        basis: Box<Curve>,
        distance: f64,
        direction: [f64; 3],
    },
}

/// Why a description is no curve or surface.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum GeomError {
    #[error("{0}")]
    Invalid(cad_words::Text),
    #[error(transparent)]
    Occt(#[from] OcctError),
}

impl GeomError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later.
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::Invalid(why) => why.clone(),
            Self::Occt(e) => e.text(),
        }
    }
}

fn invalid<T>(why: impl Into<cad_words::Text>) -> std::result::Result<T, GeomError> {
    Err(GeomError::Invalid(why.into()))
}

fn finite(v: &[f64]) -> bool {
    v.iter().all(|x| x.is_finite())
}

fn length(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// A curve's frame: right-handed (OCCT's conics are on `gp_Ax2`).
fn check_curve_frame(f: &Frame) -> std::result::Result<(), GeomError> {
    if f.left {
        return invalid(words::A_CURVES_FRAME_IS_RIGHT_HANDED);
    }
    check_frame(f)
}

fn check_frame(f: &Frame) -> std::result::Result<(), GeomError> {
    if !finite(&f.flat()) {
        return invalid(words::A_FRAME_THAT_IS_NOT_FINITE);
    }
    let (lz, lx) = (length(f.z), length(f.x));
    if lz < 1e-12 || lx < 1e-12 {
        return invalid(words::A_FRAME_WITHOUT_ITS_DIRECTIONS);
    }
    let cos = (f.z[0] * f.x[0] + f.z[1] * f.x[1] + f.z[2] * f.x[2]) / (lz * lx);
    if cos.abs() > 1.0 - 1e-9 {
        return invalid(words::A_FRAME_WHOSE_X_RUNS_ALONG);
    }
    Ok(())
}

/// The highest degree OCCT builds a Bezier or a B-spline of
/// (`Geom_BSplineCurve::MaxDegree`, the surfaces' too).
pub const MAX_DEGREE: u32 = 25;

/// A degree past [`MAX_DEGREE`], refused in words: OCCT's own refusal is a
/// `Standard_ConstructionError` with nothing after it.
fn check_degree(degree: u64, what: cad_words::Msg) -> std::result::Result<(), GeomError> {
    if degree > MAX_DEGREE as u64 {
        return invalid(words::what_of_degree_degree_occt_builds(
            degree, MAX_DEGREE, what,
        ));
    }
    Ok(())
}

/// Weights whose products with their poles, or the sum of them, are more
/// than a number holds: OCCT builds the curve, and its points are infinite.
fn check_weighted(poles: &[[f64; 3]], weights: &[f64]) -> std::result::Result<(), GeomError> {
    if weights.is_empty() {
        return Ok(());
    }
    let total: f64 = poles
        .iter()
        .zip(weights)
        .map(|(p, w)| w * (p[0].abs() + p[1].abs() + p[2].abs() + 1.0))
        .sum();
    if !total.is_finite() {
        return invalid(words::ITS_WEIGHTS_TIMES_ITS_POLES_ARE);
    }
    Ok(())
}

/// The checks OCCT makes of a B-spline's knots and weights, said in words
/// first (and the weight FreeCAD's `setPole` drops kept as an error).
/// Counts are summed in 64 bits: a description is data from a file or a
/// client, and huge counts are refused in words, never wrapped.
fn check_spline(
    degree: u32,
    poles: usize,
    weights: &[f64],
    knots: &[f64],
    mults: &[u32],
    periodic: bool,
) -> std::result::Result<(), GeomError> {
    if degree < 1 {
        return invalid(words::A_B_SPLINES_DEGREE_IS_1);
    }
    check_degree(degree as u64, words::A_B_SPLINE)?;
    if !weights.is_empty() {
        if weights.len() != poles {
            return invalid(words::count_weights_for_poles_poles_a(weights.len(), poles));
        }
        if let Some((i, w)) = weights
            .iter()
            .enumerate()
            .find(|(_, w)| !w.is_finite() || **w <= 0.0)
        {
            return invalid(words::pole_i_s_weight_is_w(i + 1, w));
        }
    }
    if knots.len() != mults.len() || knots.len() < 2 {
        return invalid(words::A_B_SPLINE_NEEDS_TWO_KNOTS);
    }
    if !finite(knots) || knots.windows(2).any(|k| k[1] <= k[0]) {
        return invalid(words::A_B_SPLINES_KNOTS_MUST_RISE);
    }
    if mults.iter().any(|&m| m < 1 || m > degree + 1) {
        return invalid(words::A_KNOTS_MULTIPLICITY_IS_1_TO);
    }
    let sum: u64 = mults.iter().map(|&m| m as u64).sum();
    let want = if periodic {
        // a periodic spline's last knot repeats its first
        Some(sum - mults[mults.len() - 1] as u64)
    } else {
        sum.checked_sub(degree as u64 + 1)
    };
    if want != Some(poles as u64) {
        return invalid(match want {
            Some(n) => words::poles_poles_where_its_knots_make(n, poles),
            None => words::poles_poles_where_its_knots_make_2(degree, degree + 1, poles),
        });
    }
    if !periodic {
        // where it runs: from flat knot `degree` to flat knot `poles`
        // (0-based), which a spline clamped at neither end can make one
        // value
        let flat = |i: usize| -> f64 {
            let mut seen = 0usize;
            for (k, m) in knots.iter().zip(mults) {
                seen += *m as usize;
                if i < seen {
                    return *k;
                }
            }
            knots[knots.len() - 1]
        };
        if flat(degree as usize) >= flat(poles) {
            return invalid(words::ITS_KNOTS_LEAVE_IT_NOTHING_TO);
        }
    }
    Ok(())
}

/// A curve's period, when it has one: a circle's and an ellipse's 2 pi, a
/// periodic B-spline's knot span, an offset curve's basis's.
fn period(c: &Curve) -> Option<f64> {
    match c {
        Curve::Circle { .. } | Curve::Ellipse { .. } => Some(std::f64::consts::TAU),
        Curve::BSpline {
            periodic: true,
            knots,
            ..
        } => Some(knots[knots.len() - 1] - knots[0]),
        Curve::Offset { basis, .. } => period(basis),
        _ => None,
    }
}

impl Curve {
    /// Whether OCCT can make it; in words when not.
    pub fn check(&self) -> std::result::Result<(), GeomError> {
        match self {
            Curve::Line { origin, direction } => {
                if !finite(origin) || !finite(direction) || length(*direction) < 1e-12 {
                    return invalid(words::A_LINE_WITHOUT_A_DIRECTION);
                }
            }
            Curve::Circle { frame, radius } => {
                check_curve_frame(frame)?;
                if !(radius.is_finite() && *radius > 0.0) {
                    return invalid(words::A_CIRCLES_RADIUS_MUST_BE_ABOVE);
                }
            }
            Curve::Ellipse {
                frame,
                major,
                minor,
            } => {
                check_curve_frame(frame)?;
                if !(minor.is_finite() && major.is_finite() && *minor > 0.0 && major >= minor) {
                    return invalid(words::AN_ELLIPSES_RADII_THE_MAJOR_ONE);
                }
            }
            // a hyperbola's minor radius may pass its major (asymptotes
            // steeper than 45 degrees), as gp_Hypr and FreeCAD have it
            Curve::Hyperbola {
                frame,
                major,
                minor,
            } => {
                check_curve_frame(frame)?;
                if !(minor.is_finite() && major.is_finite() && *minor > 0.0 && *major > 0.0) {
                    return invalid(words::A_HYPERBOLAS_RADII_BOTH_ABOVE_0);
                }
            }
            Curve::Parabola { frame, focal } => {
                check_curve_frame(frame)?;
                if !(focal.is_finite() && *focal > 0.0) {
                    return invalid(words::A_PARABOLAS_FOCAL_LENGTH_MUST_BE);
                }
            }
            Curve::Bezier { poles, weights } => {
                if poles.len() < 2 || !finite(poles.as_flattened()) {
                    return invalid(words::A_BEZIER_CURVE_NEEDS_TWO_POLES);
                }
                check_degree(poles.len() as u64 - 1, words::A_BEZIER_CURVE)?;
                if !weights.is_empty()
                    && (weights.len() != poles.len()
                        || weights.iter().any(|w| !w.is_finite() || *w <= 0.0))
                {
                    return invalid(words::A_BEZIER_CURVES_WEIGHTS_ONE_A);
                }
                check_weighted(poles, weights)?;
            }
            Curve::BSpline {
                degree,
                poles,
                weights,
                knots,
                multiplicities,
                periodic,
            } => {
                if poles.len() < 2 || !finite(poles.as_flattened()) {
                    return invalid(words::A_B_SPLINE_NEEDS_TWO_POLES);
                }
                check_spline(
                    *degree,
                    poles.len(),
                    weights,
                    knots,
                    multiplicities,
                    *periodic,
                )?;
                check_weighted(poles, weights)?;
            }
            Curve::Trimmed { basis, first, last } => {
                basis.check()?;
                if !(first.is_finite() && last.is_finite() && first < last) {
                    return invalid(words::A_TRIMMED_CURVE_RUNS_FROM_A);
                }
                // OCCT folds a range longer than the period into it, and
                // a trim of a trim is OCCT's trim of the basis beneath
                // (Geom_TrimmedCurve): either would make another curve than
                // the one described
                if let Some(p) = period(basis)
                    && last - first > p * (1.0 + 1e-12)
                {
                    return invalid(words::a_trimmed_curve_runs_one_period(first, last, p));
                }
                if let Curve::Trimmed {
                    first: f0,
                    last: l0,
                    ..
                } = basis.as_ref()
                {
                    let tol = 1e-12 * (l0 - f0).abs().max(1.0);
                    if *first < f0 - tol || *last > l0 + tol {
                        return invalid(words::a_trim_of_a_trimmed_curve(f0, first, l0, last));
                    }
                }
            }
            Curve::Offset {
                basis,
                distance,
                direction,
            } => {
                basis.check()?;
                if !distance.is_finite() || length(*direction) < 1e-12 {
                    return invalid(words::AN_OFFSET_CURVE_NEEDS_A_DISTANCE);
                }
            }
        }
        Ok(())
    }

    fn records(&self, out: &mut Vec<sys::CurveRec>) {
        let mut r = sys::CurveRec::default();
        match self {
            Curve::Line { origin, direction } => {
                r.kind = 0;
                r.frame[..3].copy_from_slice(origin);
                r.frame[3..6].copy_from_slice(direction);
            }
            Curve::Circle { frame, radius } => {
                r.kind = 1;
                r.frame = frame.flat();
                r.r1 = *radius;
            }
            Curve::Ellipse {
                frame,
                major,
                minor,
            } => {
                r.kind = 2;
                r.frame = frame.flat();
                r.r1 = *major;
                r.r2 = *minor;
            }
            Curve::Hyperbola {
                frame,
                major,
                minor,
            } => {
                r.kind = 3;
                r.frame = frame.flat();
                r.r1 = *major;
                r.r2 = *minor;
            }
            Curve::Parabola { frame, focal } => {
                r.kind = 4;
                r.frame = frame.flat();
                r.r1 = *focal;
            }
            Curve::Bezier { poles, weights } => {
                r.kind = 5;
                r.poles = poles.as_flattened().to_vec();
                r.weights = weights.clone();
                r.degree = poles.len() as i32 - 1;
            }
            Curve::BSpline {
                degree,
                poles,
                weights,
                knots,
                multiplicities,
                periodic,
            } => {
                r.kind = 6;
                r.poles = poles.as_flattened().to_vec();
                r.weights = weights.clone();
                r.knots = knots.clone();
                r.multiplicities = multiplicities.iter().map(|&m| m as i32).collect();
                r.degree = *degree as i32;
                r.periodic = *periodic;
            }
            Curve::Trimmed { basis, first, last } => {
                r.kind = 7;
                r.first = *first;
                r.last = *last;
                out.push(r);
                basis.records(out);
                return;
            }
            Curve::Offset {
                basis,
                distance,
                direction,
            } => {
                r.kind = 8;
                r.r2 = *distance;
                r.frame[3..6].copy_from_slice(direction);
                out.push(r);
                basis.records(out);
                return;
            }
        }
        out.push(r);
    }

    fn from_records(chain: &[sys::CurveRec]) -> Result<Curve> {
        let Some(r) = chain.first() else {
            return Err(OcctError::Failed("no curve described".into()));
        };
        let p3 = |v: &[f64]| -> Vec<[f64; 3]> {
            v.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect()
        };
        Ok(match r.kind {
            0 => Curve::Line {
                origin: [r.frame[0], r.frame[1], r.frame[2]],
                direction: [r.frame[3], r.frame[4], r.frame[5]],
            },
            1 => Curve::Circle {
                frame: Frame::of(r.frame),
                radius: r.r1,
            },
            2 => Curve::Ellipse {
                frame: Frame::of(r.frame),
                major: r.r1,
                minor: r.r2,
            },
            3 => Curve::Hyperbola {
                frame: Frame::of(r.frame),
                major: r.r1,
                minor: r.r2,
            },
            4 => Curve::Parabola {
                frame: Frame::of(r.frame),
                focal: r.r1,
            },
            5 => Curve::Bezier {
                poles: p3(&r.poles),
                weights: r.weights.clone(),
            },
            6 => Curve::BSpline {
                degree: r.degree as u32,
                poles: p3(&r.poles),
                weights: r.weights.clone(),
                knots: r.knots.clone(),
                multiplicities: r.multiplicities.iter().map(|&m| m as u32).collect(),
                periodic: r.periodic,
            },
            7 => Curve::Trimmed {
                basis: Box::new(Curve::from_records(&chain[1..])?),
                first: r.first,
                last: r.last,
            },
            8 => Curve::Offset {
                basis: Box::new(Curve::from_records(&chain[1..])?),
                distance: r.r2,
                direction: [r.frame[3], r.frame[4], r.frame[5]],
            },
            k => return Err(OcctError::Failed(format!("no such kind of curve: {k}"))),
        })
    }

    /// OCCT's curve of it, checked first.
    pub fn to_occt(&self) -> std::result::Result<CurveHandle, GeomError> {
        self.check()?;
        let mut chain = vec![];
        self.records(&mut chain);
        Ok(sys::curve_make(&chain).map(CurveHandle).map_err(failed)?)
    }

    /// A line segment from `a` to `b`, as `GC_MakeSegment` makes one: the
    /// line through `a` toward `b`, trimmed to their distance.
    pub fn segment(a: [f64; 3], b: [f64; 3]) -> Option<Curve> {
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let l = length(d);
        (l > 1e-7).then(|| Curve::Trimmed {
            basis: Box::new(Curve::Line {
                origin: a,
                direction: [d[0] / l, d[1] / l, d[2] / l],
            }),
            first: 0.0,
            last: l,
        })
    }
}

/// An OCCT curve, held by its handle.
pub struct CurveHandle(cxx::UniquePtr<sys::CurveHandle>);

// SAFETY: a Geom_Curve held by a reference-counted handle (atomic counts);
// the bridge only evaluates it (const, its caches in adaptors since OCCT
// 7.4) and never changes a curve it was given.
unsafe impl Send for sys::CurveHandle {}
unsafe impl Sync for sys::CurveHandle {}
unsafe impl Send for sys::SurfaceHandle {}
unsafe impl Sync for sys::SurfaceHandle {}

impl CurveHandle {
    fn raw(&self) -> &sys::CurveHandle {
        self.0.as_ref().expect("a handle always holds its curve")
    }

    /// What it is, as the app describes it.
    pub fn describe(&self) -> Result<Curve> {
        let chain = sys::curve_describe(self.raw()).map_err(failed)?;
        Curve::from_records(&chain)
    }

    pub fn value(&self, t: f64) -> Result<[f64; 3]> {
        sys::curve_value(self.raw(), t).map_err(failed)
    }

    /// The point at `t` and the first derivative there.
    pub fn d1(&self, t: f64) -> Result<([f64; 3], [f64; 3])> {
        let v = sys::curve_d1(self.raw(), t).map_err(failed)?;
        Ok(([v[0], v[1], v[2]], [v[3], v[4], v[5]]))
    }

    /// (first, last, closed, periodic).
    pub fn range(&self) -> Result<(f64, f64, bool, bool)> {
        let r = sys::curve_range(self.raw()).map_err(failed)?;
        Ok((r[0], r[1], r[2] > 0.5, r[3] > 0.5))
    }

    /// An edge on it from `first` to `last`.
    pub fn edge(&self, first: f64, last: f64) -> Result<Shape> {
        sys::curve_edge(self.raw(), first, last)
            .map(Shape::wrap)
            .map_err(failed)
    }

    /// Edge `edge`'s (1-based) curve, placed and trimmed as the edge is.
    pub fn of_edge(shape: &Shape, edge: u32) -> Result<CurveHandle> {
        sys::edge_curve(shape.raw(), edge)
            .map(CurveHandle)
            .map_err(failed)
    }
}

/// A surface in space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Surface {
    Plane {
        frame: Frame,
    },
    Cylinder {
        frame: Frame,
        radius: f64,
    },
    /// `radius` where it crosses its frame's plane; `semi_angle` radians.
    Cone {
        frame: Frame,
        radius: f64,
        semi_angle: f64,
    },
    Sphere {
        frame: Frame,
        radius: f64,
    },
    Torus {
        frame: Frame,
        major: f64,
        minor: f64,
    },
    /// Poles row by row: `u_count` rows of `v_count`.
    Bezier {
        u_count: u32,
        v_count: u32,
        poles: Vec<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        weights: Vec<f64>,
    },
    BSpline {
        u_degree: u32,
        v_degree: u32,
        u_count: u32,
        v_count: u32,
        poles: Vec<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        weights: Vec<f64>,
        u_knots: Vec<f64>,
        v_knots: Vec<f64>,
        u_multiplicities: Vec<u32>,
        v_multiplicities: Vec<u32>,
        #[serde(default)]
        u_periodic: bool,
        #[serde(default)]
        v_periodic: bool,
    },
    Revolution {
        curve: Curve,
        point: [f64; 3],
        direction: [f64; 3],
    },
    Extrusion {
        curve: Curve,
        direction: [f64; 3],
    },
    Offset {
        basis: Box<Surface>,
        distance: f64,
    },
    Trimmed {
        basis: Box<Surface>,
        /// u0, u1, v0, v1.
        bounds: [f64; 4],
    },
}

impl Surface {
    pub fn check(&self) -> std::result::Result<(), GeomError> {
        let positive = |x: f64| x.is_finite() && x > 0.0;
        match self {
            Surface::Plane { frame } => check_frame(frame)?,
            Surface::Cylinder { frame, radius } | Surface::Sphere { frame, radius } => {
                check_frame(frame)?;
                if !positive(*radius) {
                    return invalid(words::A_RADIUS_MUST_BE_ABOVE_0);
                }
            }
            Surface::Cone {
                frame,
                radius,
                semi_angle,
            } => {
                check_frame(frame)?;
                if !(radius.is_finite() && *radius >= 0.0)
                    || !(semi_angle.abs() > 1e-12 && semi_angle.abs() < std::f64::consts::FRAC_PI_2)
                {
                    return invalid(words::A_CONES_RADIUS_IS_0_OR);
                }
            }
            Surface::Torus {
                frame,
                major,
                minor,
            } => {
                check_frame(frame)?;
                if !positive(*major) || !positive(*minor) {
                    return invalid(words::A_TORUSS_RADII_MUST_BE_ABOVE);
                }
                // a tube wider than its ring cuts itself (FreeCAD refuses:
                // 'Major radius must be positive and higher than minor
                // radius')
                if major <= minor {
                    return invalid(words::A_TORUSS_RING_RADIUS_MUST_BE);
                }
            }
            Surface::Bezier {
                u_count,
                v_count,
                poles,
                weights,
            } => {
                if *u_count < 2
                    || *v_count < 2
                    || poles.len() as u64 != *u_count as u64 * *v_count as u64
                {
                    return invalid(words::A_SURFACES_POLES_MUST_FILL_ITS);
                }
                check_degree(*u_count as u64 - 1, words::A_BEZIER_SURFACE)?;
                check_degree(*v_count as u64 - 1, words::A_BEZIER_SURFACE)?;
                if !finite(poles.as_flattened()) {
                    return invalid(words::A_SURFACES_POLES_MUST_BE_FINITE);
                }
                if !weights.is_empty()
                    && (weights.len() != poles.len()
                        || weights.iter().any(|w| !w.is_finite() || *w <= 0.0))
                {
                    return invalid(words::A_SURFACES_WEIGHTS_ONE_A_POLE);
                }
                check_weighted(poles, weights)?;
            }
            Surface::BSpline {
                u_degree,
                v_degree,
                u_count,
                v_count,
                poles,
                weights,
                u_knots,
                v_knots,
                u_multiplicities,
                v_multiplicities,
                u_periodic,
                v_periodic,
            } => {
                if *u_count < 2
                    || *v_count < 2
                    || poles.len() as u64 != *u_count as u64 * *v_count as u64
                {
                    return invalid(words::A_SURFACES_POLES_MUST_FILL_ITS);
                }
                if !finite(poles.as_flattened()) {
                    return invalid(words::A_SURFACES_POLES_MUST_BE_FINITE);
                }
                if !weights.is_empty() {
                    check_spline(1, poles.len(), weights, &[0.0, 1.0], &[2, 2], false).or_else(
                        |e| match e {
                            // only the weights are being asked about here
                            GeomError::Invalid(w) if w.contains("weight") => invalid(w),
                            _ => Ok(()),
                        },
                    )?;
                }
                check_spline(
                    *u_degree,
                    *u_count as usize,
                    &[],
                    u_knots,
                    u_multiplicities,
                    *u_periodic,
                )?;
                check_spline(
                    *v_degree,
                    *v_count as usize,
                    &[],
                    v_knots,
                    v_multiplicities,
                    *v_periodic,
                )?;
                check_weighted(poles, weights)?;
            }
            Surface::Revolution {
                curve, direction, ..
            } => {
                curve.check()?;
                if length(*direction) < 1e-12 {
                    return invalid(words::A_SURFACE_OF_REVOLUTION_NEEDS_ITS);
                }
            }
            Surface::Extrusion { curve, direction } => {
                curve.check()?;
                if length(*direction) < 1e-12 {
                    return invalid(words::A_SURFACE_OF_EXTRUSION_NEEDS_ITS);
                }
            }
            Surface::Offset { basis, distance } => {
                basis.check()?;
                if !distance.is_finite() {
                    return invalid(words::AN_OFFSET_SURFACE_NEEDS_A_DISTANCE);
                }
            }
            Surface::Trimmed { basis, bounds } => {
                basis.check()?;
                if !finite(bounds) || bounds[0] >= bounds[1] || bounds[2] >= bounds[3] {
                    return invalid(words::A_TRIMMED_SURFACES_BOUNDS_RUN_LOW);
                }
            }
        }
        Ok(())
    }

    fn records(&self, out: &mut Vec<sys::SurfaceRec>) {
        let mut r = sys::SurfaceRec::default();
        let curve = |c: &Curve| {
            let mut v = vec![];
            c.records(&mut v);
            v
        };
        match self {
            Surface::Plane { frame } => {
                r.kind = 0;
                r.frame = frame.flat();
                r.left = frame.left;
            }
            Surface::Cylinder { frame, radius } => {
                r.kind = 1;
                r.frame = frame.flat();
                r.left = frame.left;
                r.r1 = *radius;
            }
            Surface::Cone {
                frame,
                radius,
                semi_angle,
            } => {
                r.kind = 2;
                r.frame = frame.flat();
                r.left = frame.left;
                r.r1 = *radius;
                r.angle = *semi_angle;
            }
            Surface::Sphere { frame, radius } => {
                r.kind = 3;
                r.frame = frame.flat();
                r.left = frame.left;
                r.r1 = *radius;
            }
            Surface::Torus {
                frame,
                major,
                minor,
            } => {
                r.kind = 4;
                r.frame = frame.flat();
                r.left = frame.left;
                r.r1 = *major;
                r.r2 = *minor;
            }
            Surface::Bezier {
                u_count,
                v_count,
                poles,
                weights,
            } => {
                r.kind = 5;
                r.u_count = *u_count as i32;
                r.v_count = *v_count as i32;
                r.poles = poles.as_flattened().to_vec();
                r.weights = weights.clone();
            }
            Surface::BSpline {
                u_degree,
                v_degree,
                u_count,
                v_count,
                poles,
                weights,
                u_knots,
                v_knots,
                u_multiplicities,
                v_multiplicities,
                u_periodic,
                v_periodic,
            } => {
                r.kind = 6;
                r.u_degree = *u_degree as i32;
                r.v_degree = *v_degree as i32;
                r.u_count = *u_count as i32;
                r.v_count = *v_count as i32;
                r.poles = poles.as_flattened().to_vec();
                r.weights = weights.clone();
                r.u_knots = u_knots.clone();
                r.v_knots = v_knots.clone();
                r.u_multiplicities = u_multiplicities.iter().map(|&m| m as i32).collect();
                r.v_multiplicities = v_multiplicities.iter().map(|&m| m as i32).collect();
                r.u_periodic = *u_periodic;
                r.v_periodic = *v_periodic;
            }
            Surface::Revolution {
                curve: c,
                point,
                direction,
            } => {
                r.kind = 7;
                r.frame[..3].copy_from_slice(point);
                r.frame[3..6].copy_from_slice(direction);
                r.curve = curve(c);
            }
            Surface::Extrusion {
                curve: c,
                direction,
            } => {
                r.kind = 8;
                r.frame[3..6].copy_from_slice(direction);
                r.curve = curve(c);
            }
            Surface::Offset { basis, distance } => {
                r.kind = 9;
                r.angle = *distance;
                out.push(r);
                basis.records(out);
                return;
            }
            Surface::Trimmed { basis, bounds } => {
                r.kind = 10;
                r.bounds = *bounds;
                out.push(r);
                basis.records(out);
                return;
            }
        }
        out.push(r);
    }

    fn from_records(chain: &[sys::SurfaceRec]) -> Result<Surface> {
        let Some(r) = chain.first() else {
            return Err(OcctError::Failed("no surface described".into()));
        };
        let p3 = |v: &[f64]| -> Vec<[f64; 3]> {
            v.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect()
        };
        let u = |v: &[i32]| -> Vec<u32> { v.iter().map(|&m| m as u32).collect() };
        Ok(match r.kind {
            0 => Surface::Plane {
                frame: Frame {
                    left: r.left,
                    ..Frame::of(r.frame)
                },
            },
            1 => Surface::Cylinder {
                frame: Frame {
                    left: r.left,
                    ..Frame::of(r.frame)
                },
                radius: r.r1,
            },
            2 => Surface::Cone {
                frame: Frame {
                    left: r.left,
                    ..Frame::of(r.frame)
                },
                radius: r.r1,
                semi_angle: r.angle,
            },
            3 => Surface::Sphere {
                frame: Frame {
                    left: r.left,
                    ..Frame::of(r.frame)
                },
                radius: r.r1,
            },
            4 => Surface::Torus {
                frame: Frame {
                    left: r.left,
                    ..Frame::of(r.frame)
                },
                major: r.r1,
                minor: r.r2,
            },
            5 => Surface::Bezier {
                u_count: r.u_count as u32,
                v_count: r.v_count as u32,
                poles: p3(&r.poles),
                weights: r.weights.clone(),
            },
            6 => Surface::BSpline {
                u_degree: r.u_degree as u32,
                v_degree: r.v_degree as u32,
                u_count: r.u_count as u32,
                v_count: r.v_count as u32,
                poles: p3(&r.poles),
                weights: r.weights.clone(),
                u_knots: r.u_knots.clone(),
                v_knots: r.v_knots.clone(),
                u_multiplicities: u(&r.u_multiplicities),
                v_multiplicities: u(&r.v_multiplicities),
                u_periodic: r.u_periodic,
                v_periodic: r.v_periodic,
            },
            7 => Surface::Revolution {
                curve: Curve::from_records(&r.curve)?,
                point: [r.frame[0], r.frame[1], r.frame[2]],
                direction: [r.frame[3], r.frame[4], r.frame[5]],
            },
            8 => Surface::Extrusion {
                curve: Curve::from_records(&r.curve)?,
                direction: [r.frame[3], r.frame[4], r.frame[5]],
            },
            9 => Surface::Offset {
                basis: Box::new(Surface::from_records(&chain[1..])?),
                distance: r.angle,
            },
            10 => Surface::Trimmed {
                basis: Box::new(Surface::from_records(&chain[1..])?),
                bounds: r.bounds,
            },
            k => return Err(OcctError::Failed(format!("no such kind of surface: {k}"))),
        })
    }

    pub fn to_occt(&self) -> std::result::Result<SurfaceHandle, GeomError> {
        self.check()?;
        let mut chain = vec![];
        self.records(&mut chain);
        Ok(sys::surface_make(&chain)
            .map(SurfaceHandle)
            .map_err(failed)?)
    }
}

/// An OCCT surface, held by its handle.
pub struct SurfaceHandle(cxx::UniquePtr<sys::SurfaceHandle>);

impl SurfaceHandle {
    fn raw(&self) -> &sys::SurfaceHandle {
        self.0.as_ref().expect("a handle always holds its surface")
    }

    pub fn describe(&self) -> Result<Surface> {
        let chain = sys::surface_describe(self.raw()).map_err(failed)?;
        Surface::from_records(&chain)
    }

    pub fn value(&self, u: f64, v: f64) -> Result<[f64; 3]> {
        sys::surface_value(self.raw(), u, v).map_err(failed)
    }

    /// Its unit normal at (u, v), as the surface's parameters turn it.
    pub fn normal(&self, u: f64, v: f64) -> Result<[f64; 3]> {
        sys::surface_normal(self.raw(), u, v).map_err(failed)
    }

    /// u0, u1, v0, v1 (infinite ones as OCCT's 2e100).
    pub fn bounds(&self) -> Result<[f64; 4]> {
        sys::surface_bounds(self.raw()).map_err(failed)
    }

    /// A face on it over `bounds`.
    pub fn face(&self, bounds: [f64; 4]) -> Result<Shape> {
        sys::surface_face(self.raw(), bounds)
            .map(Shape::wrap)
            .map_err(failed)
    }

    /// Face `face`'s (1-based) surface, placed as the face is.
    pub fn of_face(shape: &Shape, face: u32) -> Result<SurfaceHandle> {
        sys::face_surface(shape.raw(), face)
            .map(SurfaceHandle)
            .map_err(failed)
    }
}
