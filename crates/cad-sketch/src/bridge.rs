//! A bridge between two curves (Bridge Curve as part of the 3D Sketch; on a
//! plane too). One control point curve from a place on one curve, edge or face
//! to a place on another, each end meeting what it lies on in Contact,
//! Tangent, Curvature or Flow (G0 to G3) with a tension for each, as a guide
//! across a join starts from. A sketch on a plane is read as space at height
//! 0.
//!
//! Pure: what each end lies on, read where it is ([`Read`]), and where the
//! curve's poles go ([`poles`]). The 3D Sketch's Bridge tool
//! (`tools::bridge`) places its ends and holds them with the sketch's own
//! relations, which the engine's solver keeps as the model changes; this
//! module only says what shape they start from, so the solve has nothing to
//! move.
//!
//! The curve is one Bezier, of degree three to seven: an end met in order `k`
//! (Contact 0 to Flow 3) fixes its first `k + 1` poles, and what poles are
//! left over carry on the way each end leaves, so even two ends in contact
//! make a curve with control points to shape. With a curve's way `T`,
//! curvature vector `K` and that's rate by arc length `R` where an end lies,
//! and a speed `α` (the tension times what the chord and the turn ask), the
//! bridge's derivatives there are `α T`, `α² K` and `α³ R`: geometric
//! continuity of each order, nothing more forced on it. Those are only what
//! the end's order fixes: a curve that keeps G2 may also speed up along its
//! way there, `β T` more in its second derivative, and one that keeps G3 `γ T`
//! more in its third (with `3 α β K` from the first), the shape unchanged as
//! far as the end's order reads it. `β` and `γ` are the end's G2 and G3
//! tensions, as legs: each moves its control point (the third, the fourth
//! from the end) along the end's way by that many times the first leg, 0
//! where they are evenly spaced.

use crate::space::Lens;
use cad_protocol::sketch::{ConstraintKind, Geometry, Point2, SpaceShape};

pub type V3 = [f64; 3];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: V3) -> V3 {
    let l = len(a);
    if l < 1e-300 { a } else { mul(a, 1.0 / l) }
}

/// How an end of a bridge meets what it lies on: the words every surface tool
/// uses, and Flow (G3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Meet {
    Contact,
    #[default]
    Tangent,
    Curvature,
    Flow,
}

impl Meet {
    pub const ALL: [Meet; 4] = [Meet::Contact, Meet::Tangent, Meet::Curvature, Meet::Flow];

    /// Its order of continuity, G0 to G3.
    pub fn order(self) -> usize {
        match self {
            Meet::Contact => 0,
            Meet::Tangent => 1,
            Meet::Curvature => 2,
            Meet::Flow => 3,
        }
    }

    /// Its word, in the language showing.
    pub fn title(self) -> cad_words::Msg {
        use cad_words::sketch::tools_bridge as words;
        match self {
            Meet::Contact => words::CONTACT,
            Meet::Tangent => words::TANGENT,
            Meet::Curvature => words::CURVATURE,
            Meet::Flow => words::FLOW,
        }
    }

    /// Its id, as a script or the pane names it (`option("meet", ...)`).
    pub fn id(self) -> &'static str {
        match self {
            Meet::Contact => "contact",
            Meet::Tangent => "tangent",
            Meet::Curvature => "curvature",
            Meet::Flow => "flow",
        }
    }

    /// The one `id` names, in any case.
    pub fn of_id(id: &str) -> Option<Meet> {
        Meet::ALL
            .into_iter()
            .find(|m| m.id().eq_ignore_ascii_case(id))
    }

    /// G0 to G3, as the label beside the word says it.
    pub fn g(self) -> &'static str {
        match self {
            Meet::Contact => "G0",
            Meet::Tangent => "G1",
            Meet::Curvature => "G2",
            Meet::Flow => "G3",
        }
    }

    /// Tab's next, round the four; on a face round three, as a face has no
    /// one rate its bend changes by.
    pub fn next(self, face: bool) -> Meet {
        match self {
            Meet::Contact => Meet::Tangent,
            Meet::Tangent => Meet::Curvature,
            Meet::Curvature if face => Meet::Contact,
            Meet::Curvature => Meet::Flow,
            Meet::Flow => Meet::Contact,
        }
    }

    /// The relation of the sketch that holds it past the end being on what it
    /// meets: none for Contact.
    pub fn kind(self) -> Option<ConstraintKind> {
        match self {
            Meet::Contact => None,
            Meet::Tangent => Some(ConstraintKind::Tangent),
            Meet::Curvature => Some(ConstraintKind::Curvature),
            Meet::Flow => Some(ConstraintKind::Flow),
        }
    }
}

/// A curve where an end lies: its own way there (unit, the way it runs), its
/// curvature vector, and that's rate by arc length the way it runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveAt {
    pub tangent: V3,
    pub bend: V3,
    pub rate: V3,
}

/// What an end lies on, read where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Read {
    pub p: V3,
    /// On a curve, or a model's edge.
    pub curve: Option<CurveAt>,
    /// On a face: its normal there, and how it curves (its second fundamental
    /// form, `xx, xy, xz, yy, yz, zz`) where that is known.
    pub face: Option<(V3, Option<[f64; 6]>)>,
}

/// One end of a bridge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct End {
    pub read: Read,
    pub meet: Meet,
    /// Its tensions, G1 to G3. G1: how long it runs on before it turns, 1 a
    /// round arc's. G2 and G3: how much further along its way its third and
    /// fourth control points are than even spacing puts them, in legs (the
    /// first leg's length), 0 even.
    pub tension: [f64; 3],
    /// It leaves the other way along its curve.
    pub flip: bool,
    /// A contact end's way out as a bridge kept has it, its first derivative
    /// by the bridge's own parameter: where a contact end has a control
    /// point the ends do not place (G0 with G0 or G1), Edit Bridge keeps it
    /// where it was. None, the tool's own.
    pub lead: Option<V3>,
}

/// The tensions an end starts with: a round arc's, evenly spaced.
pub const TENSIONS: [f64; 3] = [1.0, 0.0, 0.0];

/// How far a G1 tension goes; G2 and G3 tensions go as far either way.
pub const TENSION_G1: std::ops::RangeInclusive<f64> = 0.05..=20.0;
pub const TENSION_MORE: std::ops::RangeInclusive<f64> = -20.0..=20.0;

impl End {
    /// How it meets as it can: what lies on nothing to leave along meets in
    /// contact, and a face takes no flow.
    pub fn order(&self) -> usize {
        let most = match (self.read.curve, self.read.face) {
            (Some(_), _) => 3,
            (None, Some(_)) => 2,
            (None, None) => 0,
        };
        self.meet.order().min(most)
    }
}

/// The way out of end `e` towards `to` (unit), where it meets in more than
/// contact: along its curve, the way nearer `to` unless flipped; on a face, in
/// its tangent plane towards `to`.
pub fn way(e: &End, to: V3) -> Option<V3> {
    if e.order() == 0 {
        return None;
    }
    let aim = sub(to, e.read.p);
    if let Some(c) = e.read.curve {
        // toward what lies across; where the curve runs square to it, up
        // first, so two ends square to the gap leave alike, an arch
        let toward = dot(c.tangent, unit(aim));
        let ahead = if toward.abs() > 0.05 {
            toward
        } else {
            let t = c.tangent;
            [t[2], t[1], t[0]]
                .into_iter()
                .find(|x| x.abs() > 0.1)
                .unwrap_or(1.0)
        };
        let t = if ahead < 0.0 {
            mul(c.tangent, -1.0)
        } else {
            c.tangent
        };
        return Some(if e.flip { mul(t, -1.0) } else { t });
    }
    let (n, _) = e.read.face?;
    let flat = sub(aim, mul(n, dot(n, aim)));
    (len(flat) > 1e-12).then(|| unit(flat))
}

/// What an end asks of the bridge's derivatives there, leaving along `w` at
/// speed `alpha`, for a curve of degree `n`: the first three (the second and
/// third zero where it does not meet in that order). Its G2 and G3 tensions
/// in legs (`alpha / n` long) are `β = t₂ α (n - 1)` and
/// `γ = t₃ α (n - 1)(n - 2)`, which move the third and fourth control points
/// `t₂` and `t₃` legs along `w`.
fn asked(e: &End, w: V3, alpha: f64, n: usize) -> [V3; 3] {
    let order = e.order();
    let mut d = [mul(w, alpha), [0.0; 3], [0.0; 3]];
    let nf = n as f64;
    let beta = e.tension[1] * alpha * (nf - 1.0);
    let k = match (e.read.curve, e.read.face) {
        (Some(c), _) => c.bend,
        (None, Some((n, Some(form)))) => mul(n, form_of(&form, w)),
        _ => [0.0; 3],
    };
    if order >= 2 {
        d[1] = add(mul(k, alpha * alpha), mul(w, beta));
    }
    if order >= 3
        && let Some(c) = e.read.curve
    {
        // the rate read the way the bridge leaves
        let sign = if dot(c.tangent, w) < 0.0 { -1.0 } else { 1.0 };
        let gamma = e.tension[2] * alpha * (nf - 1.0) * (nf - 2.0);
        d[2] = add(
            add(
                mul(c.rate, sign * alpha * alpha * alpha),
                mul(k, 3.0 * alpha * beta),
            ),
            mul(w, gamma),
        );
    }
    d
}

fn form_of(w: &[f64; 6], a: V3) -> f64 {
    let [xx, xy, xz, yy, yz, zz] = *w;
    a[0] * (xx * a[0] + xy * a[1] + xz * a[2])
        + a[1] * (xy * a[0] + yy * a[1] + yz * a[2])
        + a[2] * (xz * a[0] + yz * a[1] + zz * a[2])
}

/// The curve's degree for ends `a` and `b`: enough poles for what both ask,
/// and no fewer than a cubic's four, so there is shape to edit.
pub fn degree(a: &End, b: &End) -> usize {
    (a.order() + b.order() + 1).max(3)
}

/// The bridge's poles from `a` to `b`, a Bezier of [`degree`]. None where its
/// ends are at one place.
pub fn poles(a: &End, b: &End) -> Option<Vec<V3>> {
    let c = sub(b.read.p, a.read.p);
    let chord = len(c);
    if chord < 1e-9 {
        return None;
    }
    let (wa, wb) = (way(a, b.read.p), way(b, a.read.p));
    // a round arc's speed for the turn end to end
    let speed = speed(a, b);
    let n = degree(a, b);
    // the derivatives each end asks, the end's read leaving it (`C(t) = B(1 - t)`)
    let mut da = wa.map(|w| asked(a, w, speed * a.tension[0], n));
    let mut db = wb.map(|w| asked(b, w, speed * b.tension[0], n));
    let (oa, ob) = (
        if da.is_some() { a.order() } else { 0 },
        if db.is_some() { b.order() } else { 0 },
    );
    // what a contact end would leave by, to shape the poles left over: as a
    // parabola through both ends would (B'(0) + B'(1) = 2c), else the chord
    let lead_a = match (da, db, a.lead) {
        (Some(d), ..) => d[0],
        (None, _, Some(l)) => l,
        (None, Some(e), None) => add(mul(c, 2.0), e[0]),
        (None, None, None) => c,
    };
    let lead_b = match (db, da, b.lead) {
        (Some(e), ..) => e[0],
        (None, _, Some(l)) => l,
        (None, Some(d), None) => sub(d[0], mul(c, 2.0)),
        (None, None, None) => mul(c, -1.0),
    };
    let da = da.get_or_insert([lead_a, [0.0; 3], [0.0; 3]]);
    let db = db.get_or_insert([lead_b, [0.0; 3], [0.0; 3]]);
    // how many poles each end fixes: what it asks, then the rest a pole at a
    // time to whichever fixes fewer
    let (mut ka, mut kb) = (oa, ob);
    while ka + kb + 2 < n + 1 {
        if kb < ka { kb += 1 } else { ka += 1 }
    }
    let from_a = from_end(a.read.p, da, ka, n);
    let from_b = from_end(b.read.p, db, kb, n);
    let mut out = from_a;
    out.extend(from_b.into_iter().rev());
    debug_assert_eq!(out.len(), n + 1);
    Some(out)
}

fn angle(a: V3, b: V3) -> f64 {
    let d = (dot(a, b) / (len(a) * len(b)).max(1e-300)).clamp(-1.0, 1.0);
    d.acos()
}

/// The first `k + 1` poles of a Bezier of degree `n` from its point `p` and
/// its first three derivatives there `d`: `Δʲ P₀ = dʲ (n - j)! / n!`.
fn from_end(p: V3, d: &[V3; 3], k: usize, n: usize) -> Vec<V3> {
    let mut diffs = vec![p];
    let mut fall = 1.0;
    for j in 1..=k {
        fall *= (n + 1 - j) as f64;
        let dj = d.get(j - 1).copied().unwrap_or([0.0; 3]);
        diffs.push(mul(dj, 1.0 / fall));
    }
    // P_i = Σ C(i, j) Δʲ P₀
    (0..=k)
        .map(|i| {
            let mut q = [0.0; 3];
            let mut choose = 1.0;
            for (j, dj) in diffs.iter().enumerate().take(i + 1) {
                if j > 0 {
                    choose = choose * (i + 1 - j) as f64 / j as f64;
                }
                q = add(q, mul(*dj, choose));
            }
            q
        })
        .collect()
}

/// A sketch on a plane seen as space at height 0, square on: a point's x and y
/// are where it is seen ([`Lens::to_sketch`]).
pub fn plane_lens() -> Lens {
    Lens {
        frame: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        eye: None,
        plane: None,
    }
}

/// Why a curve of a sketch on a plane is no place for a bridge's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotBridged {
    /// A closed B-spline (periodic): none of the sketch's spline maths reads
    /// one yet ([`crate::spline::Nurbs::of`]).
    Closed,
    /// A point, or nothing a bridge can leave along.
    NoCurve,
}

/// A curve of a sketch on a plane, in space at height 0, as [`read_curve`]
/// reads one: a line, an arc, a circle whole, a B-spline; an ellipse or a piece
/// of one exactly, a circle's rational spline stretched along its axes (an
/// affine map keeps a rational curve exact, and the circle's angle is the
/// ellipse's own parameter).
pub fn lifted(g: &Geometry) -> Result<SpaceShape, NotBridged> {
    let up = |p: [f64; 2]| [p[0], p[1], 0.0];
    let z = [0.0, 0.0, 1.0];
    match g {
        Geometry::Circle { center, radius } => {
            Ok(SpaceShape::whole_circle(up(*center), z, *radius))
        }
        Geometry::BSpline { periodic: true, .. } => Err(NotBridged::Closed),
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } => Ok(stretched(
            SpaceShape::WholeCircle {
                start: [1.0, 0.0, 0.0],
                center: [0.0; 3],
                normal: z,
            },
            *center,
            *major_radius,
            *minor_radius,
            *angle,
        )),
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            start_angle,
            end_angle,
        } => Ok(stretched(
            SpaceShape::Arc {
                start: [start_angle.cos(), start_angle.sin(), 0.0],
                center: [0.0; 3],
                end: [end_angle.cos(), end_angle.sin(), 0.0],
                normal: z,
            },
            *center,
            *major_radius,
            *minor_radius,
            *angle,
        )),
        Geometry::Point { .. } => Err(NotBridged::NoCurve),
        _ => SpaceShape::of_top(g, 0.0).ok_or(NotBridged::NoCurve),
    }
}

/// A unit circle's arc made the ellipse round `center`, `a` along the axis at
/// `angle` and `b` across.
fn stretched(unit: SpaceShape, center: Point2, a: f64, b: f64, angle: f64) -> SpaceShape {
    let (s, c) = angle.sin_cos();
    let SpaceShape::BSpline {
        poles,
        weights,
        knots,
        multiplicities,
        degree,
    } = unit.as_spline()
    else {
        return unit;
    };
    SpaceShape::BSpline {
        poles: poles
            .into_iter()
            .map(|p| {
                let (x, y) = (a * p[0], b * p[1]);
                [center[0] + c * x - s * y, center[1] + s * x + c * y, 0.0]
            })
            .collect(),
        weights,
        knots,
        multiplicities,
        degree,
    }
}

/// The bridge as a curve of a sketch on a plane: its poles as seen there.
pub fn plane_shape(poles: &[V3]) -> Geometry {
    let degree = poles.len() as u32 - 1;
    Geometry::BSpline {
        poles: poles.iter().map(|p| [p[0], p[1]]).collect(),
        weights: vec![1.0; poles.len()],
        knots: vec![0.0, 1.0],
        multiplicities: vec![degree + 1, degree + 1],
        degree,
        periodic: false,
    }
}

/// The bridge as a curve of the sketch: a Bezier as a clamped B-spline.
pub fn shape(poles: Vec<V3>) -> SpaceShape {
    let degree = poles.len() as u32 - 1;
    SpaceShape::BSpline {
        poles,
        weights: vec![],
        knots: vec![0.0, 1.0],
        multiplicities: vec![degree + 1, degree + 1],
        degree,
    }
}

// ------------------------------------------------------- reading a curve

/// A curve in homogeneous coordinates: its poles `(w x, w y, w z, w)`, its
/// knots repeated by their multiplicities, its degree.
#[derive(Clone, Debug, PartialEq)]
struct Hom {
    poles: Vec<[f64; 4]>,
    flat: Vec<f64>,
    degree: usize,
}

impl Hom {
    fn of(shape: &SpaceShape) -> Option<Hom> {
        match shape {
            SpaceShape::Line { start, end } => Some(Hom {
                poles: vec![h(*start, 1.0), h(*end, 1.0)],
                flat: vec![0.0, 0.0, 1.0, 1.0],
                degree: 1,
            }),
            SpaceShape::Arc { .. } | SpaceShape::WholeCircle { .. } => Hom::of(&shape.as_spline()),
            SpaceShape::BSpline {
                poles,
                weights,
                knots,
                multiplicities,
                degree,
            } => {
                let mut flat = vec![];
                for (k, m) in knots.iter().zip(multiplicities) {
                    flat.extend(std::iter::repeat_n(*k, *m as usize));
                }
                let degree = *degree as usize;
                (degree >= 1 && flat.len() == poles.len() + degree + 1).then(|| Hom {
                    poles: poles
                        .iter()
                        .enumerate()
                        .map(|(i, p)| h(*p, weights.get(i).copied().unwrap_or(1.0)))
                        .collect(),
                    flat,
                    degree,
                })
            }
            _ => None,
        }
    }

    fn range(&self) -> (f64, f64) {
        (self.flat[self.degree], self.flat[self.poles.len()])
    }

    /// Its derivative, a curve of one degree less (its hodograph).
    fn derived(&self) -> Option<Hom> {
        let p = self.degree;
        if p == 0 {
            return None;
        }
        let poles = (0..self.poles.len() - 1)
            .map(|i| {
                let span = self.flat[i + p + 1] - self.flat[i + 1];
                let k = if span > 0.0 { p as f64 / span } else { 0.0 };
                let (a, b) = (self.poles[i], self.poles[i + 1]);
                [
                    (b[0] - a[0]) * k,
                    (b[1] - a[1]) * k,
                    (b[2] - a[2]) * k,
                    (b[3] - a[3]) * k,
                ]
            })
            .collect();
        Some(Hom {
            poles,
            flat: self.flat[1..self.flat.len() - 1].to_vec(),
            degree: p - 1,
        })
    }

    /// Its homogeneous point at `u`, by de Boor.
    fn at(&self, u: f64) -> [f64; 4] {
        let p = self.degree;
        let n = self.poles.len();
        let (lo, hi) = self.range();
        let u = u.clamp(lo, hi);
        let mut k = p;
        while k + 1 < n && self.flat[k + 1] <= u {
            k += 1;
        }
        let mut d: Vec<[f64; 4]> = (0..=p).map(|j| self.poles[k - p + j]).collect();
        for r in 1..=p {
            for j in (r..=p).rev() {
                let i = k - p + j;
                let span = self.flat[i + p + 1 - r] - self.flat[i];
                let a = if span > 0.0 {
                    (u - self.flat[i]) / span
                } else {
                    0.0
                };
                let before = d[j - 1];
                for (x, b) in d[j].iter_mut().zip(before) {
                    *x = (1.0 - a) * b + a * *x;
                }
            }
        }
        d[p]
    }
}

fn h(p: V3, w: f64) -> [f64; 4] {
    [p[0] * w, p[1] * w, p[2] * w, w]
}

/// Where a curve's parameter runs, a line's 0 to 1.
pub fn range(shape: &SpaceShape) -> Option<(f64, f64)> {
    Hom::of(shape).map(|h| h.range())
}

/// A curve's point and its first three derivatives at `u`: a line, an arc, a
/// B-spline in space (rational too).
pub fn derivatives(shape: &SpaceShape, u: f64) -> Option<[V3; 4]> {
    let mut curve = Hom::of(shape)?;
    // the homogeneous curve's derivatives: A and w
    let mut hd = [[0.0; 4]; 4];
    hd[0] = curve.at(u);
    for slot in hd.iter_mut().skip(1) {
        match curve.derived() {
            Some(next) => {
                *slot = next.at(u);
                curve = next;
            }
            None => break,
        }
    }
    let a = |k: usize| [hd[k][0], hd[k][1], hd[k][2]];
    let w = |k: usize| hd[k][3];
    if w(0).abs() < 1e-300 {
        return None;
    }
    // C = A / w: C' = (A' - w' C) / w, C'' = (A'' - 2 w' C' - w'' C) / w,
    // C''' = (A''' - 3 w' C'' - 3 w'' C' - w''' C) / w
    let c0 = mul(a(0), 1.0 / w(0));
    let c1 = mul(sub(a(1), mul(c0, w(1))), 1.0 / w(0));
    let c2 = mul(
        sub(sub(a(2), mul(c1, 2.0 * w(1))), mul(c0, w(2))),
        1.0 / w(0),
    );
    let c3 = mul(
        sub(
            sub(sub(a(3), mul(c2, 3.0 * w(1))), mul(c1, 3.0 * w(2))),
            mul(c0, w(3)),
        ),
        1.0 / w(0),
    );
    Some([c0, c1, c2, c3])
}

/// What a curve gives an end that lies on it at `u`: where, its way, its bend
/// and how fast that changes, from its first three derivatives.
pub fn read_curve(shape: &SpaceShape, u: f64) -> Option<Read> {
    let [p, a, b, d] = derivatives(shape, u)?;
    let aa = dot(a, a);
    if aa < 1e-24 {
        return None;
    }
    let w = cross(a, b);
    let k = mul(cross(w, a), 1.0 / (aa * aa));
    let dk = add(cross(cross(a, d), a), cross(w, b));
    let ab = dot(a, b);
    let rate = mul(
        sub(
            mul(dk, 1.0 / (aa * aa)),
            mul(cross(w, a), 4.0 * ab / (aa * aa * aa)),
        ),
        1.0 / aa.sqrt(),
    );
    Some(Read {
        p,
        curve: Some(CurveAt {
            tangent: unit(a),
            bend: k,
            rate,
        }),
        face: None,
    })
}

/// Where along a curve comes nearest the point seen at `q` through `lens`, in
/// its own parameter.
pub fn nearest_seen(shape: &SpaceShape, lens: &Lens, q: Point2) -> Option<f64> {
    let curve = Hom::of(shape)?;
    let (lo, hi) = curve.range();
    let off = |u: f64| {
        let p = curve.at(u);
        if p[3].abs() < 1e-300 {
            return f64::INFINITY;
        }
        let s = lens.to_sketch([p[0] / p[3], p[1] / p[3], p[2] / p[3]]);
        (s[0] - q[0]).hypot(s[1] - q[1])
    };
    const SAMPLES: usize = 256;
    let step = (hi - lo) / SAMPLES as f64;
    let mut best = (lo, f64::INFINITY);
    for i in 0..=SAMPLES {
        let u = lo + step * i as f64;
        let d = off(u);
        if d < best.1 {
            best = (u, d);
        }
    }
    // closer, within a sample either side
    let (mut a, mut b) = ((best.0 - step).max(lo), (best.0 + step).min(hi));
    for _ in 0..40 {
        let (m1, m2) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
        if off(m1) < off(m2) {
            b = m2;
        } else {
            a = m1;
        }
    }
    Some((a + b) / 2.0)
}

/// How far along a curve `u` is, by its length: 0 at its start, 1 at its end.
pub fn fraction(shape: &SpaceShape, u: f64) -> f64 {
    let Some((lo, hi)) = range(shape) else {
        return 0.0;
    };
    let speed = |t: f64| derivatives(shape, t).map_or(0.0, |d| len(d[1]));
    // Simpson's rule, an even number of steps
    let length = |from: f64, to: f64| {
        const STEPS: usize = 48;
        let hstep = (to - from) / STEPS as f64;
        let mut s = speed(from) + speed(to);
        for i in 1..STEPS {
            s += speed(from + hstep * i as f64) * if i % 2 == 1 { 4.0 } else { 2.0 };
        }
        s * hstep / 3.0
    };
    let total = length(lo, hi);
    if total < 1e-12 {
        return 0.0;
    }
    (length(lo, u.clamp(lo, hi)) / total).clamp(0.0, 1.0)
}

/// Where along a curve is `f` of the way by its length ([`fraction`]'s
/// inverse), in its own parameter.
pub fn at_fraction(shape: &SpaceShape, f: f64) -> Option<f64> {
    let (lo, hi) = range(shape)?;
    let f = f.clamp(0.0, 1.0);
    let (mut a, mut b) = (lo, hi);
    for _ in 0..48 {
        let m = (a + b) / 2.0;
        if fraction(shape, m) < f {
            a = m;
        } else {
            b = m;
        }
    }
    Some((a + b) / 2.0)
}

/// Where a tension arrow ends for end `e` of `poles` (its first pole, else its
/// last, `start` saying which): at the pole next to it, along its way. With
/// the speed that made them, it reads the tension back ([`tension_at`]).
pub fn arrow_tip(poles: &[V3], start: bool) -> Option<(V3, V3)> {
    if poles.len() < 2 {
        return None;
    }
    let (p, q) = if start {
        (poles[0], poles[1])
    } else {
        (poles[poles.len() - 1], poles[poles.len() - 2])
    };
    Some((p, q))
}

/// The tension that puts the pole next to an end at `reach` from it, for a
/// bridge of degree `n` whose speed is `speed`.
pub fn tension_at(reach: f64, n: usize, speed: f64) -> f64 {
    (reach * n as f64 / speed.max(1e-12)).clamp(0.05, 20.0)
}

/// The tensions end `e` has on a bridge of degree `n` running at `speed`,
/// leaving along `w` with derivatives `d` (by the bridge's own parameter, 0
/// to 1): [`asked`] read backwards, for a bridge kept to be edited. Its curvature `K` lies square to `w`, so the
/// second derivative along `w` is the G2 tension's `β` alone and the third's
/// the curvature's rate's part and the G3 tension's `γ`. A tension of an
/// order it does not meet in stays as `e` has it.
pub fn tensions_of(e: &End, w: V3, n: usize, speed: f64, d: [V3; 3]) -> [f64; 3] {
    let mut t = e.tension;
    let order = e.order();
    let alpha = dot(d[0], w);
    if order == 0 || alpha <= 1e-12 {
        return t;
    }
    let more = |x: f64| x.clamp(*TENSION_MORE.start(), *TENSION_MORE.end());
    let nf = n as f64;
    t[0] = (alpha / speed.max(1e-12)).clamp(*TENSION_G1.start(), *TENSION_G1.end());
    if order >= 2 && n >= 2 {
        t[1] = more(dot(d[1], w) / (alpha * (nf - 1.0)));
    }
    if order >= 3
        && n >= 3
        && let Some(c) = e.read.curve
    {
        let sign = if dot(c.tangent, w) < 0.0 { -1.0 } else { 1.0 };
        let gamma = dot(d[2], w) - sign * alpha * alpha * alpha * dot(c.rate, w);
        t[2] = more(gamma / (alpha * (nf - 1.0) * (nf - 2.0)));
    }
    t
}

/// Where along `shape` is nearest `p`, in space: a search along it, then
/// Newton's method.
pub fn nearest(shape: &SpaceShape, p: V3) -> Option<f64> {
    let (lo, hi) = range(shape)?;
    const STEPS: usize = 400;
    let mut best = (f64::INFINITY, lo);
    for i in 0..=STEPS {
        let u = lo + (hi - lo) * i as f64 / STEPS as f64;
        let d = len(sub(derivatives(shape, u)?[0], p));
        if d < best.0 {
            best = (d, u);
        }
    }
    let mut u = best.1;
    for _ in 0..50 {
        let [q, a, b, _] = derivatives(shape, u)?;
        let r = sub(q, p);
        let slope = dot(a, a) + dot(r, b);
        if slope.abs() < 1e-300 {
            break;
        }
        let step = dot(r, a) / slope;
        u = (u - step).clamp(lo, hi);
        if step.abs() < 1e-15 * (hi - lo).abs().max(1.0) {
            break;
        }
    }
    Some(u)
}

/// The speed the bridge between `a` and `b` runs at, tension 1: what a round
/// arc through the turn between their ways would.
pub fn speed(a: &End, b: &End) -> f64 {
    let c = sub(b.read.p, a.read.p);
    let chord = len(c);
    let aim = unit(c);
    let (wa, wb) = (way(a, b.read.p), way(b, a.read.p));
    let turn = match (wa, wb) {
        (Some(p), Some(q)) => angle(p, mul(q, -1.0)),
        (Some(p), None) => 2.0 * angle(p, aim),
        (None, Some(q)) => 2.0 * angle(q, mul(aim, -1.0)),
        (None, None) => 0.0,
    };
    let turn = if turn.is_finite() { turn } else { 0.0 };
    let quarter = (turn.min(std::f64::consts::PI) / 4.0).cos();
    chord / (quarter * quarter)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on_line(p: V3, t: V3) -> Read {
        Read {
            p,
            curve: Some(CurveAt {
                tangent: t,
                bend: [0.0; 3],
                rate: [0.0; 3],
            }),
            face: None,
        }
    }

    fn end(read: Read, meet: Meet) -> End {
        End {
            read,
            meet,
            tension: TENSIONS,
            flip: false,
            lead: None,
        }
    }

    /// A Bezier's point and first three derivatives at its start.
    fn start_of(p: &[V3]) -> [V3; 4] {
        let n = (p.len() - 1) as f64;
        let d1 = mul(sub(p[1], p[0]), n);
        let d2 = mul(add(sub(p[2], mul(p[1], 2.0)), p[0]), n * (n - 1.0));
        let d3 = mul(
            sub(add(sub(p[3], mul(p[2], 3.0)), mul(p[1], 3.0)), p[0]),
            n * (n - 1.0) * (n - 2.0),
        );
        [p[0], d1, d2, d3]
    }

    fn reversed(p: &[V3]) -> Vec<V3> {
        p.iter().rev().copied().collect()
    }

    #[test]
    fn its_degree_is_what_both_ends_ask_and_never_less_than_a_cubic() {
        let a = on_line([0.0; 3], [1.0, 0.0, 0.0]);
        let b = on_line([10.0, 10.0, 0.0], [0.0, 1.0, 0.0]);
        for (ma, mb, n) in [
            (Meet::Contact, Meet::Contact, 3),
            (Meet::Tangent, Meet::Tangent, 3),
            (Meet::Curvature, Meet::Tangent, 4),
            (Meet::Curvature, Meet::Curvature, 5),
            (Meet::Flow, Meet::Curvature, 6),
            (Meet::Flow, Meet::Flow, 7),
        ] {
            let p = poles(&end(a, ma), &end(b, mb)).unwrap();
            assert_eq!(p.len(), n + 1, "{ma:?} {mb:?}");
            assert_eq!(p[0], a.p);
            assert_eq!(*p.last().unwrap(), b.p);
        }
    }

    #[test]
    fn in_tangency_two_square_edges_make_a_round_arc() {
        // leaving along X, arriving down Y: a quarter round
        let a = on_line([0.0; 3], [1.0, 0.0, 0.0]);
        let b = on_line([10.0, -10.0, 0.0], [0.0, 1.0, 0.0]);
        let p = poles(&end(a, Meet::Tangent), &end(b, Meet::Tangent)).unwrap();
        assert_eq!(p.len(), 4);
        assert!(len(sub(unit(sub(p[1], p[0])), [1.0, 0.0, 0.0])) < 1e-9);
        assert!(len(sub(unit(sub(p[2], p[3])), [0.0, 1.0, 0.0])) < 1e-9);
        // a cubic arc's handle: 0.5523 of its radius
        let handle = len(sub(p[1], p[0]));
        assert!((handle - 5.523).abs() < 0.05, "{handle}");
    }

    #[test]
    fn flipped_it_leaves_the_other_way() {
        let a = on_line([0.0; 3], [1.0, 0.0, 0.0]);
        let b = on_line([10.0, 10.0, 0.0], [0.0, 1.0, 0.0]);
        let mut ea = end(a, Meet::Tangent);
        ea.flip = true;
        let p = poles(&ea, &end(b, Meet::Tangent)).unwrap();
        assert!(sub(p[1], p[0])[0] < 0.0, "{p:?}");
    }

    #[test]
    fn each_end_matches_what_it_lies_on_to_its_order() {
        // two curves in space, each read where an end lies
        let edge_a = SpaceShape::BSpline {
            poles: vec![
                [0.0, 0.0, 0.0],
                [10.0, 4.0, 1.0],
                [20.0, 12.0, -2.0],
                [30.0, 14.0, 3.0],
            ],
            weights: vec![],
            knots: vec![0.0, 1.0],
            multiplicities: vec![4, 4],
            degree: 3,
        };
        let edge_b = SpaceShape::Arc {
            start: [60.0, 40.0, 10.0],
            center: [60.0, 30.0, 10.0],
            end: [50.0, 30.0, 10.0],
            normal: [0.0, 0.0, 1.0],
        };
        let (ra, rb) = (
            read_curve(&edge_a, 0.6).unwrap(),
            read_curve(&edge_b, range(&edge_b).unwrap().0 + 0.3).unwrap(),
        );
        for (ma, mb) in [
            (Meet::Flow, Meet::Flow),
            (Meet::Curvature, Meet::Flow),
            (Meet::Tangent, Meet::Curvature),
        ] {
            let (ea, eb) = (end(ra, ma), end(rb, mb));
            let p = poles(&ea, &eb).unwrap();
            for (e, at, other) in [
                (&ea, start_of(&p), &eb),
                (&eb, start_of(&reversed(&p)), &ea),
            ] {
                let c = e.read.curve.unwrap();
                let t = unit(at[1]);
                assert!(len(cross(t, c.tangent)) < 1e-9, "tangent {:?}", e.meet);
                assert!(dot(t, sub(other.read.p, e.read.p)) > 0.0 || e.flip);
                let aa = dot(at[1], at[1]);
                let k = mul(cross(cross(at[1], at[2]), at[1]), 1.0 / (aa * aa));
                if e.meet.order() >= 2 {
                    assert!(
                        len(sub(k, c.bend)) < 1e-9,
                        "bend {:?}: {k:?} {:?}",
                        e.meet,
                        c.bend
                    );
                }
                if e.meet.order() >= 3 {
                    let w = cross(at[1], at[2]);
                    let dk = add(cross(cross(at[1], at[3]), at[1]), cross(w, at[2]));
                    let ab = dot(at[1], at[2]);
                    let rate = mul(
                        sub(
                            mul(dk, 1.0 / (aa * aa)),
                            mul(cross(w, at[1]), 4.0 * ab / (aa * aa * aa)),
                        ),
                        1.0 / aa.sqrt(),
                    );
                    let sign = if dot(c.tangent, t) < 0.0 { -1.0 } else { 1.0 };
                    let want = mul(c.rate, sign);
                    let across = |v: V3| sub(v, mul(t, dot(v, t)));
                    assert!(
                        len(sub(across(rate), across(want))) < 1e-7,
                        "rate {:?}: {rate:?} {want:?}",
                        e.meet
                    );
                }
            }
        }
    }

    #[test]
    fn an_arc_reads_as_a_circle_does() {
        let arc = SpaceShape::Arc {
            start: [10.0, 0.0, 0.0],
            center: [0.0, 0.0, 0.0],
            end: [0.0, 10.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let (lo, hi) = range(&arc).unwrap();
        let r = read_curve(&arc, (lo + hi) / 2.0).unwrap();
        let c = r.curve.unwrap();
        // toward its centre, a tenth long; turning no faster along it
        assert!((len(c.bend) - 0.1).abs() < 1e-9, "{:?}", c.bend);
        assert!(dot(unit(c.bend), unit(mul(r.p, -1.0))) > 1.0 - 1e-9);
        let across = sub(c.rate, mul(c.tangent, dot(c.rate, c.tangent)));
        assert!(len(across) < 1e-9, "{across:?}");
        assert!((fraction(&arc, (lo + hi) / 2.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn two_ends_in_contact_still_make_a_cubic_along_the_chord() {
        let a = Read {
            p: [0.0; 3],
            curve: None,
            face: None,
        };
        let b = Read {
            p: [9.0, 0.0, 0.0],
            ..a
        };
        let p = poles(&end(a, Meet::Contact), &end(b, Meet::Contact)).unwrap();
        assert_eq!(p.len(), 4);
        assert!(
            (p[1][0] - 3.0).abs() < 1e-9 && (p[2][0] - 6.0).abs() < 1e-9,
            "{p:?}"
        );
    }

    #[test]
    fn tangent_to_a_face_it_leaves_in_its_plane() {
        let a = Read {
            p: [0.0; 3],
            curve: None,
            face: Some(([0.0, 0.0, 1.0], None)),
        };
        let b = Read {
            p: [20.0, 0.0, 15.0],
            curve: None,
            face: None,
        };
        let p = poles(&end(a, Meet::Tangent), &end(b, Meet::Contact)).unwrap();
        assert!(p[1][2].abs() < 1e-9, "{p:?}");
        assert!(p[1][0] > 0.0);
        // and a face takes no flow
        assert_eq!(Meet::Curvature.next(true), Meet::Contact);
        assert_eq!(Meet::Curvature.next(false), Meet::Flow);
    }
}
