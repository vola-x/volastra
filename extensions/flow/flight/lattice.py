"""A small vortex lattice in Python: the flight engine that needs no
program. It stands in for flow5 in tests and replays, and gives an
answer (lift, moments, induced drag, derivatives) where no engine is
installed; its profile drag is a rough flat-plate estimate, not a
boundary layer, so its glide numbers are only indicative.

The method (Katz and Plotkin, *Low-Speed Aerodynamics*, 12.3): each
wing's mean surface (the airfoils' camber lines, control surfaces
deflected in them, ``planform.configure``) cut into strips along the
span and panels along the chord, a horseshoe vortex on each panel's
quarter chord with its legs trailing to downstream infinity along x,
the flow tangent at each panel's three-quarter-chord point. One matrix
per configuration, factored once; each angle, sideslip or rotation
rate is one more right-hand side. Forces by Kutta-Joukowski on the
bound vortices in the local velocity (free stream, rotation and what
the other vortices induce), and on the trailing legs where they lie on
the wing, from the bound vortex back to the trailing edge, in the free
stream and the rotation: that vorticity is bound too, and a crossflow on
it is what rolls a straight wing away from sideslip (-CL (x_te - x_cp)
/ b; AVL's forces have it, and without it the lattice had none), and part of CY_p, CY_r, Cl_r and Cn_p. In the
derivatives, each strip's profile drag acts along its own wind (the
polar engine's when the case gives it, else the rough estimate below):
on a flying wing that is as much of the yaw damping as the lift is.
Moments about the centre of gravity, derivatives by central differences
in stability axes. The same axes and signs as ``model``. Strips lie on
any surface, whichever way its span runs: a fin's or a winglet's too,
the camber taken across each strip's own span (with
the showcase's winglets within 7% of AVL but for two small cross terms,
and their lift within 3% of the wind tunnel's). Against AVL:
 its derivatives within 10% on the referee wing and
15% on the showcase, the Dutch roll and spiral within a fifth.

Speed: the showcase at the default 16 strips a half and 6 panels along
the chord (216 panels with the elevons' ends) builds and factors in
0.6 s (0.8 s in Python 3.9); each further angle, sideslip or rate costs
10 ms. A whole analysis (``flight.analysis``) about 4 s.
"""

from __future__ import annotations

import math
import threading
from typing import Dict, List, Optional, Sequence, Tuple

import wire
from flow.foam import Cancelled

from .engine import Case, Engine, OnEvent, PolarCase, PolarResult, Result, StabilityCase, StabilityResult, drag_at
from .model import Air, Aircraft, Derivatives, PolarPoint, Reference, SpanLoad, Station, Trim
from .planform import ConfiguredWing, configure, reference, semispan, span_length
from .sections import camber_line, thickness

Vec = Tuple[float, float, float]
FAR = 1.0e4  # trailing legs' length, in metres: far enough
# A fin's strips are at least this share of its chord wide.
FIN_STRIP_CHORD = 0.1


def _sub(a: Vec, b: Vec) -> Vec:
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def _add(a: Vec, b: Vec) -> Vec:
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def _scale(a: Vec, k: float) -> Vec:
    return (a[0] * k, a[1] * k, a[2] * k)


def _dot(a: Vec, b: Vec) -> float:
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _cross(a: Vec, b: Vec) -> Vec:
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _segment(p: Vec, a: Vec, b: Vec) -> Vec:
    """Velocity at p from a unit vortex segment a -> b (Biot-Savart)."""
    r1 = _sub(p, a)
    r2 = _sub(p, b)
    c = _cross(r1, r2)
    cc = _dot(c, c)
    n1 = math.sqrt(_dot(r1, r1))
    n2 = math.sqrt(_dot(r2, r2))
    if cc < 1e-14 or n1 < 1e-9 or n2 < 1e-9:
        return (0.0, 0.0, 0.0)
    r0 = _sub(b, a)
    k = (_dot(r0, r1) / n1 - _dot(r0, r2) / n2) / (4.0 * math.pi * cc)
    return _scale(c, k)


def _horseshoe(p: Vec, a: Vec, b: Vec, bound: bool = True) -> Vec:
    fa = (a[0] + FAR, a[1], a[2])
    fb = (b[0] + FAR, b[1], b[2])
    v = _add(_segment(p, fa, a), _segment(p, b, fb))
    if bound:
        v = _add(v, _segment(p, a, b))
    return v


def _CHORD(n: int) -> List[float]:
    """Where panels end along the chord (0 to 1): evenly, as the
    quarter- and three-quarter-chord rule wants (with the camber's slope
    at each control point it converges to thin-airfoil theory, which a
    test checks)."""
    return [i / n for i in range(n + 1)]


def _camber_slopes(st: Station, us: Sequence[float]) -> List[float]:
    """The camber line's slope (dv/du, towards the upper side) at each
    panel's three-quarter point."""
    out = []
    for u0, u1 in zip(us, us[1:]):
        u = u0 + 0.75 * (u1 - u0)
        h = min(0.01, 0.25 * (u1 - u0))
        hi, lo = min(u + h, 1.0), max(u - h, 0.0)
        out.append((camber_line(st.airfoil, hi) - camber_line(st.airfoil, lo)) / (hi - lo))
    return out


def _unit(a: Vec) -> Vec:
    n = math.sqrt(_dot(a, a))
    return _scale(a, 1.0 / n) if n > 0.0 else a


class _Panel:
    """A horseshoe: its bound vortex a -> b (a left of b), control point,
    normal, area, strip, and how far each trailing leg runs along x on the
    wing before it leaves the trailing edge (``la`` from a, ``lb`` from
    b): that part is bound to the surface and carries a force."""

    __slots__ = ("a", "b", "cp", "n", "area", "strip", "la", "lb")

    def __init__(self, a: Vec, b: Vec, cp: Vec, n: Vec, area: float, strip: int, la: float = 0.0, lb: float = 0.0):
        self.a, self.b, self.cp, self.n, self.area, self.strip = a, b, cp, n, area, strip
        self.la, self.lb = la, lb


class _Strip:
    """A strip along the chord: its middle's y and z, chord, width across
    the flight (along its own span: a fin's height), the rough profile
    drag's form factor, its wing (and the wing that one joins), its
    quarter-chord point, its area, and which way its span runs and its
    upper side faces (unit)."""

    __slots__ = ("y", "z", "chord", "width", "cd0_scale", "wing", "joins", "point", "area", "span", "up")

    def __init__(
        self, y: float, chord: float, width: float, cd0_scale: float, wing: str, point: Vec = (0.0, 0.0, 0.0),
        area: float = 0.0, z: float = 0.0, joins: str = "", span: Vec = (0.0, 1.0, 0.0), up: Vec = (0.0, 0.0, 1.0),
    ):
        self.y, self.chord, self.width, self.cd0_scale, self.wing = y, chord, width, cd0_scale, wing
        self.point, self.area, self.z, self.joins, self.span, self.up = point, area, z, joins, span, up


def _camber_points(st: Station, us: Sequence[float]) -> List[Vec]:
    """The camber line's points in aircraft axes, in the station's own
    plane (a fin's across z)."""
    return [st.point(u, camber_line(st.airfoil, u)) for u in us]


class _Lattice:
    """One configuration's panels and its factored matrix.

    Strips are shared along each surface by its width across the flight
    (along its own span), ``strips_per_half`` over the main wing's half
    span (``semispan``) and as densely on fins, at least ``fin_strips``
    on each of a fin's intervals. Each panel's normal is its strip's flat
    normal (its chord line across its span, towards the stations' upper
    sides) turned by the camber line's slope there, interpolated between
    the stations along the strip, and crossed with the bound vortex (a
    swept camber surface's normal leans sideways too): the camber is
    felt across the strip's own span whichever way that runs, as AVL
    takes it, so the curl between a wing's tip and an upright winglet
    section gets all of it (in each station's own frame it would get
    cos 45 degrees of it)."""

    def __init__(
        self, wings: Sequence[ConfiguredWing], strips_per_half: int, chord_panels: int, semispan: float = 0.0,
        fin_strips: int = 2,
    ):
        self.panels: List[_Panel] = []
        self.strips: List[_Strip] = []
        us = _CHORD(chord_panels)
        if semispan <= 0.0:
            mains = [w for w in wings if w.kind == "main"] or list(wings[:1])
            semispan = span_length(mains[0].right) if mains else 1.0
        density = strips_per_half / (semispan or 1.0)
        for w in wings:
            halves = [w.right] if w.left is None else [w.right, w.left]
            for stations in halves:
                # a fin's strips: ``fin_strips`` on each of one or two
                # intervals, fewer each when a fin cut by the kernel has a
                # dozen (each pays the whole lattice's cost)
                intervals = max(1, len(stations) - 1)
                least = max(1, -(-fin_strips * min(intervals, 2) // intervals))
                for s0, s1 in zip(stations, stations[1:]):
                    width = math.hypot(
                        s1.leading_edge[1] - s0.leading_edge[1], s1.leading_edge[2] - s0.leading_edge[2]
                    )
                    count = max(1, int(round(density * width)))
                    if w.kind == "fin":
                        # at least ``fin_strips`` on a fin's interval, but
                        # none narrower than a tenth of its chord: three on
                        # a 0.2 mm interval blew the lift up to 1e8
                        fit = int(width / (FIN_STRIP_CHORD * 0.5 * (s0.chord + s1.chord)))
                        count = max(count, min(least, max(1, fit)))
                    p0 = _camber_points(s0, us)
                    p1 = _camber_points(s1, us)
                    g0 = _camber_slopes(s0, us)
                    g1 = _camber_slopes(s1, us)
                    up_hint = _add(s0.up, s1.up)
                    t0 = thickness(s0.airfoil)
                    for k in range(count):
                        # cosine spacing within the interval
                        f0 = 0.5 * (1 - math.cos(math.pi * k / count))
                        f1 = 0.5 * (1 - math.cos(math.pi * (k + 1) / count))
                        e0 = [_add(a, _scale(_sub(b, a), f0)) for a, b in zip(p0, p1)]
                        e1 = [_add(a, _scale(_sub(b, a), f1)) for a, b in zip(p0, p1)]
                        chord = s0.chord + 0.5 * (f0 + f1) * (s1.chord - s0.chord)
                        ymid = 0.5 * (e0[0][1] + e1[0][1])
                        zmid = 0.5 * (e0[0][2] + e1[0][2])
                        sw = math.hypot(e1[0][1] - e0[0][1], e1[0][2] - e0[0][2])
                        strip = len(self.strips)
                        quarter = _scale(_add(_add(e0[0], e1[0]), _scale(_add(e0[-1], e1[-1]), 1.0 / 3.0)), 0.375)
                        area = chord * math.sqrt(_dot(_sub(e1[0], e0[0]), _sub(e1[0], e0[0])))
                        form = 1.0 + 2.0 * t0 + 60.0 * t0 ** 4
                        # the strip's frame: its chord line (the stations'
                        # own, which their camber is measured from: a
                        # deflected flap leaves it where it was), its span
                        # (out from e0 to e1) and its flat normal, towards
                        # the stations' upper sides
                        fm = 0.5 * (f0 + f1)
                        along = _unit(_add(_scale(s0.chord_direction, 1.0 - fm), _scale(s1.chord_direction, fm)))
                        span_dir = _sub(e1[0], e0[0])
                        span_dir = _unit(_sub(span_dir, _scale(along, _dot(span_dir, along))))
                        flat = _unit(_cross(along, span_dir))
                        if _dot(flat, up_hint) < 0.0:
                            flat = _scale(flat, -1.0)
                        self.strips.append(
                            _Strip(ymid, chord, sw, form, w.name, quarter, area, zmid, w.joins, span_dir, flat)
                        )
                        for i in range(chord_panels):
                            q00, q01, q10, q11 = e0[i], e0[i + 1], e1[i], e1[i + 1]
                            a = _add(q00, _scale(_sub(q01, q00), 0.25))
                            b = _add(q10, _scale(_sub(q11, q10), 0.25))
                            m0 = _add(q00, _scale(_sub(q01, q00), 0.75))
                            m1 = _add(q10, _scale(_sub(q11, q10), 0.75))
                            cp = _scale(_add(m0, m1), 0.5)
                            # the camber line's own slope at the control
                            # point, not the panel's chord: converges in a
                            # few panels on reflexed sections
                            slope = (1.0 - fm) * g0[i] + fm * g1[i]
                            # the camber surface's normal: its direction
                            # along the chord (lifted by the slope across
                            # the strip) crossed with the bound vortex, so a
                            # swept surface's camber tilts it sideways too
                            normal = _unit(_cross(_add(along, _scale(flat, slope)), _sub(b, a)))
                            if _dot(normal, flat) < 0.0:
                                normal = _scale(normal, -1.0)
                            quad = _cross(_sub(q11, q00), _sub(q10, q01))
                            length = math.sqrt(_dot(quad, quad))
                            # the trailing legs on the wing: from each end
                            # of the bound vortex back to the trailing edge
                            la = max(0.0, e0[-1][0] - a[0])
                            lb = max(0.0, e1[-1][0] - b[0])
                            # the bound vortex runs left to right (+y), so
                            # positive circulation lifts
                            if b[1] < a[1]:
                                a, b, la, lb = b, a, lb, la
                            self.panels.append(_Panel(a, b, cp, normal, 0.5 * length, strip, la, lb))
        # influence of unit horseshoes on normal velocity at control points
        self.aic = [[_dot(_horseshoe(pi.cp, pj.a, pj.b), pi.n) for pj in self.panels] for pi in self.panels]
        # induced velocity at bound midpoints (for forces), per unit circulation
        mids = [_scale(_add(p.a, p.b), 0.5) for p in self.panels]
        self.wind = [
            [_horseshoe(m, pj.a, pj.b, bound=(i != j)) for j, pj in enumerate(self.panels)] for i, m in enumerate(mids)
        ]
        self.lu, self.piv = _lu(self.aic)


def _lu(a: List[List[float]]) -> Tuple[List[List[float]], List[int]]:
    n = len(a)
    m = [row[:] for row in a]
    piv = list(range(n))
    for k in range(n):
        p = max(range(k, n), key=lambda i: abs(m[i][k]))
        if abs(m[p][k]) < 1e-300:
            raise ValueError("the lattice's matrix is singular")
        if p != k:
            m[k], m[p] = m[p], m[k]
            piv[k], piv[p] = piv[p], piv[k]
        rk = m[k]
        akk = rk[k]
        for i in range(k + 1, n):
            ri = m[i]
            f = ri[k] / akk
            if f:
                ri[k] = f
                for j in range(k + 1, n):
                    ri[j] -= f * rk[j]
    return m, piv


def _solve(lu: List[List[float]], piv: List[int], b: Sequence[float]) -> List[float]:
    n = len(lu)
    y = [b[piv[i]] for i in range(n)]
    for i in range(n):
        ri = lu[i]
        s = y[i]
        for j in range(i):
            s -= ri[j] * y[j]
        y[i] = s
    for i in range(n - 1, -1, -1):
        ri = lu[i]
        s = y[i]
        for j in range(i + 1, n):
            s -= ri[j] * y[j]
        y[i] = s / ri[i]
    return y


def _geometry(aircraft: Aircraft) -> Tuple:
    """What a lattice is built from, as a key: the wings' stations and
    the control surfaces (not the mass, which only moves the moments)."""
    wings = tuple(
        (
            w.name, w.kind, w.symmetric, w.joins,
            tuple((s.leading_edge, s.chord, s.twist, s.dihedral, tuple(s.airfoil.points)) for s in w.stations),
        )
        for w in aircraft.wings
    )
    controls = tuple((c.name, c.wing, c.hinge, c.span, tuple(sorted(c.mix.items()))) for c in aircraft.controls)
    return wings, controls


def _axes(alpha: float) -> Tuple[Vec, Vec, Vec]:
    """Stability axes in aircraft axes: x forward along the flight path,
    y right, z down (Etkin's)."""
    a = math.radians(alpha)
    return (-math.cos(a), 0.0, -math.sin(a)), (0.0, 1.0, 0.0), (math.sin(a), 0.0, -math.cos(a))


class Lattice(Engine):
    """The vortex lattice: ``strips`` per half wing, ``chord_panels``
    along the chord."""

    name = "lattice"
    version = "1"

    def __init__(self, strips: int = 16, chord_panels: int = 6, leg_forces: bool = True, fin_strips: int = 3):
        self.strips = strips
        self.chord_panels = chord_panels
        self.leg_forces = leg_forces
        self.fin_strips = fin_strips
        self._cache: Dict[Tuple, _Lattice] = {}

    def limitations(self, aircraft: Aircraft) -> List[str]:
        notes = ["The profile drag is a rough estimate, so the glide figures are only a guide."]
        return notes + self.stability_limitations(aircraft)

    def stability_limitations(self, aircraft: Aircraft) -> List[str]:
        if not aircraft.bodies:
            return []
        return [("Bodies such as a pod or a fuselage are left out, because the built-in "
                 "estimate only calculates wings.")]

    def rough_modes(self, aircraft: Aircraft) -> Dict[str, str]:
        # against AVL on the showcase, both with flow5's profile drag, at
        # the same trim: Cn_r 11% and Cm_a 12% stronger here, the rest
        # within 6%; the Dutch roll's growth 13% slower, the spiral's 8%
        why = (
            "Computed by " + wire.APP + ("'s built-in estimate, whose yaw terms are "
                                         "within about 15% of AVL's. How fast this mode "
                                         "grows or fades is accurate to about 20%. "
                                         "Install AVL for better values.")
        )
        return {"dutch roll": why, "spiral": why}

    # ---- one solve
    def _coefficients(
        self,
        lat: _Lattice,
        ref: Reference,
        cg: Vec,
        alpha: float,
        beta: float = 0.0,
        rates: Tuple[float, float, float] = (0.0, 0.0, 0.0),
        strip_cd: Optional[Sequence[float]] = None,
    ) -> Tuple[Dict[str, float], List[float], List[Vec]]:
        """Non-dimensional forces and moments at unit speed and density:
        CL, CD (induced), CY, Cl, Cm, Cn in stability axes; ``rates`` are
        (p b/2V, q c/2V, r b/2V) about the stability axes. ``strip_cd``:
        each strip's profile drag coefficient, applied at its quarter
        chord along its own wind (so a yaw rate drags the faster wing
        more: a flying wing's yaw damping is as much this as lift)."""
        a, b = math.radians(alpha), math.radians(beta)
        vinf = (math.cos(a) * math.cos(b), -math.sin(b), math.sin(a) * math.cos(b))
        xs, ys, zs = _axes(alpha)
        p, q, r = rates
        omega = _add(
            _add(_scale(xs, p * 2.0 / ref.span), _scale(ys, q * 2.0 / ref.chord)), _scale(zs, r * 2.0 / ref.span)
        )

        def local(pt: Vec) -> Vec:
            return _sub(vinf, _cross(omega, _sub(pt, cg)))

        rhs = [-_dot(local(pp.cp), pp.n) for pp in lat.panels]
        gamma = _solve(lat.lu, lat.piv, rhs)
        force = [0.0, 0.0, 0.0]
        moment = [0.0, 0.0, 0.0]
        strip_force: List[Vec] = [(0.0, 0.0, 0.0)] * len(lat.strips)
        for i, pp in enumerate(lat.panels):
            mid = _scale(_add(pp.a, pp.b), 0.5)
            v = local(mid)
            w = lat.wind[i]
            ind = [0.0, 0.0, 0.0]
            for j, g in enumerate(gamma):
                wj = w[j]
                ind[0] += g * wj[0]
                ind[1] += g * wj[1]
                ind[2] += g * wj[2]
            v = (v[0] + ind[0], v[1] + ind[1], v[2] + ind[2])
            f = _scale(_cross(v, _sub(pp.b, pp.a)), gamma[i])
            for k in range(3):
                force[k] += f[k]
            m = _cross(_sub(mid, cg), f)
            for k in range(3):
                moment[k] += m[k]
            strip_force[pp.strip] = _add(strip_force[pp.strip], f)
            if self.leg_forces:
                # the legs' parts on the wing, by Kutta-Joukowski in the
                # free stream and the rotation (exact along a leg: they
                # vary linearly in x); the left leg runs forward (-x)
                for start, length, sign in ((pp.a, pp.la, -1.0), (pp.b, pp.lb, 1.0)):
                    if length <= 0.0:
                        continue
                    lm = (start[0] + 0.5 * length, start[1], start[2])
                    f = _scale(_cross(local(lm), (sign * length, 0.0, 0.0)), gamma[i])
                    for k in range(3):
                        force[k] += f[k]
                    m = _cross(_sub(lm, cg), f)
                    for k in range(3):
                        moment[k] += m[k]
                    strip_force[pp.strip] = _add(strip_force[pp.strip], f)
        if strip_cd is not None:
            for k_strip, (st, cd) in enumerate(zip(lat.strips, strip_cd)):
                if cd <= 0.0 or st.area <= 0.0:
                    continue
                v = local(st.point)
                f = _scale(v, 0.5 * cd * math.sqrt(_dot(v, v)) * st.area)
                m = _cross(_sub(st.point, cg), f)
                for k in range(3):
                    force[k] += f[k]
                    moment[k] += m[k]
                strip_force[k_strip] = _add(strip_force[k_strip], f)
        qs = 0.5 * ref.area  # unit speed, unit density
        F = (force[0], force[1], force[2])
        M = (moment[0], moment[1], moment[2])
        coeffs = {
            "CL": -_dot(F, zs) / qs,
            "CD": -_dot(F, xs) / qs,
            "CY": _dot(F, ys) / qs,
            "Cl": _dot(M, xs) / (qs * ref.span),
            "Cm": _dot(M, ys) / (qs * ref.chord),
            "Cn": _dot(M, zs) / (qs * ref.span),
        }
        # each strip's lift: across the wind and its own span, its upper
        # side's way (a wing's is the lift, a fin's sideways)
        wind = _unit(vinf)
        local_cl = []
        for sf, s in zip(strip_force, lat.strips):
            lift_dir = _unit(_cross(wind, s.span))
            if _dot(lift_dir, s.up) < 0.0:
                lift_dir = _scale(lift_dir, -1.0)
            local_cl.append(_dot(sf, lift_dir) / (0.5 * s.chord * s.width) if s.width > 0 else 0.0)
        return coeffs, local_cl, strip_force

    def _lattice(self, aircraft: Aircraft, inputs: Dict[str, float], detail: str = "quick") -> _Lattice:
        # by the geometry too: one engine may analyse several aircraft (a
        # wing with and without its winglets), and a lattice is not cheap
        key = (_geometry(aircraft), tuple(sorted(inputs.items())), detail)
        if key not in self._cache:
            strips, chord = self.strips, self.chord_panels
            if detail == "careful":
                strips, chord = int(strips * 1.5), chord + 2
            self._cache[key] = _Lattice(configure(aircraft, inputs), strips, chord, semispan(aircraft), self.fin_strips)
        return self._cache[key]

    def _profile(
        self, lat: _Lattice, ref: Reference, air: Air, speed: float, local_cl: Sequence[float]
    ) -> Tuple[float, List[float], List[float]]:
        """A rough profile drag: twice a flat plate's laminar or
        turbulent friction (whichever is more, the laminar run giving
        way by Re 5e5), times a form factor, plus a little that grows
        with the local lift. Not a boundary layer: indicative only."""
        total = 0.0
        cds, res = [], []
        for s, cl in zip(lat.strips, local_cl):
            re = max(air.reynolds(speed, s.chord), 1.0)
            cf = max(1.328 / math.sqrt(re), 0.074 / re ** 0.2 - 1700.0 / re)
            cd = 2.0 * cf * s.cd0_scale + 0.01 * cl * cl
            cds.append(cd)
            res.append(re)
            total += cd * s.chord * s.width
        return total / ref.area, cds, res

    def _point(self, aircraft, ref, air, lat, alpha, speed, viscous, beta=0.0):
        cg = aircraft.mass.cg if aircraft.mass else (0.0, 0.0, 0.0)
        c, local_cl, _ = self._coefficients(lat, ref, cg, alpha, beta)
        if speed is None:
            if aircraft.mass is None or c["CL"] <= 0.0:
                return None, None
            speed = math.sqrt(2.0 * aircraft.mass.weight / (air.density * ref.area * c["CL"]))
        if viscous:
            cdp, cds, res = self._profile(lat, ref, air, speed, local_cl)
        else:
            cdp, cds, res = 0.0, [0.0] * len(local_cl), [air.reynolds(speed, s.chord) for s in lat.strips]
        point = PolarPoint(alpha, speed, c["CL"], c["CD"] + cdp, c["Cm"], c["CD"], cdp, c["CY"], c["Cl"], c["Cn"], beta)
        loads: Dict[str, SpanLoad] = {}
        for s, cl, cd, re in zip(lat.strips, local_cl, cds, res):
            sl = loads.setdefault(s.wing, SpanLoad([], [], [], [], [], [], s.wing))
            sl.y.append(s.y)
            sl.z.append(s.z)
            sl.chord.append(s.chord)
            sl.reynolds.append(re)
            sl.cl.append(cl)
            sl.cd_induced.append(0.0)
            sl.cd_profile.append(cd)
        return point, list(loads.values())

    def run_one(self, case: Case, aircraft: Aircraft, air: Air) -> Result:
        ref = aircraft.reference or reference(aircraft)
        lat = self._lattice(aircraft, case.inputs, case.detail)
        if isinstance(case, PolarCase):
            out = PolarResult(case.key)
            for a in case.alphas:
                p, loads = self._point(aircraft, ref, air, lat, a, case.speed, case.viscous, case.beta)
                if p is None:
                    out.skipped.append(a)
                    continue
                out.points.append(p)
                out.span_loads[round(a, 6)] = loads
            if not out.points:
                out.error = "no angle gives positive lift"
            return out
        if case.hold_lift and case.speed and aircraft.mass is not None:
            # nothing to trim with: the angle that gives level flight's lift
            cl = 2.0 * aircraft.mass.weight / (air.density * ref.area * case.speed ** 2)
            c0, _, _ = self._coefficients(lat, ref, aircraft.mass.cg, 0.0)
            c4, _, _ = self._coefficients(lat, ref, aircraft.mass.cg, 4.0)
            return self._stability(case, aircraft, air, ref, lat, 4.0 * (cl - c0["CL"]) / (c4["CL"] - c0["CL"]))
        pitch = None
        if case.speed and aircraft.mass is not None and any(c.mix.get("pitch") for c in aircraft.controls):
            pitch = self._pitch_to_trim(case, aircraft, air, ref)
            inputs = dict(case.inputs, pitch=pitch)
            lat = self._lattice(aircraft, inputs, case.detail)
            case = StabilityCase(case.key, inputs, case.viscous, case.detail, case.section_drag)
        out = self._stability(case, aircraft, air, ref, lat)
        if out.trim is not None and pitch is not None:
            out.trim.pitch = pitch
        return out

    def _pitch_to_trim(self, case: StabilityCase, aircraft: Aircraft, air: Air, ref: Reference) -> float:
        """The pitch input that trims in level flight at ``case.speed``:
        at two inputs, the angle that gives that lift and the moment
        there, the input straight between (the moment is close to linear
        in it)."""
        cl = 2.0 * aircraft.mass.weight / (air.density * ref.area * case.speed ** 2)  # type: ignore[union-attr]
        cg = aircraft.mass.cg  # type: ignore[union-attr]
        p0 = case.inputs.get("pitch", 0.0)
        moments = []
        for p in (p0, p0 + 4.0):
            lat = self._lattice(aircraft, dict(case.inputs, pitch=p), case.detail)
            c0, _, _ = self._coefficients(lat, ref, cg, 0.0)
            c4, _, _ = self._coefficients(lat, ref, cg, 4.0)
            a = 4.0 * (cl - c0["CL"]) / (c4["CL"] - c0["CL"])
            moments.append(c0["Cm"] + (c4["Cm"] - c0["Cm"]) * a / 4.0)
        if abs(moments[1] - moments[0]) < 1e-12:
            return p0
        return p0 - 4.0 * moments[0] / (moments[1] - moments[0])

    def _stability(
        self, case: StabilityCase, aircraft: Aircraft, air: Air, ref: Reference, lat: _Lattice,
        alpha: Optional[float] = None,
    ) -> StabilityResult:
        """The derivatives at the angle where the moment about the CG is
        nil, or at ``alpha`` (the lift held: ``StabilityCase.hold_lift``)."""
        out = StabilityResult(case.key)
        if aircraft.mass is None:
            out.error = "no mass"
            return out
        cg = aircraft.mass.cg
        c0, _, _ = self._coefficients(lat, ref, cg, 0.0)
        c1, _, _ = self._coefficients(lat, ref, cg, 4.0)
        dcm = (c1["Cm"] - c0["Cm"]) / 4.0
        if alpha is None and abs(dcm) < 1e-12:
            out.error = "the pitching moment does not change with angle"
            return out
        if alpha is None:
            alpha = -c0["Cm"] / dcm
        ct, ct_cl, _ = self._coefficients(lat, ref, cg, alpha)
        if ct["CL"] <= 0.0:
            out.error = "it trims only at negative lift"
            return out
        speed = math.sqrt(2.0 * aircraft.mass.weight / (air.density * ref.area * ct["CL"]))
        p, loads = self._point(aircraft, ref, air, lat, alpha, speed, case.viscous)
        out.trim = Trim(alpha, speed, ct["CL"], p.CD if p else ct["CD"], 0.0)
        out.span_loads = loads or []
        # the profile drag in the derivatives: the polar's engine's along
        # each wing when given, else this one's rough estimate
        own = self._profile(lat, ref, air, speed, ct_cl)[1] if case.viscous else [0.0] * len(lat.strips)
        cds = []
        for st, mine in zip(lat.strips, own):
            # a winglet's from its own, else from the wing it joins (flow5
            # gives them as more strips of that wing, out past its tip)
            pairs = case.section_drag.get(st.wing) or case.section_drag.get(st.joins, [])
            given = drag_at(pairs, st.y)
            cds.append(given if given is not None else mine)
        h = 0.5  # degrees
        r = 0.01  # non-dimensional rate
        d: Dict[str, float] = {}
        ap, _, _ = self._coefficients(lat, ref, cg, alpha + h, strip_cd=cds)
        am, _, _ = self._coefficients(lat, ref, cg, alpha - h, strip_cd=cds)
        k = 1.0 / math.radians(2 * h)
        d["CL_a"] = (ap["CL"] - am["CL"]) * k
        d["CD_a"] = (ap["CD"] - am["CD"]) * k
        d["Cm_a"] = (ap["Cm"] - am["Cm"]) * k
        bp, _, _ = self._coefficients(lat, ref, cg, alpha, h, strip_cd=cds)
        bm, _, _ = self._coefficients(lat, ref, cg, alpha, -h, strip_cd=cds)
        for name in ("CY", "Cl", "Cn"):
            d[name + "_b"] = (bp[name] - bm[name]) * k
        for idx, tag, names in ((0, "p", ("CY", "Cl", "Cn")), (1, "q", ("CL", "Cm")), (2, "r", ("CY", "Cl", "Cn"))):
            rp = [0.0, 0.0, 0.0]
            rm = [0.0, 0.0, 0.0]
            rp[idx], rm[idx] = r, -r
            cp, _, _ = self._coefficients(lat, ref, cg, alpha, 0.0, tuple(rp), cds)
            cm, _, _ = self._coefficients(lat, ref, cg, alpha, 0.0, tuple(rm), cds)
            for name in names:
                d[name + "_" + tag] = (cp[name] - cm[name]) / (2 * r)
        out.derivatives = Derivatives(d)
        out.neutral_point = cg[0] - ((ap["Cm"] - am["Cm"]) / (ap["CL"] - am["CL"])) * ref.chord
        return out

    def run(
        self,
        aircraft: Aircraft,
        air: Air,
        cases: Sequence[Case],
        workdir: str,
        on_event: Optional[OnEvent] = None,
        cancel: Optional[threading.Event] = None,
    ) -> Dict[str, Result]:
        aircraft.check()
        out: Dict[str, Result] = {}
        for i, case in enumerate(cases):
            if cancel is not None and cancel.is_set():
                raise Cancelled()
            out[case.key] = self.run_one(case, aircraft, air)
            if on_event:
                on_event("Analysing", (i + 1) / len(cases))
        return out
