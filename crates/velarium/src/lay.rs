//! Laying a hole's boundary flat: the closed curve in a trimmed fill's
//! parameter square that its sides become.
//!
//! A trimmed fill is solved over the square with the boundary laid into
//! it, so the layout is the fill's parametrisation along the boundary: it
//! should be near an isometry of the surface to be, and must not fold.
//! Three kinds of layout are fitted to the boundary:
//!
//! - its plane: by principal axes, and the plane square to the mean of
//!   the neighbouring faces' normals;
//! - a sphere, projected stereographically from the point opposite the
//!   hole (conformal: a hole in a ball of any size lays flat), the hole
//!   on the side of it the faces beside are not;
//! - a cylinder whose axis the faces' normals cross square, unrolled (a
//!   hole wrapping a pipe).
//!
//! A layout is kept if the curve it gives is simple. Of those, the one
//! that sees the faces' normals most squarely wins: a steep stretch seen
//! edge-on would need the surface's derivative there to be infinite.
//! Near ties go to the one that stretches the boundary most evenly.

use glam::{DMat3, DVec2, DVec3};
use serde::Serialize;

/// How a fill's boundary sits in its parameter square.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// Four sides on the square's own edges (the four-sided fill).
    Square,
    /// Projected onto a plane.
    Plane,
    /// Projected stereographically from a sphere.
    Sphere,
    /// Unrolled from a cylinder.
    Cylinder,
    /// Developed: at the boundary's own lengths, turning as it turns in
    /// the fill's tangent planes.
    Developed,
}

/// A boundary laid into the square.
pub struct Laid {
    pub layout: Layout,
    /// Each boundary point's place in the square, a margin inside it.
    pub uv: Vec<DVec2>,
    /// The square's size along u and along v on the surface, mm, as the
    /// boundary measures it: the thin plate's scale.
    pub lu: f64,
    pub lv: f64,
    /// The direction each boundary point is seen from: the fill is laid
    /// as a height along these over the surface it was laid from.
    pub view: Vec<DVec3>,
    /// How hard the fill is pulled towards the sphere or cylinder it was
    /// laid on, 0 to 1: as near as the boundary lies on it ([`pull`]).
    pub pull: f64,
    /// The surface the layout was fitted on, back from the square.
    base: Base,
    /// Where the square's corner (0, 0) is in the layout's own plane, and
    /// how far the square reaches there.
    lo: DVec2,
    scale: DVec2,
}

impl Laid {
    /// The point of the surface the boundary was laid from (the plane,
    /// sphere or cylinder fitted to it) at (u, v) of the square: where a
    /// trimmed fill starts from, the boundary lying on it or near it.
    pub fn base(&self, u: f64, v: f64) -> DVec3 {
        self.base.at(self.lo + DVec2::new(u, v) * self.scale)
    }
}

/// A layout's surface, by what it takes to go back from the layout's
/// plane to it.
#[derive(Debug, Clone, Copy)]
enum Base {
    Plane {
        origin: DVec3,
        e1: DVec3,
        e2: DVec3,
    },
    /// Stereographic from the point opposite `towards`.
    Sphere {
        middle: DVec3,
        r: f64,
        towards: DVec3,
        e1: DVec3,
        e2: DVec3,
    },
    /// None: a developed boundary lies on no surface, and the fill is a
    /// plate of its own.
    None,
    /// Unrolled: (r θ, z) about the axis through `origin` + `middle`.
    Cylinder {
        origin: DVec3,
        axis: DVec3,
        e1: DVec3,
        e2: DVec3,
        middle: DVec2,
        r: f64,
    },
}

impl Base {
    /// How far `p` lies from a sphere or a cylinder, and its radius; none
    /// for a plane, whose pull bends nothing.
    fn off(&self, p: DVec3) -> Option<(f64, f64)> {
        match *self {
            Base::Sphere { middle, r, .. } => Some((((p - middle).length() - r).abs(), r)),
            Base::Cylinder {
                origin,
                e1,
                e2,
                middle,
                r,
                ..
            } => {
                let d = p - origin;
                let q = DVec2::new(d.dot(e1), d.dot(e2)) - middle;
                Some(((q.length() - r).abs(), r))
            }
            Base::Plane { .. } | Base::None => None,
        }
    }

    fn at(&self, q: DVec2) -> DVec3 {
        match *self {
            Base::None => DVec3::ZERO,
            Base::Plane { origin, e1, e2 } => origin + e1 * q.x + e2 * q.y,
            Base::Sphere {
                middle,
                r,
                towards,
                e1,
                e2,
            } => {
                let x = q / (2.0 * r);
                let s = 1.0 + x.length_squared();
                let y = e1 * (2.0 * x.x / s) + e2 * (2.0 * x.y / s) + towards * ((2.0 - s) / s);
                middle + y * r
            }
            Base::Cylinder {
                origin,
                axis,
                e1,
                e2,
                middle,
                r,
            } => {
                let theta = q.x / r;
                origin
                    + e1 * (middle.x + r * theta.cos())
                    + e2 * (middle.y + r * theta.sin())
                    + axis * q.y
            }
        }
    }
}

/// The margin between the boundary and the square's edges.
const MARGIN: f64 = 0.02;

/// How hard a fill is pulled towards the sphere or cylinder its boundary
/// was laid on: fully where the boundary lies on it, so that a hole in a
/// ball fills as the ball (a dome's patch 0.00012 mm off its sphere, 0.165
/// with no pull), and next to nothing where it only roughly does. Round a
/// rounded polygon the sphere fitted to its walls is wider than the
/// outline's middles, and pulled towards it a cushion leaned out past its
/// straight walls just above the rim and rose far above its points: a boundary off its sphere by 0.22 to 0.68 of its
/// radius, where a hole in a ball is off it by nothing.
fn pull(base: &Base, points: &[DVec3]) -> f64 {
    let off: Vec<(f64, f64)> = points.iter().filter_map(|&p| base.off(p)).collect();
    if off.is_empty() {
        return 1.0;
    }
    let radius = off[0].1.max(1e-12);
    let rms = (off.iter().map(|o| o.0 * o.0).sum::<f64>() / off.len() as f64).sqrt();
    let share = rms / (ON_BASE * radius);
    1.0 / (1.0 + share * share)
}

/// How far off its sphere or cylinder a boundary lies, as a share of the
/// radius (its root mean square), where the pull towards it is half: a
/// fiftieth.
const ON_BASE: f64 = 0.02;

/// Layouts whose views meet the faces' normals within this of the best
/// count as tied.
const TIE: f64 = 0.05;

/// The mean of the boundary's unit rays from a sphere's centre at least
/// this long says where the hole is (a cap of up to 87° round it);
/// shorter, the boundary lies round a great circle and its plane says.
const LEAN: f64 = 0.05;

/// The best projection's view may meet a face's normal at no less than
/// this cosine (60°), or the boundary is developed instead: seen nearer
/// edge-on, the fill's derivative there would have to be all but
/// infinite (a junction's half leaves its seams upright and its tubes'
/// tops level, and no plane or sphere sees both).
const EDGE_ON: f64 = 0.5;

/// The best projection may stretch one stretch of the boundary at most
/// this many times another, or the boundary is developed instead: a
/// stretch it crushes (a tube's upright half circle seen from above,
/// near its ends) leaves the fill no room to climb.
const UNEVEN: f64 = 4.0;

/// Lays the closed curve through `points` (in order, the last joining the
/// first) into the square, seen squarely by the faces beside it where
/// `normals` gives them, the hole away from them where `besides` says
/// which way each lies (`Side::beside`); none if every layout folds it.
/// A boundary with stretches held to nothing (`open`), or one no
/// projection sees squarely or evenly, is developed ([`developed`]), the
/// faces beside it turning it as `hints` says: every face given, held
/// tangent or only touched. Only the held ones (`normals`) choose and
/// judge a projection: one held nowhere is only ever laid on its plane,
/// for a projection's surface is also the shape the fill bends from, and
/// where nothing holds its slope it keeps it (a sphere fitted to a slot's
/// walls domed its flat rim's contact fill 13 mm; junction4 in contact
/// hung below its edges).
pub fn lay(
    points: &[DVec3],
    normals: &[Option<DVec3>],
    hints: &[Option<DVec3>],
    besides: &[Option<DVec3>],
    open: bool,
) -> Option<Laid> {
    let n = points.len();
    if n < 3 {
        return None;
    }
    let centre = points.iter().sum::<DVec3>() / n as f64;
    let size = points
        .iter()
        .map(|p| p.distance(centre))
        .fold(0.0, f64::max);
    if !positive(size) {
        return None;
    }
    let given: Vec<DVec3> = normals
        .iter()
        .flatten()
        .map(|m| m.normalize_or_zero())
        .collect();
    let axes = eigen(&covariance(points.iter().map(|p| *p - centre)));
    let (wide, flat) = (axes[2], axes[0]);
    let mut candidates = vec![on_plane(points, centre, wide, flat)];
    if !given.is_empty() {
        let mean = given
            .iter()
            .map(|m| if m.dot(flat) < 0.0 { -*m } else { *m })
            .sum::<DVec3>()
            .normalize_or_zero();
        let across = (wide - mean * wide.dot(mean)).normalize_or_zero();
        if mean != DVec3::ZERO && across != DVec3::ZERO && mean.dot(flat).abs() < 1.0 - 1e-9 {
            candidates.push(on_plane(points, centre, across, mean));
        }
    }
    if !given.is_empty() {
        candidates.extend(on_sphere(points, normals, besides, centre, size, flat));
    }
    if given.len() >= 3 {
        candidates.extend(on_cylinder(points, &given, centre, size));
    }
    let judged: Vec<(Candidate, f64, f64)> = candidates
        .into_iter()
        .filter(|c| simple(&c.flat))
        .map(|c| {
            let facing = normals
                .iter()
                .zip(&c.view)
                .filter_map(|(m, view)| m.map(|m| m.normalize_or_zero().dot(*view).abs()))
                .fold(1.0, f64::min);
            let spread = stretch(points, &c.flat).map_or(f64::INFINITY, |(lo, hi)| hi / lo);
            (c, facing, spread)
        })
        .collect();
    let best = judged.iter().map(|j| j.1).fold(f64::NEG_INFINITY, f64::max);
    let projected = judged
        .into_iter()
        .filter(|j| j.1 >= best - TIE)
        .min_by(|a, b| a.2.total_cmp(&b.2));
    let develop = open
        || projected
            .as_ref()
            .is_none_or(|(_, facing, spread)| *facing < EDGE_ON || *spread > UNEVEN);
    if develop
        && let Some(c) = developed(points, hints, besides, centre).filter(|c| simple(&c.flat))
    {
        return normalised(points, c);
    }
    normalised(points, projected?.0)
}

/// A layout before scaling into the square: the curve, the direction each
/// point is seen from, and the surface it was laid from.
struct Candidate {
    layout: Layout,
    flat: Vec<DVec2>,
    view: Vec<DVec3>,
    base: Base,
}

/// The candidate's curve scaled into the square, a margin inside it, each
/// way on its own, with the square's size on the surface.
fn normalised(points: &[DVec3], c: Candidate) -> Option<Laid> {
    let (lo, hi) = c.flat.iter().fold(
        (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
        |(lo, hi), q| (lo.min(*q), hi.max(*q)),
    );
    let extent = hi - lo;
    if !(positive(extent.x) && positive(extent.y)) {
        return None;
    }
    let (mean, _) = mean_stretch(points, &c.flat)?;
    let reach = 1.0 - 2.0 * MARGIN;
    let uv = c
        .flat
        .iter()
        .map(|q| DVec2::splat(MARGIN) + (*q - lo) / extent * reach)
        .collect();
    let scale = extent / reach;
    let pull = pull(&c.base, points);
    Some(Laid {
        layout: c.layout,
        uv,
        lu: scale.x / mean,
        lv: scale.y / mean,
        view: c.view,
        pull,
        base: c.base,
        lo: lo - DVec2::splat(MARGIN) * scale,
        scale,
    })
}

fn on_plane(points: &[DVec3], centre: DVec3, wide: DVec3, normal: DVec3) -> Candidate {
    let e1 = (wide - normal * wide.dot(normal)).normalize();
    let e2 = normal.cross(e1);
    Candidate {
        layout: Layout::Plane,
        flat: points
            .iter()
            .map(|p| DVec2::new((*p - centre).dot(e1), (*p - centre).dot(e2)))
            .collect(),
        view: vec![normal; points.len()],
        base: Base::Plane {
            origin: centre,
            e1,
            e2,
        },
    }
}

/// The sphere nearest the boundary, projected from its point opposite the
/// hole onto the plane touching it at the hole: none if it is too flat to
/// say anything a plane does not, or the boundary wraps so far round it
/// that the far point is among its points.
///
/// Where the faces beside give normals, the sphere is the one their
/// normal lines meet at the centre of (centre + r n = point, in least
/// squares): a boundary that is a flat circle lies on every sphere
/// through it, and only the normals say which. Without them, the sphere
/// through the points in least squares.
///
/// The hole is the cap the boundary's rays from the centre lean to, or
/// the one square to its plane (`flat`) when they lean nowhere: a rim on
/// the sphere's equator, as a tube's is. Where `besides` says which way
/// the faces beside lie, it is the cap away from them, however the rays
/// lean: a cup flaring out holds a ball larger than its half, and its
/// rays lean back down into the cup.
fn on_sphere(
    points: &[DVec3],
    normals: &[Option<DVec3>],
    besides: &[Option<DVec3>],
    centre: DVec3,
    size: f64,
    flat: DVec3,
) -> Option<Candidate> {
    let mut m = [[0.0; 4]; 4];
    let mut b = [0.0; 4];
    let given = normals.iter().filter(|n| n.is_some()).count();
    let (middle, r) = if given >= 3 {
        // [I n] (c, r) = p, about the centre, scaled to size
        for (p, n) in points.iter().zip(normals) {
            let Some(n) = n else { continue };
            let n = n.normalize_or_zero();
            let x = (*p - centre) / size;
            for k in 0..3 {
                let mut row = [0.0; 4];
                row[k] = 1.0;
                row[3] = n[k];
                for i in 0..4 {
                    for j in 0..4 {
                        m[i][j] += row[i] * row[j];
                    }
                    b[i] += row[i] * x[k];
                }
            }
        }
        let s = solve4(m, b)?;
        (DVec3::new(s[0], s[1], s[2]), s[3].abs())
    } else {
        // |x|² + D·x + e = 0 about the centre, scaled to size
        for p in points {
            let x = (*p - centre) / size;
            let row = [x.x, x.y, x.z, 1.0];
            for i in 0..4 {
                for j in 0..4 {
                    m[i][j] += row[i] * row[j];
                }
                b[i] -= row[i] * x.length_squared();
            }
        }
        let s = solve4(m, b)?;
        let middle = DVec3::new(-s[0] / 2.0, -s[1] / 2.0, -s[2] / 2.0);
        let r2 = middle.length_squared() - s[3];
        if !positive(r2) {
            return None;
        }
        (middle, r2.sqrt())
    };
    if !positive(r - 1e-6) || r > 50.0 {
        return None;
    }
    let r = r * size;
    let middle = centre + middle * size;
    let rays: Vec<DVec3> = points.iter().map(|p| (*p - middle).normalize()).collect();
    let lean = rays.iter().sum::<DVec3>() / rays.len() as f64;
    let mut towards = if lean.length() > LEAN {
        lean.normalize()
    } else {
        flat
    };
    let away = besides.iter().flatten().map(|b| -*b).sum::<DVec3>();
    if away.dot(towards) < 0.0 {
        towards = -towards;
    }
    let e1 = towards.any_orthonormal_vector();
    let e2 = towards.cross(e1);
    let mut flat = Vec::with_capacity(points.len());
    for y in &rays {
        let s = 1.0 + y.dot(towards);
        if s < 1e-3 {
            return None;
        }
        flat.push(DVec2::new(y.dot(e1), y.dot(e2)) * (2.0 * r / s));
    }
    Some(Candidate {
        layout: Layout::Sphere,
        flat,
        view: rays,
        base: Base::Sphere {
            middle,
            r,
            towards,
            e1,
            e2,
        },
    })
}

/// The cylinder whose axis the faces' normals cross most nearly square,
/// through the points in least squares, unrolled: none if the normals do
/// not lie near a plane (no cylinder), or the points wrap all the way
/// round it (a band, not a hole).
fn on_cylinder(points: &[DVec3], normals: &[DVec3], centre: DVec3, size: f64) -> Option<Candidate> {
    let spread = eigen_values_and_axes(&covariance(normals.iter().copied()));
    let (values, axes) = spread;
    if values[0] > 0.05 * values[1] {
        return None;
    }
    let axis = axes[0];
    let e1 = axis.any_orthonormal_vector();
    let e2 = axis.cross(e1);
    // the circle through the points seen along the axis: |q|² + D·q + e = 0
    let local: Vec<DVec2> = points
        .iter()
        .map(|p| DVec2::new((*p - centre).dot(e1), (*p - centre).dot(e2)) / size)
        .collect();
    let mut m = [[0.0; 4]; 4];
    let mut b = [0.0; 4];
    for q in &local {
        let row = [q.x, q.y, 1.0];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += row[i] * row[j];
            }
            b[i] -= row[i] * q.length_squared();
        }
    }
    // a 3 x 3 system in the corner of the 4 x 4 solver
    m[3][3] = 1.0;
    let s = solve4(m, b)?;
    let middle = DVec2::new(-s[0] / 2.0, -s[1] / 2.0);
    let r2 = middle.length_squared() - s[2];
    if !positive(r2) || r2.sqrt() > 50.0 {
        return None;
    }
    let r = r2.sqrt() * size;
    let middle = middle * size;
    let mut flat = Vec::with_capacity(points.len());
    let mut view = Vec::with_capacity(points.len());
    let mut last: Option<f64> = None;
    for p in points {
        let q = DVec2::new((*p - centre).dot(e1), (*p - centre).dot(e2)) - middle;
        let mut angle = q.y.atan2(q.x);
        if let Some(before) = last {
            // unwrapped: no step of more than half a turn
            angle += std::f64::consts::TAU * ((before - angle) / std::f64::consts::TAU).round();
        }
        last = Some(angle);
        flat.push(DVec2::new(r * angle, (*p - centre).dot(axis)));
        view.push((e1 * q.x + e2 * q.y).normalize_or_zero());
    }
    // back where it started: a hole, not a band round the cylinder
    if (flat[flat.len() - 1].x - flat[0].x).abs() > r * std::f64::consts::PI {
        return None;
    }
    Some(Candidate {
        layout: Layout::Cylinder,
        flat,
        view,
        base: Base::Cylinder {
            origin: centre,
            axis,
            e1,
            e2,
            middle,
            r,
        },
    })
}

/// Whether `x` is above zero: not when it is not a number either, as a
/// fit that failed gives.
fn positive(x: f64) -> bool {
    x > 0.0
}

/// Whether the closed curve through `flat` crosses itself.
fn simple(flat: &[DVec2]) -> bool {
    let n = flat.len();
    let segment = |k: usize| (flat[k], flat[(k + 1) % n]);
    let cross = |o: DVec2, a: DVec2, b: DVec2| (a - o).perp_dot(b - o);
    for i in 0..n {
        let (a, b) = segment(i);
        let (lo, hi) = (a.min(b), a.max(b));
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (c, d) = segment(j);
            if c.max(d).x < lo.x || c.min(d).x > hi.x || c.max(d).y < lo.y || c.min(d).y > hi.y {
                continue;
            }
            let (d1, d2) = (cross(a, b, c), cross(a, b, d));
            let (d3, d4) = (cross(c, d, a), cross(c, d, b));
            if d1 * d2 < 0.0 && d3 * d4 < 0.0 {
                return false;
            }
        }
    }
    true
}

/// The least and greatest ratio of a laid segment's length to its length
/// on the boundary.
fn stretch(points: &[DVec3], flat: &[DVec2]) -> Option<(f64, f64)> {
    let n = points.len();
    let mut ratios = (0..n).filter_map(|k| {
        let along = points[k].distance(points[(k + 1) % n]);
        (along > 1e-12).then(|| flat[k].distance(flat[(k + 1) % n]) / along)
    });
    let first = ratios.next()?;
    let (lo, hi) = ratios.fold((first, first), |(lo, hi), r| (lo.min(r), hi.max(r)));
    (lo > 0.0).then_some((lo, hi))
}

/// The mean ratio of laid length to boundary length, weighed by length,
/// and the boundary's length.
fn mean_stretch(points: &[DVec3], flat: &[DVec2]) -> Option<(f64, f64)> {
    let n = points.len();
    let (mut laid, mut along) = (0.0, 0.0);
    for k in 0..n {
        laid += flat[k].distance(flat[(k + 1) % n]);
        along += points[k].distance(points[(k + 1) % n]);
    }
    (laid > 0.0 && along > 0.0).then_some((laid / along, along))
}

fn covariance(vectors: impl Iterator<Item = DVec3>) -> DMat3 {
    let mut m = DMat3::ZERO;
    for v in vectors {
        m += DMat3::from_cols(v * v.x, v * v.y, v * v.z);
    }
    m
}

/// The eigenvectors of a symmetric matrix, by ascending eigenvalue.
fn eigen(m: &DMat3) -> [DVec3; 3] {
    eigen_values_and_axes(m).1
}

/// A symmetric matrix's eigenvalues, ascending, and their eigenvectors,
/// by Jacobi's rotations.
fn eigen_values_and_axes(m: &DMat3) -> ([f64; 3], [DVec3; 3]) {
    let mut a = m.to_cols_array_2d();
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..64 {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        let scale = a[0][0].abs() + a[1][1].abs() + a[2][2].abs();
        if off <= 1e-15 * scale.max(1e-300) {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-300 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let t = if theta == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for row in a.iter_mut() {
                let (x, y) = (row[p], row[q]);
                row[p] = c * x - s * y;
                row[q] = s * x + c * y;
            }
            // rows p and q (p < q), turned together
            let (upper, lower) = a.split_at_mut(q);
            for (x, y) in upper[p].iter_mut().zip(lower[0].iter_mut()) {
                let (vx, vy) = (*x, *y);
                *x = c * vx - s * vy;
                *y = s * vx + c * vy;
            }
            for row in v.iter_mut() {
                let (x, y) = (row[p], row[q]);
                row[p] = c * x - s * y;
                row[q] = s * x + c * y;
            }
        }
    }
    let mut order = [0, 1, 2];
    order.sort_by(|&i, &j| a[i][i].total_cmp(&a[j][j]));
    let axis = |k: usize| DVec3::new(v[0][k], v[1][k], v[2][k]).normalize_or_zero();
    (order.map(|k| a[k][k]), order.map(axis))
}

/// Solves the 4 x 4 system m x = b by elimination with partial pivoting;
/// none if it is singular.
fn solve4(mut m: [[f64; 4]; 4], mut b: [f64; 4]) -> Option<[f64; 4]> {
    let scale = m.iter().flatten().fold(0.0_f64, |s, x| s.max(x.abs()));
    for col in 0..4 {
        let pivot = (col..4).max_by(|&i, &j| m[i][col].abs().total_cmp(&m[j][col].abs()))?;
        if m[pivot][col].abs() <= 1e-12 * scale {
            return None;
        }
        m.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..4 {
            let f = m[row][col] / m[col][col];
            let (upper, lower) = m.split_at_mut(row);
            for (x, y) in lower[0][col..].iter_mut().zip(&upper[col][col..]) {
                *x -= f * y;
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = [0.0; 4];
    for row in (0..4).rev() {
        let known: f64 = (row + 1..4).map(|k| m[row][k] * x[k]).sum();
        x[row] = (b[row] - known) / m[row][row];
    }
    Some(x)
}

/// The boundary developed: laid at its own lengths, turning at each point
/// as it turns in the fill's tangent plane there (the face beside's where
/// `normals` gives it, otherwise the plane through the curve and the way
/// into the hole, as a film leaves its wire), what the turning lacks of
/// one turn bent in evenly along it and what is left open spread along
/// its length. No projection:
/// nothing is seen edge-on, so a junction of tubes lays as well as a flat
/// hole, and a curve with no face beside it lies as its own lengths say,
/// with no sphere to choose a side of. The fill is then a plate of its
/// own, on no surface (`Base::None`). None if the turning does not come
/// round once, near enough.
fn developed(
    points: &[DVec3],
    normals: &[Option<DVec3>],
    besides: &[Option<DVec3>],
    centre: DVec3,
) -> Option<Candidate> {
    let n = points.len();
    let at = |k: usize| points[k % n];
    // the tangent plane's normal at each point, turned so that the curve
    // runs round it anticlockwise, into the hole on its left
    let planes: Vec<DVec3> = (0..n)
        .map(|k| {
            let along = (at(k + 1) - at(k + n - 1)).normalize_or_zero();
            let inward = besides[k]
                .map(|b| -b)
                .filter(|b| *b != DVec3::ZERO)
                .unwrap_or(centre - points[k]);
            let own = along.cross(inward).normalize_or_zero();
            match normals[k]
                .map(|m| m.normalize_or_zero())
                .filter(|m| *m != DVec3::ZERO)
            {
                Some(m) if m.dot(own) < 0.0 => -m,
                Some(m) => m,
                None => own,
            }
        })
        .collect();
    let lengths: Vec<f64> = (0..n).map(|k| at(k).distance(at(k + 1))).collect();
    let total: f64 = lengths.iter().sum();
    if !positive(total) {
        return None;
    }
    // the turn at each point, from the stretch arriving to the one leaving,
    // both seen in its tangent plane
    let turns: Vec<f64> = (0..n)
        .map(|k| {
            let m = planes[k];
            let flatten = |d: DVec3| d - m * m.dot(d);
            let (a, b) = (flatten(at(k) - at(k + n - 1)), flatten(at(k + 1) - at(k)));
            if a.length() < 1e-9 * total || b.length() < 1e-9 * total {
                return 0.0;
            }
            m.dot(a.cross(b)).atan2(a.dot(b))
        })
        .collect();
    let turning: f64 = turns.iter().sum();
    let tau = std::f64::consts::TAU;
    if !(0.2 * tau..=5.0 * tau).contains(&turning) {
        return None;
    }
    // each turn kept as it is, and what the whole lacks of one turn bent
    // in evenly along the length: scaled instead, every turn takes its
    // share, a corner's too, and three tube ends picked apart (corners of
    // 90 degrees, arcs and gaps that run straight in the fill) laid each
    // corner at 60, the fill sheared hard into them and missing its sides
    // there by 0.8 degrees. Scaled where the even bend
    // would fold the curve.
    let walk = |scale: f64, even: f64| -> Vec<DVec2> {
        let mut flat = Vec::with_capacity(n + 1);
        let mut q = DVec2::ZERO;
        let mut heading = 0.0_f64;
        flat.push(q);
        for k in 0..n {
            heading += turns[k] * scale + even * lengths[k];
            q += DVec2::new(heading.cos(), heading.sin()) * lengths[k];
            flat.push(q);
        }
        // closed by spreading the gap along the length
        let open = flat[n] - flat[0];
        let mut s = 0.0;
        for k in 0..n {
            flat[k] -= open * (s / total);
            s += lengths[k];
        }
        flat.truncate(n);
        flat
    };
    let bent = walk(1.0, (tau - turning) / total);
    let flat = if simple(&bent) {
        bent
    } else {
        walk(tau / turning, 0.0)
    };
    Some(Candidate {
        layout: Layout::Developed,
        flat,
        view: planes,
        base: Base::None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle_points(n: usize, f: impl Fn(f64) -> DVec3) -> Vec<DVec3> {
        (0..n)
            .map(|k| f(std::f64::consts::TAU * k as f64 / n as f64))
            .collect()
    }

    #[test]
    fn a_planar_loop_lays_on_its_plane_unstretched() {
        // an ellipse tilted in space
        let (a, b) = (DVec3::new(30.0, 0.0, 10.0), DVec3::new(0.0, 12.0, 0.0));
        let points = circle_points(200, |t| {
            DVec3::new(5.0, -3.0, 2.0) + a * t.cos() + b * t.sin()
        });
        let laid = lay(
            &points,
            &vec![None; 200],
            &vec![None; 200],
            &vec![None; 200],
            false,
        )
        .unwrap();
        assert_eq!(laid.layout, Layout::Plane);
        // the square's sizes are the ellipse's diameters on the surface
        let (wa, wb) = (2.0 * a.length(), 2.0 * b.length());
        assert!((laid.lu - wa).abs() < 0.05 * wa, "{} {}", laid.lu, wa);
        assert!((laid.lv - wb).abs() < 0.05 * wb, "{} {}", laid.lv, wb);
        assert!(laid.uv.iter().all(|q| q.min_element() >= MARGIN - 1e-9 && q.max_element() <= 1.0 - MARGIN + 1e-9));
    }

    #[test]
    fn a_hole_round_a_pipe_unrolls_and_one_in_a_ball_projects() {
        // a hole three quarters round a pipe of radius 20: no plane lays
        // it flat without folding, the cylinder does
        let r = 20.0;
        let around = |t: f64| {
            // a rounded rectangle in (angle, height): 270 degrees by 30 mm
            let (c, s) = (t.cos(), t.sin());
            let angle = 2.35 * c.signum() * c.abs().powf(0.3);
            let height = 15.0 * s.signum() * s.abs().powf(0.3);
            (angle, height)
        };
        let points = circle_points(400, |t| {
            let (a, h) = around(t);
            DVec3::new(r * a.cos(), r * a.sin(), h)
        });
        let normals: Vec<Option<DVec3>> = circle_points(400, |t| {
            let (a, _) = around(t);
            DVec3::new(a.cos(), a.sin(), 0.0)
        })
        .into_iter()
        .map(Some)
        .collect();
        let laid = lay(
            &points,
            &normals,
            &normals,
            &vec![None; normals.len()],
            false,
        )
        .unwrap();
        assert_eq!(laid.layout, Layout::Cylinder);
        // a hole most of a hemisphere wide in a ball of radius 50
        let points = circle_points(300, |t| {
            let polar: f64 = 1.3;
            DVec3::new(polar.sin() * t.cos(), polar.sin() * t.sin(), polar.cos()) * 50.0
        });
        let normals: Vec<Option<DVec3>> = points.iter().map(|p| Some(p.normalize())).collect();
        let laid = lay(
            &points,
            &normals,
            &normals,
            &vec![None; normals.len()],
            false,
        )
        .unwrap();
        assert_eq!(laid.layout, Layout::Sphere);
    }

    #[test]
    fn a_curve_that_crosses_itself_is_not_simple() {
        let eight: Vec<DVec2> = (0..100)
            .map(|k| {
                let t = std::f64::consts::TAU * k as f64 / 100.0;
                DVec2::new(t.sin(), (2.0 * t).sin())
            })
            .collect();
        assert!(!simple(&eight));
        let round: Vec<DVec2> = (0..100)
            .map(|k| {
                let t = std::f64::consts::TAU * k as f64 / 100.0;
                DVec2::new(t.cos(), t.sin())
            })
            .collect();
        assert!(simple(&round));
    }

    #[test]
    fn a_stretch_a_projection_crushes_is_developed() {
        // a long base whose far end rises as an upright half circle: the
        // plane the base all but decides sees the circle's ends at a
        // sixteenth of their length; with no face beside
        // it, laid at its own lengths instead. Under a square base the
        // plane leans 17 degrees towards the circle and sees it at no less
        // than 0.29 of its length, within `UNEVEN`: laid on that plane
        let boundary = |long: f64| {
            let mut points = Vec::new();
            let corners = [
                DVec3::ZERO,
                DVec3::new(long, 0.0, 0.0),
                DVec3::new(long, 40.0, 0.0),
                DVec3::new(0.0, 40.0, 0.0),
            ];
            for k in 0..3 {
                for m in 0..40 {
                    points.push(corners[k].lerp(corners[k + 1], m as f64 / 40.0));
                }
            }
            for m in 0..60 {
                let a = std::f64::consts::PI * m as f64 / 60.0;
                points.push(DVec3::new(0.0, 20.0 + 20.0 * a.cos(), 20.0 * a.sin()));
            }
            points
        };
        let square = boundary(40.0);
        let none = vec![None; square.len()];
        let leaning = lay(&square, &none, &none, &none, false).unwrap();
        assert_eq!(leaning.layout, Layout::Plane);
        let points = boundary(200.0);
        let none = vec![None; points.len()];
        let laid = lay(&points, &none, &none, &none, false).unwrap();
        assert_eq!(laid.layout, Layout::Developed);
        // every stretch laid at its own length, near enough
        let n = points.len();
        let ratio = |k: usize| {
            let laid_len = DVec2::new(
                (laid.uv[(k + 1) % n].x - laid.uv[k].x) * laid.lu,
                (laid.uv[(k + 1) % n].y - laid.uv[k].y) * laid.lv,
            )
            .length();
            laid_len / points[k].distance(points[(k + 1) % n])
        };
        let (lo, hi) = (0..n)
            .map(ratio)
            .fold((f64::INFINITY, 0.0_f64), |(lo, hi), r| {
                (lo.min(r), hi.max(r))
            });
        assert!(hi / lo < 1.5, "{lo} {hi}");
    }

    #[test]
    fn a_saddle_curve_with_no_faces_lies_on_its_plane() {
        // a potato chip's rim: a projection sees it evenly, and with no
        // face beside it no sphere is guessed at
        let points = circle_points(200, |t| {
            DVec3::new(50.0 * t.cos(), 35.0 * t.sin(), 12.0 * (2.0 * t).cos())
        });
        let none = vec![None; 200];
        assert_eq!(
            lay(&points, &none, &none, &none, false).unwrap().layout,
            Layout::Plane
        );
    }
}
