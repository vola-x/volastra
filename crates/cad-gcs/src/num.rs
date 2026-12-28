//! Numbers the equations are written over: plain `f64` for residuals, and
//! forward-mode dual numbers ([`Dual`]) for their exact gradients. An
//! equation is written once, generic over [`Num`], and gives both; the
//! gradient touches only the parameters the equation reads (its slots), so
//! the Jacobian comes out sparse and exact, with no step size to choose.
//!
//! A dual carries `N` slots, `N` chosen per equation from how many
//! unknowns it can read (`eqs::Equation::bound`): a coincident reads 4, a
//! point on a degree 7 B-spline 27. Slots are handed out as unknowns are
//! first read ([`Slots`]), so an equation whose unknowns depend on where it
//! is evaluated (a point's span on a B-spline) needs no list made first.

use std::ops::{Add, Div, Mul, Neg, Sub};

pub trait Num:
    Copy
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + Neg<Output = Self>
{
    fn constant(v: f64) -> Self;
    fn value(self) -> f64;
    fn sqrt(self) -> Self;
    fn sin(self) -> Self;
    fn cos(self) -> Self;
    fn atan2(self, x: Self) -> Self;
    fn exp(self) -> Self;
    fn abs(self) -> Self {
        if self.value() < 0.0 { -self } else { self }
    }
    fn scale(self, k: f64) -> Self {
        self * Self::constant(k)
    }
    fn square(self) -> Self {
        self * self
    }
}

impl Num for f64 {
    #[inline]
    fn constant(v: f64) -> Self {
        v
    }
    #[inline]
    fn value(self) -> f64 {
        self
    }
    #[inline]
    fn sqrt(self) -> Self {
        f64::sqrt(self)
    }
    #[inline]
    fn sin(self) -> Self {
        f64::sin(self)
    }
    #[inline]
    fn cos(self) -> Self {
        f64::cos(self)
    }
    #[inline]
    fn atan2(self, x: Self) -> Self {
        f64::atan2(self, x)
    }
    #[inline]
    fn exp(self) -> Self {
        f64::exp(self)
    }
    #[inline]
    fn abs(self) -> Self {
        f64::abs(self)
    }
    #[inline]
    fn scale(self, k: f64) -> Self {
        self * k
    }
}

/// A value and its derivatives by up to `N` unknowns (the equation's
/// slots).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dual<const N: usize> {
    pub v: f64,
    pub d: [f64; N],
}

impl<const N: usize> Dual<N> {
    /// Unknown `slot` itself, at `v`.
    #[inline]
    pub fn seed(v: f64, slot: usize) -> Self {
        let mut d = [0.0; N];
        d[slot] = 1.0;
        Dual { v, d }
    }

    /// `f(self)` where `f' = k`.
    #[inline]
    fn chain(self, v: f64, k: f64) -> Self {
        let mut d = self.d;
        for x in &mut d {
            *x *= k;
        }
        Dual { v, d }
    }
}

impl<const N: usize> Add for Dual<N> {
    type Output = Self;
    #[inline]
    fn add(self, o: Self) -> Self {
        let mut d = self.d;
        for (x, y) in d.iter_mut().zip(o.d) {
            *x += y;
        }
        Dual { v: self.v + o.v, d }
    }
}

impl<const N: usize> Sub for Dual<N> {
    type Output = Self;
    #[inline]
    fn sub(self, o: Self) -> Self {
        let mut d = self.d;
        for (x, y) in d.iter_mut().zip(o.d) {
            *x -= y;
        }
        Dual { v: self.v - o.v, d }
    }
}

impl<const N: usize> Mul for Dual<N> {
    type Output = Self;
    #[inline]
    fn mul(self, o: Self) -> Self {
        let mut d = [0.0; N];
        for (i, x) in d.iter_mut().enumerate() {
            *x = self.d[i] * o.v + o.d[i] * self.v;
        }
        Dual { v: self.v * o.v, d }
    }
}

impl<const N: usize> Div for Dual<N> {
    type Output = Self;
    #[inline]
    fn div(self, o: Self) -> Self {
        let inv = 1.0 / o.v;
        let v = self.v * inv;
        let mut d = [0.0; N];
        for (i, x) in d.iter_mut().enumerate() {
            *x = (self.d[i] - v * o.d[i]) * inv;
        }
        Dual { v, d }
    }
}

impl<const N: usize> Neg for Dual<N> {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self {
        self.chain(-self.v, -1.0)
    }
}

impl<const N: usize> Num for Dual<N> {
    #[inline]
    fn constant(v: f64) -> Self {
        Dual { v, d: [0.0; N] }
    }
    #[inline]
    fn value(self) -> f64 {
        self.v
    }
    #[inline]
    fn sqrt(self) -> Self {
        let s = self.v.sqrt();
        // the slope of a length at zero has no direction: none is taken,
        // as a point on itself has no way to move apart
        let k = if s > 1e-300 { 0.5 / s } else { 0.0 };
        self.chain(s, k)
    }
    #[inline]
    fn sin(self) -> Self {
        self.chain(self.v.sin(), self.v.cos())
    }
    #[inline]
    fn cos(self) -> Self {
        self.chain(self.v.cos(), -self.v.sin())
    }
    #[inline]
    fn atan2(self, x: Self) -> Self {
        let (y, xv) = (self.v, x.v);
        let r2 = y * y + xv * xv;
        let v = y.atan2(xv);
        if r2 <= 1e-300 {
            return Dual::constant(v);
        }
        let mut d = [0.0; N];
        for (i, out) in d.iter_mut().enumerate() {
            *out = (xv * self.d[i] - y * x.d[i]) / r2;
        }
        Dual { v, d }
    }
    #[inline]
    fn exp(self) -> Self {
        let e = self.v.exp();
        self.chain(e, e)
    }
    #[inline]
    fn scale(self, k: f64) -> Self {
        self.chain(self.v * k, k)
    }
}

/// The slots one evaluation hands out: unknown `u` gets the next free slot
/// the first time it is read. Slots `[from, from + N)` are seeded and the
/// others read as constants, so an equation reading more unknowns than
/// its dual has slots is evaluated once per window (`eqs::gradient`).
#[derive(Clone, Debug, Default)]
pub struct Slots {
    /// Unknown index by slot.
    pub unknowns: Vec<usize>,
}

impl Slots {
    pub fn clear(&mut self) {
        self.unknowns.clear();
    }

    /// The slot of unknown `u`, handed out if new.
    #[inline]
    pub fn slot(&mut self, u: usize) -> usize {
        if let Some(s) = self.unknowns.iter().position(|&x| x == u) {
            return s;
        }
        self.unknowns.push(u);
        self.unknowns.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gradient a dual gives is the slope central differences find.
    #[test]
    fn duals_agree_with_finite_differences() {
        fn f<T: Num>(x: T, y: T) -> T {
            (x * x + y.sin() * x).sqrt() / (y.cos() + T::constant(2.0)) - x.atan2(y)
                + (x.scale(0.1)).exp()
        }
        let (x, y) = (1.3, 0.4);
        let d = f(Dual::<4>::seed(x, 0), Dual::<4>::seed(y, 1));
        let h = 1e-6;
        let dx = (f(x + h, y) - f(x - h, y)) / (2.0 * h);
        let dy = (f(x, y + h) - f(x, y - h)) / (2.0 * h);
        assert!((d.v - f(x, y)).abs() < 1e-15);
        assert!((d.d[0] - dx).abs() < 1e-8, "{} {}", d.d[0], dx);
        assert!((d.d[1] - dy).abs() < 1e-8, "{} {}", d.d[1], dy);
        assert_eq!(d.d[2], 0.0);
    }

    #[test]
    fn slots_are_handed_out_once() {
        let mut s = Slots::default();
        assert_eq!(s.slot(7), 0);
        assert_eq!(s.slot(3), 1);
        assert_eq!(s.slot(7), 0);
        assert_eq!(s.unknowns, vec![7, 3]);
    }
}
