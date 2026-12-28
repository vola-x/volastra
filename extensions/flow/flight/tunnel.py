"""What the wind tunnel's sweep means for flying: the Wind Tunnel's
report in Flight.

Responsibilities: ``analyse_sweep`` turns a sweep (``sweep.SweepResults``:
the polar at the tunnel's speed, moments about the centre of gravity it
ran with) into the same ``analysis.FlightResults`` the quick engine's
analysis gives (so the Flight screens read one shape whatever the
method), with what only the tunnel adds in ``TunnelFlight``: the lift
slope, the zero-lift angle and moment, a stall estimate, and the curves
the report charts. ``agreement`` compares it with the quick engine's
results (the research's cross-check, §8).

All arithmetic, no OpenFOAM; instant, so a weight or a centre of
gravity typed or dragged after the run gives new numbers at once
(the moments are moved to it: ``sweep.transfer``).

How:

- **Level flight.** The tunnel ran at one speed; each angle is flown at
  the speed where its lift equals the weight, V = sqrt(2 W / (rho S CL)).
  The coefficients are taken as they are at that speed (the Reynolds
  number changes them little next to what the fully turbulent model
  does to the drag).
- **Between the angles** (2 degrees apart) the polar is a cubic in
  angle, sampled every quarter degree within the angles run, never past
  them: the lift a monotone one (Fritsch and Carlson's: it never
  overshoots the points, so a lift curve that flattens at stall stays
  flat), the drag and the moments one with each point's slope from the
  parabola through it and its neighbours (exact on a parabolic polar;
  the monotone one is 0.4% off on its slowest sink).
- **The linear range**: from the lowest angle up to where the lift
  curve's slope first falls below 60% of its slope at small angles. The
  lift slope, the zero-lift angle and the neutral point come from the
  points in it; the neutral point as the quick engine's
  (``analysis.neutral_point``: dCm/dCL = (x_cg - x_np) / c).
- **Trim** with the controls neutral: where the moment about the centre
  of gravity crosses zero at positive lift (``analysis.trim_neutral``);
  with the elevons' pitch power (from the quick engine, ``ControlPower``
  per degree) the pitch input to trim at each speed
  (``analysis.trim_at``), as the quick engine's analysis does.
- **Glide**: best glide is the greatest CL/CD, slowest sink the least
  V CD / CL (``analysis.glide``), within the angles run (a warning when
  the best is at the first or last).
- **Stall**: the greatest lift in the sweep and the speed it flies at;
  always rough (steady RANS is not to be trusted near stall), and only a
  lower bound when the lift was still rising at the last angle.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Sequence, Tuple

from .analysis import ControlPower, FlightResults, fit, glide, level_speed, neutral_point, trim_at, trim_neutral
from .model import Air, Aircraft, MassProperties, PolarPoint, Reference, Trim
from .sweep import SweepResults, transfer

STEP = 0.25  # degrees between the polar's samples
LINEAR = 0.6  # the linear range ends where the lift slope falls below this share
ENGINE = "OpenFOAM"

DRAG_WARNING = (
    ("The wind tunnel gives too much drag at model sizes, because it treats the boundary "
     "layer as turbulent everywhere. The real best glide and slowest sink are a little "
     "better.")
)
STALL_WARNING = ("The stall speed is a rough value, because the wind tunnel is not "
                 "accurate near the stall.")


@dataclass
class Stall:
    """The greatest lift the sweep found, at which angle, and the speed it
    flies at; ``peaked``: the lift fell again within the angles run (else
    the stall is at least this lift, so at most this speed)."""

    CL: float
    alpha: float
    speed: float
    peaked: bool

    def to_json(self) -> dict:
        return {"CL": self.CL, "alpha": self.alpha, "speed": _finite(self.speed), "peaked": self.peaked,
                "rough": True}


@dataclass
class TunnelFlight:
    """The Wind Tunnel's flight report. ``flight``: as the quick engine's
    (``analysis.FlightResults``: neutral point, static margin, trim,
    glide, the pitch input to trim against speed, warnings).
    ``lift_slope`` per radian; ``zero_lift_angle`` degrees;
    ``moment_at_zero_lift`` about the centre of gravity. ``curves``, for
    the charts, each a list of [x, y]: ``lift`` and ``moment`` against
    angle (degrees), ``drag_polar`` (CD, CL), ``sink`` and
    ``glide_ratio`` against speed (m/s), level flight at the weight.
    ``linear`` the angles the slopes came from."""

    flight: FlightResults
    lift_slope: Optional[float] = None
    zero_lift_angle: Optional[float] = None
    moment_at_zero_lift: Optional[float] = None
    stall: Optional[Stall] = None
    curves: Dict[str, List[List[float]]] = field(default_factory=dict)
    linear: List[float] = field(default_factory=list)
    mass: Optional[MassProperties] = None

    def to_json(self) -> dict:
        return {
            "flight": self.flight.to_json(),
            "lift_slope": self.lift_slope,
            "zero_lift_angle": self.zero_lift_angle,
            "moment_at_zero_lift": self.moment_at_zero_lift,
            "stall": self.stall.to_json() if self.stall else None,
            "curves": self.curves,
            "linear": self.linear,
            "mass": self.mass.to_json() if self.mass else None,
        }


def _finite(v: float) -> Optional[float]:
    """JSON has no infinity: a speed that cannot be flown is None."""
    return v if math.isfinite(v) else None


# --- interpolation -------------------------------------------------------------------


def pchip_slopes(xs: Sequence[float], ys: Sequence[float]) -> List[float]:
    """Fritsch and Carlson's slopes at the points: a cubic through them
    with these never overshoots (zero where the data turn)."""
    n = len(xs)
    h = [xs[i + 1] - xs[i] for i in range(n - 1)]
    d = [(ys[i + 1] - ys[i]) / h[i] for i in range(n - 1)]
    if n == 2:
        return [d[0], d[0]]
    m = [0.0] * n
    for i in range(1, n - 1):
        if d[i - 1] * d[i] <= 0.0:
            m[i] = 0.0
        else:
            w1 = 2.0 * h[i] + h[i - 1]
            w2 = h[i] + 2.0 * h[i - 1]
            m[i] = (w1 + w2) / (w1 / d[i - 1] + w2 / d[i])

    def end(h0: float, h1: float, d0: float, d1: float) -> float:
        s = ((2.0 * h0 + h1) * d0 - h0 * d1) / (h0 + h1)
        if s * d0 <= 0.0:
            return 0.0
        if d0 * d1 <= 0.0 and abs(s) > abs(3.0 * d0):
            return 3.0 * d0
        return s

    m[0] = end(h[0], h[1], d[0], d[1])
    m[-1] = end(h[-1], h[-2], d[-1], d[-2])
    return m


def smooth_slopes(xs: Sequence[float], ys: Sequence[float]) -> List[float]:
    """Each point's slope from the parabola through it and its neighbours
    (one-sided at the ends): a cubic with these is exact on a quadratic,
    as a drag polar nearly is."""
    n = len(xs)
    if n == 2:
        d = (ys[1] - ys[0]) / (xs[1] - xs[0])
        return [d, d]

    def slope(i: int, j: int, k: int, at: int) -> float:
        x0, x1, x2 = xs[i], xs[j], xs[k]
        x = xs[at]
        return (ys[i] * (2 * x - x1 - x2) / ((x0 - x1) * (x0 - x2))
                + ys[j] * (2 * x - x0 - x2) / ((x1 - x0) * (x1 - x2))
                + ys[k] * (2 * x - x0 - x1) / ((x2 - x0) * (x2 - x1)))

    out = [slope(0, 1, 2, 0)]
    out.extend(slope(i - 1, i, i + 1, i) for i in range(1, n - 1))
    out.append(slope(n - 3, n - 2, n - 1, n - 1))
    return out


def pchip(xs: Sequence[float], ys: Sequence[float], x: float, slopes: Optional[Sequence[float]] = None) -> float:
    """The cubic through (xs, ys) at ``x`` with ``slopes`` at the points
    (held at the ends): the monotone one by default."""
    if x <= xs[0]:
        return ys[0]
    if x >= xs[-1]:
        return ys[-1]
    m = slopes if slopes is not None else pchip_slopes(xs, ys)
    k = max(i for i in range(len(xs) - 1) if xs[i] <= x)
    h = xs[k + 1] - xs[k]
    t = (x - xs[k]) / h
    t2, t3 = t * t, t * t * t
    return ((2 * t3 - 3 * t2 + 1) * ys[k] + (t3 - 2 * t2 + t) * h * m[k]
            + (-2 * t3 + 3 * t2) * ys[k + 1] + (t3 - t2) * h * m[k + 1])


ATTRS = ("CL", "CD", "Cm", "CY", "Cl", "Cn")


def densify(points: Sequence[PolarPoint], step: float = STEP) -> List[PolarPoint]:
    """The polar every ``step`` degrees within its angles (the measured
    ones kept exactly), each coefficient a cubic in angle: the lift a
    monotone one (it flattens at the stall and must not overshoot it),
    the drag and the moments one exact on quadratics (a parabolic polar
    stays parabolic)."""
    pts = sorted(points, key=lambda p: p.alpha)
    if len(pts) < 2:
        return list(pts)
    xs = [p.alpha for p in pts]
    curves = {a: [getattr(p, a) for p in pts] for a in ATTRS}
    slopes = {a: (pchip_slopes(xs, ys) if a == "CL" else smooth_slopes(xs, ys)) for a, ys in curves.items()}
    alphas = set(xs)
    a = xs[0]
    while a < xs[-1]:
        alphas.add(round(a, 6))
        a += step
    out = []
    for al in sorted(alphas):
        vals = {k: pchip(xs, curves[k], al, slopes[k]) for k in ATTRS}
        out.append(PolarPoint(alpha=al, speed=pts[0].speed, **vals))
    return out


def linear_range(points: Sequence[PolarPoint]) -> List[PolarPoint]:
    """The points from the lowest angle up to where the lift curve's
    slope first falls below ``LINEAR`` of its slope at small angles (the
    steepest of the first three segments)."""
    pts = sorted(points, key=lambda p: p.alpha)
    if len(pts) <= 2:
        return pts
    slopes = [(b.CL - a.CL) / (b.alpha - a.alpha) for a, b in zip(pts, pts[1:])]
    first = max(slopes[: min(3, len(slopes))])
    if first <= 0.0:
        return pts[:2]
    out = [pts[0]]
    for s, p in zip(slopes, pts[1:]):
        if s < LINEAR * first:
            break
        out.append(p)
    return out if len(out) >= 2 else pts[:2]


# --- the analysis ----------------------------------------------------------------------


def level(points: Sequence[PolarPoint], aircraft: Aircraft, ref: Reference, air: Air) -> List[PolarPoint]:
    """Each point at the speed where its lift carries the weight (0 where
    it does not lift)."""
    out = []
    for p in points:
        q = PolarPoint(**p.to_json())
        v = level_speed(aircraft, ref, air, p.CL)
        q.speed = v if math.isfinite(v) else 0.0
        out.append(q)
    return out


def analyse_sweep(
    sweep: SweepResults,
    mass: MassProperties,
    air: Optional[Air] = None,
    pitch: Optional[ControlPower] = None,
    speed: Optional[float] = None,
    top_speed: Optional[float] = None,
) -> TunnelFlight:
    """The flight report of ``sweep`` for an aircraft of ``mass`` (its
    weight and centre of gravity, aircraft axes) in ``air`` (sea level by
    default). ``pitch``: the elevons' pitch power per degree (the quick
    engine's ``control_power["pitch"]``), for the pitch input to trim at
    each speed; ``speed``: a cruise speed to trim at (else the neutral
    trim); ``top_speed``: the trim curve's last speed."""
    air = air or Air()
    setup = sweep.sweep_setup
    ref = setup.reference
    points = sorted(transfer(sweep.points, ref, setup.cg, mass.cg), key=lambda p: p.alpha)
    aircraft = Aircraft("wind tunnel", [], mass=mass)
    warnings = [DRAG_WARNING, STALL_WARNING]
    unsettled = [r["angle"] for r in sweep.runs if not r.get("converged", True)]
    if unsettled:
        warnings.append(
            "At %s, the forces had not fully settled when the run reached its last step."
            % ", ".join("%g°" % a for a in unsettled)
        )
    res = FlightResults(
        engine=ENGINE,
        version=str(sweep.engine.get("openfoam", "")),
        reference=ref,
        level=True,
        polar=level(points, aircraft, ref, air),
        warnings=warnings,
    )
    out = TunnelFlight(flight=res, mass=mass)
    if len(points) < 2:
        res.warnings.append("One angle is not enough to calculate the slopes. Run at least two.")
        return out

    lin = linear_range(points)
    out.linear = [p.alpha for p in lin]
    a, b = fit([p.alpha for p in lin], [p.CL for p in lin])
    out.lift_slope = math.degrees(b)  # per degree to per radian
    dense = densify(points)
    if b > 0.0:
        out.zero_lift_angle = -a / b
        out.moment_at_zero_lift = _at(points, out.zero_lift_angle, "Cm")
    cg_x = mass.cg[0]
    res.neutral_point = neutral_point(lin, ref, cg_x)
    if res.neutral_point is not None:
        res.static_margin = (res.neutral_point - cg_x) / ref.chord
        if res.static_margin <= 0.0:
            res.warnings.append(
                ("Unstable in pitch, because the centre of gravity is behind the neutral "
                 "point. Move the centre of gravity forward.")
            )

    top = max(points, key=lambda p: p.CL)
    peaked = top is not points[-1]
    v_stall = level_speed(aircraft, ref, air, top.CL)
    out.stall = Stall(top.CL, top.alpha, v_stall, peaked)
    if not peaked:
        res.warnings.append(
            ("The lift was still rising at %g°. The aircraft stalls at a higher angle, "
             "so its stall speed is a little lower.") % top.alpha
        )

    flying = [p for p in level(dense, aircraft, ref, air) if p.alpha <= top.alpha]
    res.trim_neutral = trim_neutral(flying, aircraft, ref, air)
    if res.trim_neutral is None:
        res.warnings.append(
            ("With the controls neutral, the aircraft does not trim at positive lift "
             "within the angles run. It needs up elevon, more reflex, or a centre of "
             "gravity further forward.")
        )
    res.best_glide, res.least_sink = glide(flying)
    lo, hi = flying[0].alpha, flying[-1].alpha
    for p, what in ((res.best_glide, "Best glide"), (res.least_sink, "Slowest sink")):
        if p is not None and p.alpha in (lo, hi):
            res.warnings.append(("%s is at the edge of the angles run (%g°). Run a wider "
                                 "range of angles.") % (what, p.alpha))

    if pitch is not None:
        res.control_power["pitch"] = pitch
        if math.isfinite(v_stall):
            last = top_speed or 2.65 * v_stall
            for i in range(12):
                v = v_stall + (last - v_stall) * i / 11.0
                cl = 2.0 * mass.weight / (air.density * ref.area * v * v)
                got = trim_at(flying, pitch, cl)
                if got is not None:
                    al, d = got
                    res.trim_curve.append(Trim(al, v, cl, _at(flying, al, "CD"), d))
    if speed:
        cl = 2.0 * mass.weight / (air.density * ref.area * speed * speed)
        if pitch is not None:
            got = trim_at(flying, pitch, cl)
            if got is not None:
                res.cruise = Trim(got[0], speed, cl, _at(flying, got[0], "CD"), got[1])
            else:
                res.warnings.append(("The aircraft cannot be trimmed at %.1f m/s within "
                                     "the angles run.") % speed)
        else:
            res.warnings.append(
                ("Trimming at %.1f m/s needs the elevon power. Run the quick analysis "
                 "with elevons.") % speed
            )
    elif res.trim_neutral is not None:
        res.cruise = res.trim_neutral

    flyable = [p for p in flying if p.CL > 0.0 and p.speed > 0.0]
    out.curves = {
        "lift": [[p.alpha, p.CL] for p in dense],
        "moment": [[p.alpha, p.Cm] for p in dense],
        "drag_polar": [[p.CD, p.CL] for p in dense],
        "sink": [[p.speed, p.speed * p.CD / p.CL] for p in flyable],
        "glide_ratio": [[p.speed, p.CL / p.CD] for p in flyable if p.CD > 0.0],
    }
    return out


def _at(points: Sequence[PolarPoint], alpha: float, attr: str) -> float:
    xs = [p.alpha for p in points]
    ys = [getattr(p, attr) for p in points]
    return pchip(xs, ys, alpha, smooth_slopes(xs, ys) if len(xs) > 2 else None)


def agreement(tunnel: TunnelFlight, quick: FlightResults) -> Dict[str, Optional[float]]:
    """How the wind tunnel and the quick engine agree, on the same weight
    and centre of gravity: the neutral points apart in % of the mean
    chord (tunnel minus quick), the tunnel's lift slope over the quick
    engine's (its polar's, over the same angles), and the neutral trims'
    angles apart (degrees)."""
    t, ref = tunnel.flight, tunnel.flight.reference
    out: Dict[str, Optional[float]] = {"neutral_point": None, "lift_slope": None, "trim_angle": None}
    if t.neutral_point is not None and quick.neutral_point is not None:
        out["neutral_point"] = 100.0 * (t.neutral_point - quick.neutral_point) / ref.chord
    if tunnel.lift_slope and tunnel.linear and quick.polar:
        lo, hi = min(tunnel.linear), max(tunnel.linear)
        pts = [p for p in quick.polar if lo - 1e-9 <= p.alpha <= hi + 1e-9] or quick.polar
        if len(pts) >= 2:
            _, b = fit([p.alpha for p in pts], [p.CL for p in pts])
            if b > 0.0:
                out["lift_slope"] = tunnel.lift_slope / math.degrees(b)
    if t.trim_neutral is not None and quick.trim_neutral is not None:
        out["trim_angle"] = t.trim_neutral.alpha - quick.trim_neutral.alpha
    return out
