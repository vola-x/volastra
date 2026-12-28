//! A sketch's curves as the solver holds them: each curve's parameters in
//! the arena (`Curves::values`), the points equations refer to, and the
//! curve maths planegcs's equations need, ported from FreeCAD's
//! `planegcs/Geo.cpp` (values, normals, B-spline evaluation).
//!
//! The parameters, per curve, from its first (`Curve::at`):
//!
//! | curve | parameters |
//! |---|---|
//! | point | x, y |
//! | line | x1, y1, x2, y2 |
//! | circle | cx, cy, r |
//! | arc | cx, cy, r, a0, a1 (its ends are derived, not parameters) |
//! | ellipse | cx, cy, f1x, f1y, b (planegcs's: the centre, a focus, the minor radius) |
//! | elliptical arc | cx, cy, f1x, f1y, b, a0, a1 |
//! | B-spline | its poles' x and y, then one s per weight (the weight is e^s) |
//!
//! An arc's ends are where its angles put them (planegcs keeps them as
//! parameters held by "arc rules"; the same freedoms, four parameters and
//! four equations fewer). A B-spline's knots are native values, never
//! parameters (FreeCAD allocated them every solve and never freed them); its weights are `e^s`, so a weight is never zero or
//! negative, whatever the solver tries on its way.

use crate::num::Num;

pub(crate) type P<T> = [T; 2];

/// What a parameter is read through: plain values (residuals) or seeded
/// duals (gradients).
pub(crate) trait Read<T: Num> {
    fn get(&mut self, p: usize) -> T;
}

/// Plain values.
pub(crate) struct Plain<'a>(pub &'a [f64]);

impl Read<f64> for Plain<'_> {
    #[inline]
    fn get(&mut self, p: usize) -> f64 {
        self.0[p]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spline {
    pub poles: usize,
    pub degree: usize,
    pub periodic: bool,
    pub knots: Vec<f64>,
    pub mults: Vec<usize>,
    /// The knots repeated by their multiplicities, padded for a periodic
    /// curve as OCC and planegcs pad them (`BSpline::setupFlattenedKnots`).
    pub flat: Vec<f64>,
}

impl Spline {
    pub fn new(
        poles: usize,
        degree: usize,
        periodic: bool,
        knots: Vec<f64>,
        mults: Vec<usize>,
    ) -> Spline {
        let mut flat = vec![];
        for (k, m) in knots.iter().zip(&mults) {
            flat.extend(std::iter::repeat_n(*k, *m));
        }
        if periodic && !knots.is_empty() {
            let period = knots[knots.len() - 1] - knots[0];
            let c = (degree + 1).saturating_sub(mults[0]);
            let last = *mults.last().unwrap_or(&0);
            let n = flat.len();
            let front: Vec<f64> = flat[n.saturating_sub(last + c)..n.saturating_sub(last)].to_vec();
            let back: Vec<f64> = flat[mults[0]..(mults[0] + c).min(n)].to_vec();
            let mut padded: Vec<f64> = front.iter().map(|k| k - period).collect();
            padded.extend(&flat);
            padded.extend(back.iter().map(|k| k + period));
            flat = padded;
        }
        Spline {
            poles,
            degree,
            periodic,
            knots,
            mults,
            flat,
        }
    }

    /// Whether it starts on its first pole (its first knot of full
    /// multiplicity), as planegcs asks (`mult[0] > degree`).
    pub fn clamped_start(&self) -> bool {
        !self.periodic && self.mults.first().is_some_and(|m| *m > self.degree)
    }

    pub fn clamped_end(&self) -> bool {
        !self.periodic && self.mults.last().is_some_and(|m| *m > self.degree)
    }

    /// The first pole of the span `u` lies in (planegcs's `startpole`).
    pub fn start_pole(&self, u: f64) -> usize {
        let mut s = 0;
        for j in 1..self.mults.len() {
            if self.knots[j] > u {
                break;
            }
            s += self.mults[j];
        }
        if !self.periodic && s + self.degree >= self.poles {
            s = self.poles.saturating_sub(self.degree + 1);
        }
        s
    }

    pub fn domain(&self) -> (f64, f64) {
        (self.knots[0], self.knots[self.knots.len() - 1])
    }
}

/// de Boor's algorithm on the `p + 1` values `d` of span `k`
/// (planegcs `BSpline::splineValue`).
pub(crate) fn spline_value<T: Num>(x: f64, k: usize, p: usize, d: &mut [T], flat: &[f64]) -> T {
    for r in 1..=p {
        for j in (r..=p).rev() {
            let alpha = (x - flat[j + k - p]) / (flat[j + 1 + k - r] - flat[j + k - p]);
            d[j] = d[j - 1].scale(1.0 - alpha) + d[j].scale(alpha);
        }
    }
    if p < d.len() { d[p] } else { T::constant(0.0) }
}

/// `spline_value` where the parameter itself is a number with a slope (a
/// point's parameter on the curve, an unknown).
pub(crate) fn spline_value_at<T: Num>(x: T, k: usize, p: usize, d: &mut [T], flat: &[f64]) -> T {
    for r in 1..=p {
        for j in (r..=p).rev() {
            let lo = flat[j + k - p];
            let alpha = (x - T::constant(lo)).scale(1.0 / (flat[j + 1 + k - r] - lo));
            d[j] = d[j - 1] * (T::constant(1.0) - alpha) + d[j] * alpha;
        }
    }
    if p < d.len() { d[p] } else { T::constant(0.0) }
}

/// Pole `i`'s factor in the curve at `x` (the polynomial curve's basis
/// function; planegcs `BSpline::getLinCombFactor`).
pub(crate) fn lin_comb_factor(s: &Spline, x: f64, k: usize, i: usize, p: usize) -> f64 {
    let idx = i as isize + p as isize - k as isize;
    if idx < 0 || idx > p as isize {
        return 0.0;
    }
    let mut d = vec![0.0; p + 1];
    d[idx as usize] = 1.0;
    for r in 1..=p {
        for j in (r..=p).rev() {
            let alpha = (x - s.flat[j + k - p]) / (s.flat[j + 1 + k - r] - s.flat[j + k - p]);
            d[j] = (1.0 - alpha) * d[j - 1] + alpha * d[j];
        }
    }
    d[p]
}

/// What a curve is, for the solver.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Kind {
    Point,
    Line,
    Circle,
    Arc,
    Ellipse,
    EllipticalArc,
    BSpline(Box<Spline>),
}

impl Kind {
    pub fn is_round(&self) -> bool {
        matches!(self, Kind::Circle | Kind::Arc)
    }

    pub fn is_elliptic(&self) -> bool {
        matches!(self, Kind::Ellipse | Kind::EllipticalArc)
    }
}

/// One curve: its kind, its first parameter, and whether it is held
/// (an external, or geometry only a Fix holds).
#[derive(Clone, Debug)]
pub(crate) struct Curve {
    pub kind: Kind,
    pub at: usize,
    pub len: usize,
}

/// A point an equation refers to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Point {
    /// Two parameters: x at `at`, y at `at + 1`.
    Params(usize),
    /// A fixed place (the origin, an axis's end).
    Fixed([f64; 2]),
    /// A line's middle (curve index).
    LineMid(usize),
    /// An arc's start or end (curve index, `true` for the end).
    ArcEnd(usize, bool),
    /// An elliptical arc's start or end.
    EllipseEnd(usize, bool),
    /// A B-spline's start or end where it is not its pole.
    SplineEnd(usize, bool),
}

/// A curve an equation refers to: one of the sketch's, or an axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CurveRef {
    Curve(usize),
    /// The horizontal axis (false) or the vertical one (true): a line
    /// through the origin, from it to (1, 0) or (0, 1).
    Axis(bool),
}

/// A parameter that is no unknown but follows others: one of a sketch
/// entity's, `k` from its base point's x or y (`from`),
/// `k` times its scale where that is free. So a template of hundreds of
/// curves is two unknowns, three where its scale is free, and a relation to
/// any of its points or curves reads those.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Carried {
    pub from: Option<usize>,
    pub k: f64,
    pub scale: Option<usize>,
}

impl Carried {
    /// Its value, read from what it follows.
    #[inline]
    pub fn read<T: Num>(&self, r: &mut impl Read<T>) -> T {
        let off = match self.scale {
            Some(s) => r.get(s).scale(self.k),
            None => T::constant(self.k),
        };
        match self.from {
            Some(b) => r.get(b) + off,
            None => off,
        }
    }

    /// What it follows.
    pub fn of(self) -> impl Iterator<Item = usize> {
        [self.from, self.scale].into_iter().flatten()
    }
}

/// The curves of a sketch and every parameter's value.
#[derive(Clone, Debug, Default)]
pub(crate) struct Curves {
    pub curves: Vec<Curve>,
    pub values: Vec<f64>,
    /// Per parameter, what it follows where it does ([`Carried`]); as long
    /// as the curves' parameters once the sketch has an entity, else empty.
    pub carried: Vec<Option<Carried>>,
    /// A sketch in space's B-splines (`crate::space`), its rows reading them.
    pub splines: Vec<crate::space::Spline3>,
}

pub(crate) fn sub<T: Num>(a: P<T>, b: P<T>) -> P<T> {
    [a[0] - b[0], a[1] - b[1]]
}

pub(crate) fn add<T: Num>(a: P<T>, b: P<T>) -> P<T> {
    [a[0] + b[0], a[1] + b[1]]
}

pub(crate) fn mul<T: Num>(a: P<T>, k: T) -> P<T> {
    [a[0] * k, a[1] * k]
}

pub(crate) fn dot<T: Num>(a: P<T>, b: P<T>) -> T {
    a[0] * b[0] + a[1] * b[1]
}

pub(crate) fn cross<T: Num>(a: P<T>, b: P<T>) -> T {
    a[0] * b[1] - a[1] * b[0]
}

/// `|a|`. At no length its slope has no direction, so one is taken (x):
/// two points on one place, or a line of no length, given a distance then
/// move apart along it, where a slope of nothing would leave them stuck and
/// the distance read as conflicting (planegcs's
/// `DeriVector2::length` divides by the length there).
pub(crate) fn length<T: Num>(a: P<T>) -> T {
    let squared = dot(a, a);
    if squared.value() > 0.0 {
        squared.sqrt()
    } else {
        a[0]
    }
}

pub(crate) fn rot90ccw<T: Num>(a: P<T>) -> P<T> {
    [-a[1], a[0]]
}

/// planegcs `DeriVector2::getNormalized`: a zero vector stays zero.
pub(crate) fn normalized<T: Num>(a: P<T>) -> P<T> {
    let l = length(a);
    if l.value() == 0.0 {
        return a;
    }
    [a[0] / l, a[1] / l]
}

pub(crate) fn konst<T: Num>(p: [f64; 2]) -> P<T> {
    [T::constant(p[0]), T::constant(p[1])]
}

impl Curves {
    /// What parameter `p` follows, where it does.
    #[inline]
    pub fn carried(&self, p: usize) -> Option<Carried> {
        self.carried.get(p).copied().flatten()
    }

    /// Every parameter that follows others put where they are now: after any
    /// of those is written, so `values` can be read as it is.
    pub fn carry(&mut self) {
        for p in 0..self.carried.len() {
            if let Some(c) = self.carried[p] {
                self.values[p] = c.read(&mut Plain(&self.values));
            }
        }
    }

    /// `read` with each parameter that follows others in their place.
    pub fn followed(&self, read: &mut Vec<usize>) {
        if self.carried.is_empty() {
            return;
        }
        let of: Vec<usize> = read
            .iter()
            .filter_map(|&p| self.carried(p))
            .flat_map(Carried::of)
            .collect();
        read.extend(of);
    }

    pub fn kind(&self, c: usize) -> &Kind {
        &self.curves[c].kind
    }

    pub fn at(&self, c: usize) -> usize {
        self.curves[c].at
    }

    fn pair<T: Num>(&self, r: &mut impl Read<T>, at: usize) -> P<T> {
        [r.get(at), r.get(at + 1)]
    }

    /// A point's place.
    pub fn point<T: Num>(&self, p: Point, r: &mut impl Read<T>) -> P<T> {
        match p {
            Point::Params(at) => self.pair(r, at),
            Point::Fixed(v) => konst(v),
            Point::LineMid(c) => {
                let at = self.at(c);
                let a = self.pair(r, at);
                let b = self.pair(r, at + 2);
                [(a[0] + b[0]).scale(0.5), (a[1] + b[1]).scale(0.5)]
            }
            Point::ArcEnd(c, end) => {
                let at = self.at(c);
                let (cx, cy, rad) = (r.get(at), r.get(at + 1), r.get(at + 2));
                let a = r.get(at + if end { 4 } else { 3 });
                [cx + rad * a.cos(), cy + rad * a.sin()]
            }
            Point::EllipseEnd(c, end) => {
                let at = self.at(c);
                let u = r.get(at + if end { 6 } else { 5 });
                self.ellipse_value(c, u, r)
            }
            Point::SplineEnd(c, end) => {
                let Kind::BSpline(s) = self.kind(c) else {
                    return konst([0.0, 0.0]);
                };
                let (a, b) = s.domain();
                self.spline_point(c, if end { b } else { a }, r)
            }
        }
    }

    /// A line (or an axis) as its two ends.
    pub fn line<T: Num>(&self, c: CurveRef, r: &mut impl Read<T>) -> (P<T>, P<T>) {
        match c {
            CurveRef::Axis(v) => (
                konst([0.0, 0.0]),
                konst(if v { [0.0, 1.0] } else { [1.0, 0.0] }),
            ),
            CurveRef::Curve(c) => {
                let at = self.at(c);
                (self.pair(r, at), self.pair(r, at + 2))
            }
        }
    }

    /// A circle's or an arc's centre and radius.
    pub fn circle<T: Num>(&self, c: usize, r: &mut impl Read<T>) -> (P<T>, T) {
        let at = self.at(c);
        (self.pair(r, at), r.get(at + 2))
    }

    /// An ellipse's (or elliptical arc's) centre, first focus and minor
    /// radius.
    pub fn ellipse<T: Num>(&self, c: usize, r: &mut impl Read<T>) -> (P<T>, P<T>, T) {
        let at = self.at(c);
        (self.pair(r, at), self.pair(r, at + 2), r.get(at + 4))
    }

    /// The major radius from the centre, a focus and the minor radius
    /// (planegcs `Ellipse::getRadMaj`).
    pub fn major<T: Num>(c: P<T>, f1: P<T>, b: T) -> T {
        let cf = length(sub(f1, c));
        (b * b + cf * cf).sqrt()
    }

    /// The point of an ellipse at parameter `u` (planegcs `Ellipse::Value`).
    pub fn ellipse_value<T: Num>(&self, c: usize, u: T, r: &mut impl Read<T>) -> P<T> {
        let (cv, f1, b) = self.ellipse(c, r);
        let emaj = normalized(sub(f1, cv));
        let emin = rot90ccw(emaj);
        let a = Self::major(cv, f1, b);
        let av = mul(emaj, a);
        let bv = mul(emin, b);
        add(add(mul(av, u.cos()), mul(bv, u.sin())), cv)
    }

    /// The tangent of an ellipse at parameter `u` (the derivative of
    /// `ellipse_value`): its way there, counter-clockwise.
    pub fn ellipse_tangent<T: Num>(&self, c: usize, u: T, r: &mut impl Read<T>) -> P<T> {
        let (cv, f1, b) = self.ellipse(c, r);
        let emaj = normalized(sub(f1, cv));
        let emin = rot90ccw(emaj);
        let a = Self::major(cv, f1, b);
        add(mul(emaj, -(a * u.sin())), mul(emin, b * u.cos()))
    }

    /// A B-spline's pole `i` and its weight (`e^s`), wrapping round a
    /// periodic curve's.
    pub fn pole<T: Num>(&self, c: usize, i: usize, r: &mut impl Read<T>) -> (P<T>, T) {
        let Kind::BSpline(s) = self.kind(c) else {
            return (konst([0.0, 0.0]), T::constant(1.0));
        };
        let i = i % s.poles;
        let at = self.at(c);
        (self.pair(r, at + 2 * i), r.get(at + 2 * s.poles + i).exp())
    }

    /// The point of a B-spline at a fixed parameter.
    pub fn spline_point<T: Num>(&self, c: usize, u: f64, r: &mut impl Read<T>) -> P<T> {
        let Kind::BSpline(s) = self.kind(c) else {
            return konst([0.0, 0.0]);
        };
        let (xw, yw, w) = self.homogeneous(c, s, u, r);
        [xw / w, yw / w]
    }

    /// The curve at `u` in homogeneous coordinates (x w, y w, w).
    fn homogeneous<T: Num>(&self, c: usize, s: &Spline, u: f64, r: &mut impl Read<T>) -> (T, T, T) {
        let start = s.start_pole(u);
        let n = s.degree + 1;
        let mut dx = Vec::with_capacity(n);
        let mut dy = Vec::with_capacity(n);
        let mut dw = Vec::with_capacity(n);
        for i in 0..n {
            let (p, w) = self.pole(c, start + i, r);
            dx.push(p[0] * w);
            dy.push(p[1] * w);
            dw.push(w);
        }
        let k = start + s.degree;
        let x = spline_value(u, k, s.degree, &mut dx, &s.flat);
        let y = spline_value(u, k, s.degree, &mut dy, &s.flat);
        let w = spline_value(u, k, s.degree, &mut dw, &s.flat);
        (x, y, w)
    }

    /// A B-spline's point at parameter `u`, `u` a number with a slope, in
    /// homogeneous coordinates: (x w, y w) and w.
    pub fn spline_homogeneous_at<T: Num>(&self, c: usize, u: T, r: &mut impl Read<T>) -> (P<T>, T) {
        let Kind::BSpline(s) = self.kind(c) else {
            return (konst([0.0, 0.0]), T::constant(1.0));
        };
        let start = s.start_pole(u.value());
        let n = s.degree + 1;
        let mut dx = Vec::with_capacity(n);
        let mut dy = Vec::with_capacity(n);
        let mut dw = Vec::with_capacity(n);
        for i in 0..n {
            let (p, w) = self.pole(c, start + i, r);
            dx.push(p[0] * w);
            dy.push(p[1] * w);
            dw.push(w);
        }
        let k = start + s.degree;
        let x = spline_value_at(u, k, s.degree, &mut dx, &s.flat);
        let y = spline_value_at(u, k, s.degree, &mut dy, &s.flat);
        let w = spline_value_at(u, k, s.degree, &mut dw, &s.flat);
        ([x, y], w)
    }

    /// The tangent (not unit) of a B-spline at parameter `u`, `u` a number
    /// with a slope: planegcs `BSpline::CalculateNormal(param)` before its
    /// turn, `w x' - w' x` (the homogeneous form's, a positive multiple of
    /// the true one).
    pub fn spline_tangent_at<T: Num>(&self, c: usize, u: T, r: &mut impl Read<T>) -> P<T> {
        let Kind::BSpline(s) = self.kind(c) else {
            return konst([0.0, 0.0]);
        };
        let p = s.degree;
        let start = s.start_pole(u.value());
        let n = p + 1;
        let k = start + p;
        let mut hx = Vec::with_capacity(n);
        let mut hy = Vec::with_capacity(n);
        let mut hw = Vec::with_capacity(n);
        for i in 0..n {
            let (q, w) = self.pole(c, start + i, r);
            hx.push(q[0] * w);
            hy.push(q[1] * w);
            hw.push(w);
        }
        let value = |d: &[T], u: T| {
            let mut d = d.to_vec();
            spline_value_at(u, k, p, &mut d, &s.flat)
        };
        let slope = |d: &[T], u: T| {
            if p == 0 {
                return T::constant(0.0);
            }
            let mut e: Vec<T> = (1..n)
                .map(|i| (d[i] - d[i - 1]).scale(1.0 / (s.flat[start + i + p] - s.flat[start + i])))
                .collect();
            spline_value_at(u, k, p - 1, &mut e, &s.flat).scale(p as f64)
        };
        let (x, y, w) = (value(&hx, u), value(&hy, u), value(&hw, u));
        let (dx, dy, dw) = (slope(&hx, u), slope(&hy, u), slope(&hw, u));
        [w * dx - dw * x, w * dy - dw * y]
    }

    /// The normal planegcs gives a curve at one of its points, pointing to
    /// the left of the way it runs (into a circle or an ellipse); `end`
    /// says which end of a B-spline the point is (`Curve::CalculateNormal`).
    pub fn normal<T: Num>(
        &self,
        c: CurveRef,
        p: P<T>,
        spline_end: Option<bool>,
        r: &mut impl Read<T>,
    ) -> P<T> {
        let c = match c {
            CurveRef::Axis(_) => {
                let (a, b) = self.line(c, r);
                return rot90ccw(sub(b, a));
            }
            CurveRef::Curve(c) => c,
        };
        match self.kind(c) {
            Kind::Point => konst([0.0, 0.0]),
            Kind::Line => {
                let (a, b) = self.line(CurveRef::Curve(c), r);
                rot90ccw(sub(b, a))
            }
            Kind::Circle | Kind::Arc => {
                let (cv, _) = self.circle(c, r);
                sub(cv, p)
            }
            Kind::Ellipse | Kind::EllipticalArc => {
                let (cv, f1, _) = self.ellipse(c, r);
                let f2 = sub(mul(cv, T::constant(2.0)), f1);
                add(normalized(sub(f1, p)), normalized(sub(f2, p)))
            }
            Kind::BSpline(s) => {
                // at an end only, through its first or last leg (the curve
                // runs along it there where the end is its pole)
                let (Some(end), true) = (spline_end, s.poles >= 2) else {
                    return konst([0.0, 0.0]);
                };
                let clamped = if end {
                    s.clamped_end()
                } else {
                    s.clamped_start()
                };
                if !clamped || !(s.clamped_start() && s.clamped_end()) {
                    return konst([0.0, 0.0]);
                }
                let (a, b) = if end {
                    (s.poles - 2, s.poles - 1)
                } else {
                    (0, 1)
                };
                let (pa, _) = self.pole(c, a, r);
                let (pb, _) = self.pole(c, b, r);
                rot90ccw(sub(pb, pa))
            }
        }
    }
}

/// The parameter of the point of a B-spline nearest `p` (OCC's
/// `closestParameter`, which planegcs starts a point's parameter at):
/// samples, then Newton on the squared distance.
pub(crate) fn spline_closest(curves: &Curves, c: usize, p: [f64; 2]) -> f64 {
    let Kind::BSpline(s) = curves.kind(c) else {
        return 0.0;
    };
    let (a, b) = s.domain();
    let mut r = Plain(&curves.values);
    let mut best = (f64::INFINITY, a);
    let samples = 16 * s.poles.max(2);
    for i in 0..=samples {
        let u = a + (b - a) * i as f64 / samples as f64;
        let q = curves.spline_point(c, u, &mut r);
        let d = (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2);
        if d < best.0 {
            best = (d, u);
        }
    }
    let mut u = best.1;
    let h = (b - a) * 1e-7;
    // the slopes from the polynomial on either side, its end's continued
    // past an end (clamped there, Newton could not leave an end it starts
    // on); only the parameter taken is held to the curve
    let f = |u: f64, r: &mut Plain| {
        let q = curves.spline_point(c, u, r);
        (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)
    };
    for _ in 0..30 {
        let (fm, f0, fp) = (f(u - h, &mut r), f(u, &mut r), f(u + h, &mut r));
        let d1 = (fp - fm) / (2.0 * h);
        let d2 = (fp - 2.0 * f0 + fm) / (h * h);
        if d2 <= 0.0 || !d2.is_finite() {
            break;
        }
        let next = (u - d1 / d2).clamp(a, b);
        if (next - u).abs() < 1e-14 * (b - a).max(1.0) {
            u = next;
            break;
        }
        u = next;
    }
    u
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spline(poles: &[[f64; 2]], weights: &[f64], degree: usize) -> Curves {
        let n = poles.len();
        let spans = n - degree;
        let knots: Vec<f64> = (0..=spans).map(|i| i as f64 / spans as f64).collect();
        let mut mults = vec![1; knots.len()];
        mults[0] = degree + 1;
        *mults.last_mut().unwrap() = degree + 1;
        let mut values = vec![];
        for p in poles {
            values.extend(p);
        }
        values.extend(weights.iter().map(|w| w.ln()));
        Curves {
            splines: vec![],
            curves: vec![Curve {
                kind: Kind::BSpline(Box::new(Spline::new(n, degree, false, knots, mults))),
                at: 0,
                len: values.len(),
            }],
            values,
            carried: vec![],
        }
    }

    /// A quarter circle as a rational quadratic: every point of it at
    /// radius 1, its ends on its end poles.
    #[test]
    fn a_rational_quadratic_is_a_circular_arc() {
        let h = std::f64::consts::FRAC_1_SQRT_2;
        let c = spline(&[[1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], &[1.0, h, 1.0], 2);
        let mut r = Plain(&c.values);
        for i in 0..=10 {
            let p = c.spline_point(0, i as f64 / 10.0, &mut r);
            assert!(
                ((p[0] * p[0] + p[1] * p[1]).sqrt() - 1.0).abs() < 1e-12,
                "{p:?}"
            );
        }
        assert_eq!(c.spline_point(0, 0.0, &mut r), [1.0, 0.0]);
        let end = c.spline_point(0, 1.0, &mut r);
        assert!((end[0]).abs() < 1e-15 && (end[1] - 1.0).abs() < 1e-15);
        // the tangent at the start points up, along the first leg
        let t = c.spline_tangent_at(0, 0.0, &mut r);
        assert!(t[0].abs() < 1e-12 && t[1] > 0.0, "{t:?}");
        let u = spline_closest(&c, 0, [h * 2.0, h * 2.0]);
        assert!((u - 0.5).abs() < 1e-9, "{u}");
    }

    /// The factors of a point on the curve sum to one, and weigh its poles
    /// as the curve does.
    #[test]
    fn lin_comb_factors_partition_unity() {
        let c = spline(
            &[[0.0, 0.0], [1.0, 2.0], [3.0, 2.0], [4.0, 0.0], [6.0, 1.0]],
            &[1.0; 5],
            3,
        );
        let Kind::BSpline(s) = c.kind(0) else {
            unreachable!()
        };
        for x in [0.0, 0.2, 0.5, 0.7, 1.0] {
            let start = s.start_pole(x);
            let k = start + s.degree;
            let f: Vec<f64> = (0..=s.degree)
                .map(|i| lin_comb_factor(s, x, k, start + i, s.degree))
                .collect();
            assert!((f.iter().sum::<f64>() - 1.0).abs() < 1e-12, "{x}: {f:?}");
            let mut r = Plain(&c.values);
            let p = c.spline_point(0, x, &mut r);
            let q: f64 = (0..=s.degree)
                .map(|i| f[i] * c.values[2 * (start + i)])
                .sum();
            assert!((p[0] - q).abs() < 1e-12, "{x}: {p:?} {q}");
        }
    }

    #[test]
    fn periodic_knots_are_padded_as_occ_pads_them() {
        // a periodic cubic of 4 poles: knots 0..4, each once
        let s = Spline::new(4, 3, true, vec![0.0, 1.0, 2.0, 3.0, 4.0], vec![1; 5]);
        assert_eq!(s.flat.first(), Some(&-3.0));
        assert_eq!(s.flat.last(), Some(&7.0));
        assert_eq!(s.flat.len(), 5 + 2 * 3);
    }
}
