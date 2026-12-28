"""The flight modes, from the stability derivatives, the same way for
every engine.

Responsibilities:

- ``longitudinal`` and ``lateral``: the small-disturbance equations of
  level flight as 4 x 4 state matrices (states u, w, q, theta and v, p,
  r, phi), dimensional, in stability axes, from non-dimensional
  derivatives (``model.Derivatives``), the mass and inertia, the
  reference and the trimmed point. The textbook form (Etkin and Reid,
  *Dynamics of Flight*; Nelson, *Flight Stability and Automatic Control*,
  chapters 4 and 5): thrust balancing drag and not changing with speed,
  no compressibility, the speed derivatives carrying the 2 CL and 2 CD
  terms of the dynamic pressure.
- ``eigenvalues``: of a small real matrix (characteristic polynomial,
  then its roots, polished), standard library only.
- ``name_modes`` / ``flight_modes``: the roots named as the user reads
  them: short period and phugoid (the faster and the slower pair of the
  longitudinal four), roll (the fast real lateral root), spiral (the
  slow one) and Dutch roll (the oscillating pair).

Why here and not the engine's: flow5's own mode frequencies are
reported unreliable (flow5ctl's notes on 7.57) and its phugoid is
undamped when its speed derivatives leave the drag out; computing them
here from its derivatives and the polar's drag gives every engine the
same modes, and the engine's eigenvalues stay beside them as a check.
"""

from __future__ import annotations

import cmath
import math
from typing import List, Optional, Sequence, Tuple

from .model import G, Air, Derivatives, MassProperties, Mode, Reference, Trim

Matrix = List[List[float]]


# -------------------------------------------------------------- eigenvalues


def _matmul(a: Matrix, b: Matrix) -> Matrix:
    n = len(a)
    return [[sum(a[i][k] * b[k][j] for k in range(n)) for j in range(n)] for i in range(n)]


def characteristic(a: Matrix) -> List[float]:
    """The characteristic polynomial's coefficients, highest power first
    (monic), by Faddeev-LeVerrier: exact enough for 4 x 4."""
    n = len(a)
    coeffs = [1.0]
    m = [[0.0] * n for _ in range(n)]
    c = 1.0
    for k in range(1, n + 1):
        # M_k = A M_{k-1} + c_{k-1} I
        am = _matmul(a, m)
        m = [[am[i][j] + (c if i == j else 0.0) for j in range(n)] for i in range(n)]
        am = _matmul(a, m)
        c = -sum(am[i][i] for i in range(n)) / k
        coeffs.append(c)
    return coeffs


def _poly(coeffs: Sequence[float], z: complex) -> complex:
    v = 0j
    for c in coeffs:
        v = v * z + c
    return v


def _dpoly(coeffs: Sequence[float], z: complex) -> complex:
    n = len(coeffs) - 1
    v = 0j
    for i, c in enumerate(coeffs[:-1]):
        v = v * z + c * (n - i)
    return v


def roots(coeffs: Sequence[float]) -> List[complex]:
    """The roots of a monic polynomial (Durand-Kerner, then Newton on
    each to polish the small ones next to big ones)."""
    n = len(coeffs) - 1
    if n < 1:
        return []
    scale = 1.0 + max(abs(c) for c in coeffs[1:])
    z = [scale * cmath.exp(2j * math.pi * (k + 0.25) / n) * (0.4 + 0.1 * k / n) for k in range(n)]
    for _ in range(500):
        moved = 0.0
        for i in range(n):
            den = 1.0 + 0j
            for j in range(n):
                if i != j:
                    den *= z[i] - z[j]
            if den == 0:
                den = 1e-12
            step = _poly(coeffs, z[i]) / den
            z[i] -= step
            moved = max(moved, abs(step) / (1.0 + abs(z[i])))
        if moved < 1e-15:
            break
    out = []
    for r in z:
        for _ in range(20):
            d = _dpoly(coeffs, r)
            if d == 0:
                break
            step = _poly(coeffs, r) / d
            r -= step
            if abs(step) < 1e-15 * (1.0 + abs(r)):
                break
        # a root whose imaginary part is noise is real
        if abs(r.imag) < 1e-9 * (1.0 + abs(r.real)):
            r = complex(r.real, 0.0)
        out.append(r)
    return sorted(out, key=lambda v: (v.real, v.imag))


def eigenvalues(a: Matrix) -> List[complex]:
    return roots(characteristic(a))


def _solve_complex(m: List[List[complex]], b: Sequence[complex]) -> Optional[List[complex]]:
    """m x = b by Gaussian elimination with partial pivoting; None when
    a pivot vanishes."""
    n = len(m)
    a = [list(row) + [b[i]] for i, row in enumerate(m)]
    for k in range(n):
        p = max(range(k, n), key=lambda i: abs(a[i][k]))
        if abs(a[p][k]) == 0.0:
            return None
        a[k], a[p] = a[p], a[k]
        for i in range(k + 1, n):
            f = a[i][k] / a[k][k]
            if f != 0:
                for j in range(k, n + 1):
                    a[i][j] -= f * a[k][j]
    x = [0j] * n
    for i in range(n - 1, -1, -1):
        x[i] = (a[i][n] - sum(a[i][j] * x[j] for j in range(i + 1, n))) / a[i][i]
    return x


def eigenvector(a: Matrix, root: complex) -> List[complex]:
    """A right eigenvector of ``a`` for its eigenvalue ``root`` (A v =
    root v): the mode's shape, how its states move together, as
    Re(c v e^(root t)) for any complex c. By inverse iteration (solving
    (A - root I) x = v a few times, the shift nudged off the root so
    the matrix is not singular), scaled to unit length with its largest
    component real and positive. Added for the modes played in the view
    (``motion``)."""
    n = len(a)
    nudge = 1e-9 * (1.0 + abs(root))
    v: List[complex] = [complex(1.0, 0.1 * k) for k in range(n)]
    for attempt in range(6):
        shift = root + complex(nudge, nudge) * (10.0 ** attempt)
        m = [[complex(a[i][j]) - (shift if i == j else 0.0) for j in range(n)] for i in range(n)]
        ok = True
        for _ in range(4):
            x = _solve_complex(m, v)
            if x is None:
                ok = False
                break
            norm = math.sqrt(sum(abs(z) ** 2 for z in x))
            if norm == 0.0 or not math.isfinite(norm):
                ok = False
                break
            v = [z / norm for z in x]
        if ok:
            break
    big = max(v, key=abs)
    turn = abs(big) / big if big != 0 else 1.0
    return [z * turn for z in v]


# ---------------------------------------------------------------- equations


def stability_inertia(mass: MassProperties, alpha: float) -> Tuple[float, float, float, float]:
    """Ixx, Iyy, Izz, Ixz in stability axes at angle of attack ``alpha``
    (degrees): the body's turned by alpha about y. Aircraft axes and the
    usual body axes (x forward, z down) share Ixz (both x and z flip)."""
    ixx, iyy, izz, ixz = mass.inertia
    a = math.radians(alpha)
    c2, s2, sin2, cos2 = math.cos(a) ** 2, math.sin(a) ** 2, math.sin(2 * a), math.cos(2 * a)
    return (
        ixx * c2 + izz * s2 - ixz * sin2,
        iyy,
        ixx * s2 + izz * c2 + ixz * sin2,
        0.5 * (ixx - izz) * sin2 + ixz * cos2,
    )


def longitudinal(d: Derivatives, mass: MassProperties, ref: Reference, air: Air, trim: Trim) -> Matrix:
    """States (u, w, q, theta): speed along and normal to the flight path
    (m/s), pitch rate (rad/s), pitch angle (rad)."""
    u0 = trim.speed
    q = 0.5 * air.density * u0 * u0
    s, c, m = ref.area, ref.chord, mass.mass
    iy = stability_inertia(mass, trim.alpha)[1]
    cl0, cd0 = trim.CL, trim.CD
    k = q * s / (m * u0)
    xu = -(2.0 * cd0 + d["CD_u"]) * k
    xw = -(d["CD_a"] - cl0) * k
    zu = -(2.0 * cl0 + d["CL_u"]) * k
    zw = -(d["CL_a"] + cd0) * k
    zq = -d["CL_q"] * c / (2.0 * u0) * q * s / m
    zwd = -d["CL_adot"] * c / (2.0 * u0) * k
    mu = d["Cm_u"] * q * s * c / (u0 * iy)
    mw = d["Cm_a"] * q * s * c / (u0 * iy)
    mwd = d["Cm_adot"] * c / (2.0 * u0) * q * s * c / (u0 * iy)
    mq = d["Cm_q"] * c / (2.0 * u0) * q * s * c / iy
    f = 1.0 / (1.0 - zwd)
    row_w = [zu * f, zw * f, (u0 + zq) * f, 0.0]
    return [
        [xu, xw, 0.0, -G],
        row_w,
        [mu + mwd * row_w[0], mw + mwd * row_w[1], mq + mwd * row_w[2], 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ]


def lateral(d: Derivatives, mass: MassProperties, ref: Reference, air: Air, trim: Trim) -> Matrix:
    """States (v, p, r, phi): sideways speed (m/s), roll and yaw rates
    (rad/s), bank angle (rad). The product of inertia couples roll and
    yaw: Ix p' - Ixz r' = L, Iz r' - Ixz p' = N."""
    u0 = trim.speed
    q = 0.5 * air.density * u0 * u0
    s, b, m = ref.area, ref.span, mass.mass
    ix, _, iz, ixz = stability_inertia(mass, trim.alpha)
    yv = d["CY_b"] * q * s / (m * u0)
    yp = d["CY_p"] * q * s * b / (2.0 * m * u0)
    yr = d["CY_r"] * q * s * b / (2.0 * m * u0)
    # moments (not yet divided by inertia)
    k_b, k_rate = q * s * b / u0, q * s * b * b / (2.0 * u0)
    lv, lp, lr = d["Cl_b"] * k_b, d["Cl_p"] * k_rate, d["Cl_r"] * k_rate
    nv, np_, nr = d["Cn_b"] * k_b, d["Cn_p"] * k_rate, d["Cn_r"] * k_rate
    gamma = ix * iz - ixz * ixz
    lrow = [(iz * a + ixz * n) / gamma for a, n in ((lv, nv), (lp, np_), (lr, nr))]
    nrow = [(ixz * a + ix * n) / gamma for a, n in ((lv, nv), (lp, np_), (lr, nr))]
    return [
        [yv, yp, yr - u0, G],
        [lrow[0], lrow[1], lrow[2], 0.0],
        [nrow[0], nrow[1], nrow[2], 0.0],
        [0.0, 1.0, 0.0, 0.0],
    ]


# ------------------------------------------------------------------- naming


def _pick(pair: Sequence[complex]) -> complex:
    """One root to stand for a pair: the oscillating one with positive
    frequency, or (two real roots) the less stable one."""
    for r in pair:
        if r.imag > 0:
            return r
    return max(pair, key=lambda r: r.real)


def name_modes(longitudinal_roots: Sequence[complex], lateral_roots: Sequence[complex]) -> List[Mode]:
    out: List[Mode] = []
    lon = sorted(longitudinal_roots, key=abs)
    if len(lon) == 4:
        out.append(_mode("short period", _pick(lon[2:])))
        out.append(_mode("phugoid", _pick(lon[:2])))
    lat = list(lateral_roots)
    if len(lat) == 4:
        complex_ = [r for r in lat if abs(r.imag) > 1e-9]
        real = sorted((r for r in lat if abs(r.imag) <= 1e-9), key=abs)
        if len(complex_) == 2 and len(real) == 2:
            out.append(_mode("roll", real[1]))
            out.append(_mode("spiral", real[0]))
            out.append(_mode("dutch roll", _pick(complex_)))
        else:
            by = sorted(lat, key=abs)
            out.append(_mode("roll", by[3]))
            out.append(_mode("spiral", by[0]))
            out.append(_mode("dutch roll", _pick(by[1:3])))
    return out


def _mode(name: str, r: complex) -> Mode:
    return Mode(name, r.real, abs(r.imag))


def flight_modes(d: Derivatives, mass: MassProperties, ref: Reference, air: Air, trim: Trim) -> Optional[List[Mode]]:
    """The five modes, or None without an inertia."""
    if not mass.has_inertia or trim.speed <= 0.0:
        return None
    lon = eigenvalues(longitudinal(d, mass, ref, air, trim))
    lat = eigenvalues(lateral(d, mass, ref, air, trim))
    return name_modes(lon, lat)


def lanchester_period(speed: float) -> float:
    """The phugoid's period by Lanchester's approximation, pi sqrt(2) V/g:
    a check, good when drag is small."""
    return math.pi * math.sqrt(2.0) * speed / G
