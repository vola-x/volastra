"""A flight analysis: which cases to ask an engine for, and what their
results mean to someone designing an aircraft.

Responsibilities: ``Request`` (what the user asks), ``analyse`` (runs
an engine in two passes and assembles ``FlightResults``), and the
arithmetic on polars that is the same for every engine: the neutral
point and static margin, trim with the controls neutral, control power,
the pitch input to trim at each speed, the glide (best glide, least
sink), the roll rate, and the flight modes (``modes``).

The two passes:

1. The polar the user reads (level flight: each angle at the speed
   where lift equals weight, viscous, so every section is at its own
   Reynolds number; or every angle at one speed); a sweep at one speed
   without profile drag, for the neutral point (the slope of the moment
   against lift at a constant speed, as the static margin means it; a
   level polar's slope would also hold its changes of Reynolds number)
   and as the base for control power; and one each way per pilot input
   (pitch, roll): control power is a matter of lift, and these cost a
   second each.
2. Stability at the cruise point, trimmed with the pitch input it needs
   there (from pass 1): the engine's derivatives, from which the modes
   are computed here with the polar's drag.

Cruise: the speed the user gives; else where it trims with the controls
neutral, when that is a flying speed; else best glide.

Two engines: pass 2 may run on another engine than pass 1
(``stability``): AVL for the derivatives (the reference there), flow5
for the polars, glide and profile drag (better there; its yaw derivatives are wrong). The polar's profile drag
along each wing near cruise then goes to the stability engine
(``StabilityCase.section_drag``), and the modes take the polar's drag.
``default_engines`` picks them; ``FlightResults.computed_by`` says who
computed what, and ``rough_modes`` which modes are only rough and why.
"""

from __future__ import annotations

import math
import threading
import time
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Sequence, Tuple

import wire
from flow.foam import Cancelled

from .engine import DETAILS, Engine, OnEvent, PolarCase, PolarResult, StabilityCase, StabilityResult, drag_at
from .model import INPUTS, Air, Aircraft, Derivatives, Mode, PolarPoint, Reference, SpanLoad, Trim
from .modes import flight_modes
from .planform import reference


@dataclass
class Request:
    """What to analyse.

    ``alphas``: the angles of the polar (degrees). ``level``: each angle
    in level flight at the aircraft's weight (the glide polar); off, all
    at ``speed``. ``speed``: the cruise speed (m/s) where trim and
    stability are evaluated (None: see the module header). ``viscous``:
    profile drag from the sections. ``control_step``: degrees each way
    for control power. ``travel``: the controls' full deflection
    (degrees), for the roll rate at full stick. ``stability``: pass 2.
    ``top_speed``: the trim curve goes up to it (m/s; None: two and a
    half times the slowest it can fly in the polar). ``detail``:
    "quick" or "careful", the engine's mesh (the design's Detail).
    """

    alphas: List[float] = field(default_factory=lambda: [float(a) for a in range(-2, 13)])
    air: Air = field(default_factory=Air)
    level: bool = True
    speed: Optional[float] = None
    viscous: bool = True
    control_step: float = 5.0
    travel: float = 15.0
    stability: bool = True
    top_speed: Optional[float] = None
    detail: str = "quick"

    def to_json(self) -> dict:
        return {
            "alphas": list(self.alphas),
            "air": self.air.to_json(),
            "level": self.level,
            "speed": self.speed,
            "viscous": self.viscous,
            "control_step": self.control_step,
            "travel": self.travel,
            "stability": self.stability,
            "top_speed": self.top_speed,
            "detail": self.detail,
        }

    @staticmethod
    def from_json(d: dict) -> "Request":
        return Request(
            [float(a) for a in d.get("alphas", range(-2, 13))],
            Air.from_json(d.get("air", {})),
            bool(d.get("level", True)),
            float(d["speed"]) if d.get("speed") else None,
            bool(d.get("viscous", True)),
            float(d.get("control_step", 5.0)),
            float(d.get("travel", 15.0)),
            bool(d.get("stability", True)),
            float(d["top_speed"]) if d.get("top_speed") else None,
            str(d.get("detail", "quick")),
        )


@dataclass
class ControlPower:
    """What one pilot input does, per degree: lift, pitching, rolling and
    yawing moment coefficients (about the CG)."""

    CL: float = 0.0
    Cm: float = 0.0
    Cl: float = 0.0
    Cn: float = 0.0

    def to_json(self) -> dict:
        return dict(self.__dict__)


@dataclass
class FlightResults:
    """Everything a flight analysis found; positions in aircraft axes
    (m), see ``model``. ``static_margin`` as a fraction of the mean chord
    (0.1 is 10%). ``trim_curve``: the pitch input to fly level at each
    speed. ``modes`` computed here; ``engine_eigenvalues`` the engine's,
    for comparison. ``roll_rate`` degrees per second at cruise with the
    roll input at full travel. ``warnings`` in plain words.

    ``engine`` and ``version`` are the polars' engine; ``stability_engine``
    and ``stability_version`` pass 2's (the same unless another was
    given). ``stability_trim``: the point the derivatives and the modes
    are at (the stability engine's own trim at the cruise speed: its
    angle and pitch input may differ a little from ``cruise``, which is
    the polars' engine's). ``computed_by``: who computed what, in plain
    words, for the run's details. ``rough_modes``: the modes that are only rough, by
    name, each with why in plain words."""

    engine: str
    version: str
    reference: Reference
    level: bool
    polar: List[PolarPoint] = field(default_factory=list)
    neutral_point: Optional[float] = None
    engine_neutral_point: Optional[float] = None
    static_margin: Optional[float] = None
    trim_neutral: Optional[Trim] = None
    control_power: Dict[str, ControlPower] = field(default_factory=dict)
    trim_curve: List[Trim] = field(default_factory=list)
    cruise: Optional[Trim] = None
    best_glide: Optional[PolarPoint] = None
    least_sink: Optional[PolarPoint] = None
    derivatives: Optional[Derivatives] = None
    modes: List[Mode] = field(default_factory=list)
    engine_eigenvalues: List[complex] = field(default_factory=list)
    roll_rate: Optional[float] = None
    span_load: List[SpanLoad] = field(default_factory=list)
    warnings: List[str] = field(default_factory=list)
    seconds: float = 0.0
    stability_engine: str = ""
    stability_version: str = ""
    stability_trim: Optional[Trim] = None
    computed_by: List[str] = field(default_factory=list)
    rough_modes: Dict[str, str] = field(default_factory=dict)

    def mode(self, name: str) -> Optional[Mode]:
        for m in self.modes:
            if m.name == name:
                return m
        return None

    def to_json(self) -> dict:
        def opt(v):
            return v.to_json() if v is not None else None

        return {
            "engine": self.engine,
            "version": self.version,
            "reference": self.reference.to_json(),
            "level": self.level,
            "polar": [p.to_json() for p in self.polar],
            "neutral_point": self.neutral_point,
            "engine_neutral_point": self.engine_neutral_point,
            "static_margin": self.static_margin,
            "trim_neutral": opt(self.trim_neutral),
            "control_power": {k: v.to_json() for k, v in self.control_power.items()},
            "trim_curve": [t.to_json() for t in self.trim_curve],
            "cruise": opt(self.cruise),
            "best_glide": opt(self.best_glide),
            "least_sink": opt(self.least_sink),
            "derivatives": opt(self.derivatives),
            "modes": [m.to_json() for m in self.modes],
            "engine_eigenvalues": [[z.real, z.imag] for z in self.engine_eigenvalues],
            "roll_rate": self.roll_rate,
            "span_load": [s.to_json() for s in self.span_load],
            "warnings": list(self.warnings),
            "seconds": self.seconds,
            "stability_engine": self.stability_engine,
            "stability_version": self.stability_version,
            "stability_trim": opt(self.stability_trim),
            "computed_by": list(self.computed_by),
            "rough_modes": dict(self.rough_modes),
        }

    @staticmethod
    def from_json(d: dict) -> "FlightResults":
        def opt(cls, v):
            return cls.from_json(v) if v else None

        return FlightResults(
            engine=d["engine"],
            version=d.get("version", ""),
            reference=Reference.from_json(d["reference"]),
            level=bool(d.get("level", True)),
            polar=[PolarPoint.from_json(p) for p in d.get("polar", [])],
            neutral_point=d.get("neutral_point"),
            engine_neutral_point=d.get("engine_neutral_point"),
            static_margin=d.get("static_margin"),
            trim_neutral=opt(Trim, d.get("trim_neutral")),
            control_power={k: ControlPower(**v) for k, v in d.get("control_power", {}).items()},
            trim_curve=[Trim.from_json(t) for t in d.get("trim_curve", [])],
            cruise=opt(Trim, d.get("cruise")),
            best_glide=opt(PolarPoint, d.get("best_glide")),
            least_sink=opt(PolarPoint, d.get("least_sink")),
            derivatives=opt(Derivatives, d.get("derivatives")),
            modes=[Mode.from_json(m) for m in d.get("modes", [])],
            engine_eigenvalues=[complex(a, b) for a, b in d.get("engine_eigenvalues", [])],
            roll_rate=d.get("roll_rate"),
            span_load=[SpanLoad.from_json(s) for s in d.get("span_load", [])],
            warnings=list(d.get("warnings", [])),
            seconds=float(d.get("seconds", 0.0)),
            stability_engine=str(d.get("stability_engine", "")),
            stability_version=str(d.get("stability_version", "")),
            stability_trim=opt(Trim, d.get("stability_trim")),
            computed_by=[str(v) for v in d.get("computed_by", [])],
            rough_modes={str(k): str(v) for k, v in d.get("rough_modes", {}).items()},
        )


# --------------------------------------------------------------- arithmetic


def level_speed(aircraft: Aircraft, ref: Reference, air: Air, cl: float) -> float:
    """The speed (m/s) where lift at ``cl`` equals the weight."""
    if aircraft.mass is None or cl <= 0.0:
        return float("inf")
    return math.sqrt(2.0 * aircraft.mass.weight / (air.density * ref.area * cl))


def fit(xs: Sequence[float], ys: Sequence[float]) -> Tuple[float, float]:
    """Least-squares line y = a + b x: (a, b)."""
    n = len(xs)
    if n < 2:
        raise ValueError("a line needs two points")
    mx, my = sum(xs) / n, sum(ys) / n
    sxx = sum((x - mx) ** 2 for x in xs)
    if sxx <= 0.0:
        raise ValueError("the points do not spread")
    b = sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / sxx
    return my - b * mx, b


def neutral_point(points: Sequence[PolarPoint], ref: Reference, cg_x: float) -> Optional[float]:
    """Where the pitching moment does not change with lift: from the
    polar's moment about the CG against its lift, dCm/dCL = (x_cg -
    x_np) / c. None with too few points."""
    pts = [p for p in points if abs(p.CL) < 2.0]
    if len(pts) < 2:
        return None
    try:
        _, slope = fit([p.CL for p in pts], [p.Cm for p in pts])
    except ValueError:
        return None
    return cg_x - slope * ref.chord


def _interp(points: Sequence[PolarPoint], alpha: float, attr: str) -> float:
    pts = sorted(points, key=lambda p: p.alpha)
    if alpha <= pts[0].alpha:
        a, b = pts[0], pts[1]
    elif alpha >= pts[-1].alpha:
        a, b = pts[-2], pts[-1]
    else:
        for a, b in zip(pts, pts[1:]):
            if a.alpha <= alpha <= b.alpha:
                break
    t = (alpha - a.alpha) / (b.alpha - a.alpha) if b.alpha != a.alpha else 0.0
    return getattr(a, attr) + t * (getattr(b, attr) - getattr(a, attr))


def drag_at_lift(points: Sequence[PolarPoint], cl: float) -> float:
    """The polar's drag where its lift is ``cl`` (straight between the
    points either side, below the greatest lift): a trimmed point's
    drag. At the trimmed angle instead, the polar (controls neutral) has
    more lift than the trim, and so more induced drag."""
    pts = sorted(points, key=lambda p: p.alpha)
    top = max(range(len(pts)), key=lambda i: pts[i].CL)
    pts = pts[: top + 1]
    if len(pts) < 2:
        return pts[0].CD if pts else 0.0
    if cl <= pts[0].CL:
        a, b = pts[0], pts[1]
    elif cl >= pts[-1].CL:
        a, b = pts[-2], pts[-1]
    else:
        a, b = next((p, q) for p, q in zip(pts, pts[1:]) if p.CL <= cl <= q.CL)
    t = (cl - a.CL) / (b.CL - a.CL) if b.CL != a.CL else 0.0
    return a.CD + t * (b.CD - a.CD)


def trim_neutral(points: Sequence[PolarPoint], aircraft: Aircraft, ref: Reference, air: Air) -> Optional[Trim]:
    """Where the moment about the CG crosses zero at positive lift with
    the controls neutral, and the speed it flies there."""
    pts = sorted(points, key=lambda p: p.alpha)
    for a, b in zip(pts, pts[1:]):
        if (a.Cm >= 0.0 >= b.Cm or a.Cm <= 0.0 <= b.Cm) and a.Cm != b.Cm:
            t = a.Cm / (a.Cm - b.Cm)
            cl = a.CL + t * (b.CL - a.CL)
            if cl <= 0.0:
                continue
            cd = a.CD + t * (b.CD - a.CD)
            alpha = a.alpha + t * (b.alpha - a.alpha)
            return Trim(alpha, level_speed(aircraft, ref, air, cl), cl, cd, 0.0)
    return None


def control_power(base: PolarResult, plus: PolarResult, minus: PolarResult, step: float) -> ControlPower:
    """Per degree, central differences at each common angle, averaged."""
    out = {"CL": [], "Cm": [], "Cl": [], "Cn": []}  # type: Dict[str, List[float]]
    by_p = {round(p.alpha, 4): p for p in plus.points}
    by_m = {round(p.alpha, 4): p for p in minus.points}
    for p in base.points:
        k = round(p.alpha, 4)
        if k in by_p and k in by_m:
            for attr in out:
                out[attr].append((getattr(by_p[k], attr) - getattr(by_m[k], attr)) / (2.0 * step))
    return ControlPower(**{k: (sum(v) / len(v) if v else 0.0) for k, v in out.items()})


def trim_at(points: Sequence[PolarPoint], pitch: ControlPower, cl_needed: float) -> Optional[Tuple[float, float]]:
    """(alpha, pitch input) to fly at ``cl_needed`` with no moment about
    the CG: the polar's lift and moment, plus the pitch input's power
    times the input (linear in the input). None outside the polar."""
    if abs(pitch.Cm) < 1e-9:
        return None
    pts = sorted(points, key=lambda p: p.alpha)

    def residual(alpha: float) -> Tuple[float, float]:
        d = -_interp(pts, alpha, "Cm") / pitch.Cm
        return _interp(pts, alpha, "CL") + pitch.CL * d - cl_needed, d

    lo, hi = pts[0].alpha, pts[-1].alpha
    rlo, _ = residual(lo)
    rhi, _ = residual(hi)
    if rlo * rhi > 0.0:
        return None
    for _ in range(60):
        mid = 0.5 * (lo + hi)
        r, _ = residual(mid)
        if (r > 0) == (rhi > 0):
            hi, rhi = mid, r
        else:
            lo, rlo = mid, r
    alpha = 0.5 * (lo + hi)
    return alpha, residual(alpha)[1]


def hold_lift(points: Sequence[PolarPoint], aircraft: Aircraft, ref: Reference, air: Air,
              speed: float) -> Optional[Trim]:
    """Level flight at ``speed`` with nothing to trim with: the polar's
    angle that gives the lift and its drag there, the moment left as it
    is (``StabilityCase.hold_lift``). None outside the polar."""
    if aircraft.mass is None or speed <= 0.0:
        return None
    cl = 2.0 * aircraft.mass.weight / (air.density * ref.area * speed ** 2)
    pts = sorted(points, key=lambda p: p.alpha)
    for a, b in zip(pts, pts[1:]):
        if a.CL <= cl <= b.CL and b.CL > a.CL:
            t = (cl - a.CL) / (b.CL - a.CL)
            return Trim(a.alpha + t * (b.alpha - a.alpha), speed, cl, drag_at_lift(points, cl), 0.0)
    return None


def glide(points: Sequence[PolarPoint]) -> Tuple[Optional[PolarPoint], Optional[PolarPoint]]:
    """(best glide, least sink) of a level-flight polar: the greatest
    CL/CD, and the least V CD/CL."""
    flying = [p for p in points if p.CL > 0.0 and p.CD > 0.0 and p.speed > 0.0]
    if not flying:
        return None, None
    best = max(flying, key=lambda p: p.CL / p.CD)
    sink = min(flying, key=lambda p: p.speed * p.CD / p.CL)
    return best, sink


def _cd_alpha(points: Sequence[PolarPoint], alpha: float) -> float:
    """dCD/dalpha per radian at ``alpha`` from the polar."""
    pts = sorted(points, key=lambda p: p.alpha)
    if len(pts) < 2:
        return 0.0
    h = 0.5
    return (_interp(pts, alpha + h, "CD") - _interp(pts, alpha - h, "CD")) / math.radians(2 * h)


def section_drag(polar: PolarResult, alpha: float) -> Dict[str, List[Tuple[float, float]]]:
    """Each wing's profile drag along its span at ``alpha`` from a polar's
    lift along the span (straight between the angles either side), as
    ``StabilityCase.section_drag`` wants it. Empty without profile drag."""
    angles = sorted(polar.span_loads)
    if not angles:
        return {}
    lo = max((a for a in angles if a <= alpha), default=angles[0])
    hi = min((a for a in angles if a >= alpha), default=angles[-1])
    t = (alpha - lo) / (hi - lo) if hi > lo else 0.0
    out: Dict[str, List[Tuple[float, float]]] = {}
    for low in polar.span_loads[lo]:
        high = next((h for h in polar.span_loads[hi] if h.wing == low.wing), low)
        other = list(zip(high.y, high.cd_profile))
        pairs = []
        for y, cd in zip(low.y, low.cd_profile):
            up = drag_at(other, y)
            pairs.append((y, cd + t * ((up if up is not None else cd) - cd)))
        if any(cd > 0.0 for _, cd in pairs):
            out[low.wing] = pairs
    return out


def _who(engine: Engine) -> str:
    """An engine in a run's details: the program and its version, or the
    host's own estimate (``wire.APP``, the name a user reads)."""
    if engine.name == "lattice":
        return "%s's built-in estimate" % wire.APP
    return ("%s %s" % (engine.name, engine.version)).strip()


def default_engines() -> Tuple[Engine, Engine]:
    """The engines a quick flight analysis uses on this computer: flow5
    for the polars (else the built-in lattice) and AVL for the stability
    (else the built-in lattice, the same one when it does both)."""
    from .avl import AVL
    from .flow5 import Flow5
    from .lattice import Lattice

    lattice = Lattice()
    polars: Engine = Flow5.locate() or lattice
    stability: Engine = AVL.locate() or lattice
    return polars, stability


# ------------------------------------------------------------------ analyse


def _inputs(aircraft: Aircraft) -> List[str]:
    used = []
    for k in INPUTS:
        if any(abs(c.mix.get(k, 0.0)) > 0 for c in aircraft.controls):
            used.append(k)
    return used


CONTROL_ALPHAS = [0.0, 4.0, 8.0]


def analyse(
    engine: Engine,
    aircraft: Aircraft,
    request: Request,
    workdir: str,
    on_event: Optional[OnEvent] = None,
    cancel: Optional[threading.Event] = None,
    stability: Optional[Engine] = None,
) -> FlightResults:
    """Run ``request`` on ``engine``, pass 2 on ``stability`` when given;
    see the module header."""
    t0 = time.monotonic()
    aircraft.check()
    ref = aircraft.reference or reference(aircraft)
    air = request.air
    stab = stability or engine
    warnings: List[str] = list(engine.limitations(aircraft))
    if stab is not engine:
        warnings += [w for w in stab.stability_limitations(aircraft) if w not in warnings]
    level = request.level and aircraft.mass is not None
    if request.level and aircraft.mass is None:
        warnings.append(("Without a weight, the polar is calculated at one speed only, "
                         "and there are no trim or stability results."))
    speed_fixed = request.speed or 15.0
    inputs = _inputs(aircraft)
    ctrl_speed = request.speed or 15.0

    def stage(name: str, lo: float, hi: float):
        if on_event is None:
            return None
        return lambda _s, f: on_event(name, lo + (hi - lo) * f)

    # ---- pass 1
    if request.detail not in DETAILS:
        raise ValueError("detail is quick or careful")
    detail = request.detail
    cases = [
        PolarCase("polar", list(request.alphas), None if level else speed_fixed, {}, 0.0, request.viscous, detail),
        # lift and moment at one speed, no profile drag: the neutral
        # point, and the base for control power
        PolarCase("lift", CONTROL_ALPHAS, ctrl_speed, {}, 0.0, False, detail),
    ]
    if inputs:
        for k in inputs:
            for sign, tag in ((1.0, "+"), (-1.0, "-")):
                step = {k: sign * request.control_step}
                cases.append(PolarCase(k + tag, CONTROL_ALPHAS, ctrl_speed, step, 0.0, False, detail))
    first = engine.run(aircraft, air, cases, workdir, stage("Polars", 0.0, 0.7), cancel)
    polar: PolarResult = first["polar"]  # type: ignore[assignment]
    res = FlightResults(engine.name, engine.version, ref, level, polar.points)
    res.warnings = warnings
    res.stability_engine, res.stability_version = stab.name, stab.version
    if stab is engine:
        res.computed_by = ["Everything: %s." % _who(engine)]
    else:
        res.computed_by = ["Polars, trim, control power and glide calculated by %s." % _who(engine)]
    res.engine_neutral_point = polar.neutral_point
    if polar.error:
        res.warnings.append("The polar could not be calculated: %s" % polar.error)
    wing_filled = [a for a in polar.filled if a not in polar.filled_fins]
    if wing_filled:
        res.warnings.append(
            ("At %s, XFoil could not solve every strip of the wing, so the profile drag "
             "there is estimated from the angles that were solved. The lift and the "
             "moments come from flow5.") % ", ".join("%g°" % a for a in wing_filled))
    if polar.filled_fins:
        res.warnings.append(
            ("At %s, XFoil could not solve the fins, so their profile drag is estimated "
             "as that of a flat plate. The lift and the moments come from flow5.")
            % ", ".join("%g°" % a for a in polar.filled_fins))
    if polar.skipped:
        res.warnings.append(
            ("Some angles could not be solved: %s." % polar.skipped_why) if polar.skipped_why else
            "Some angles could not be solved: %s" % ", ".join("%g" % a for a in polar.skipped))
    for k in inputs:
        b, p, m = first.get("lift"), first.get(k + "+"), first.get(k + "-")
        trio = (b, p, m)
        if all(isinstance(x, PolarResult) and not x.error for x in trio):
            res.control_power[k] = control_power(b, p, m, request.control_step)  # type: ignore[arg-type]
    if len(res.polar) == 1:
        # flow5 drops every angle where XFoil fails on one strip: on a wing
        # it cannot converge on, a single angle may come back, and trim, glide and the neutral point all
        # need a slope
        res.warnings.append(
            ("Only one angle of the polar could be solved. Trim, glide and stability "
             "need at least two.")
        )
    if len(res.polar) < 2 or aircraft.mass is None:
        res.seconds = time.monotonic() - t0
        return res

    cg_x = aircraft.mass.cg[0]
    lift = first.get("lift")
    lift_ok = isinstance(lift, PolarResult) and not lift.error and len(lift.points) >= 2
    lift_points = lift.points if lift_ok else res.polar  # type: ignore[union-attr]
    res.neutral_point = neutral_point(lift_points, ref, cg_x)
    if res.neutral_point is not None:
        res.static_margin = (res.neutral_point - cg_x) / ref.chord
        if res.static_margin <= 0.0:
            res.warnings.append(
                ("Unstable in pitch, because the centre of gravity is behind the neutral "
                 "point. Move the centre of gravity forward.")
            )
    res.trim_neutral = trim_neutral(res.polar, aircraft, ref, air)
    if level:
        res.best_glide, res.least_sink = glide(res.polar)

    # pitch input to trim against speed
    pitch = res.control_power.get("pitch")
    cl_top = max(p.CL for p in res.polar)
    v_lo = level_speed(aircraft, ref, air, cl_top) if cl_top > 0 else 5.0
    if pitch is not None and math.isfinite(v_lo):
        top = request.top_speed or 2.65 * v_lo
        for i in range(12):
            v = v_lo + (top - v_lo) * i / 11.0
            cl = 2.0 * aircraft.mass.weight / (air.density * ref.area * v * v)
            got = trim_at(res.polar, pitch, cl)
            if got is not None:
                a, d = got
                cd = drag_at_lift(res.polar, cl)
                res.trim_curve.append(Trim(a, v, cl, cd, d))

    # cruise: the user's speed, else the neutral trim, else best glide
    cruise_speed = request.speed
    if cruise_speed is None and res.trim_neutral is not None and res.trim_neutral.speed < 4.0 * v_lo:
        cruise_speed = res.trim_neutral.speed
    if cruise_speed is None and res.best_glide is not None:
        cruise_speed = res.best_glide.speed
    if not aircraft.controls:
        # nothing to trim with: say what that leaves
        # out, and take the stability at cruise as if it were trimmed
        res.warnings.append(
            ("No body has the Control surface role, so the elevon power, elevon trim and "
             "roll rate cannot be calculated.%s")
            % ((" The aircraft does not trim at positive lift by itself. It needs up "
                "elevon, more reflex, or a centre of gravity further forward.") if res.trim_neutral is None else ""))
    elif res.trim_neutral is None:
        res.warnings.append(
            ("With the controls neutral, the aircraft does not trim at positive lift. It "
             "needs up elevon, more reflex, or a centre of gravity further forward.")
        )
    pitch_input = 0.0
    held: Optional[Trim] = None
    if cruise_speed and pitch is not None:
        cl = 2.0 * aircraft.mass.weight / (air.density * ref.area * cruise_speed ** 2)
        got = trim_at(res.polar, pitch, cl)
        if got is not None:
            a, pitch_input = got
            res.cruise = Trim(a, cruise_speed, cl, drag_at_lift(res.polar, cl), pitch_input)
        else:
            res.warnings.append(("The aircraft cannot be trimmed at %.1f m/s within the "
                                 "angles analysed.") % cruise_speed)
    elif cruise_speed and res.trim_neutral is not None:
        res.cruise = res.trim_neutral
    elif cruise_speed and not aircraft.controls:
        held = hold_lift(res.polar, aircraft, ref, air, cruise_speed)
        if held is not None:
            res.warnings.append(
                ("The stability and flight modes are calculated at %.1f m/s, with the "
                 "wing at %.1f°, as if the aircraft were trimmed there. Without control "
                 "surfaces, it would not stay at that speed.") % (held.speed, held.alpha))

    # ---- pass 2
    point = res.cruise or held
    if request.stability and point is not None:
        if cancel is not None and cancel.is_set():
            raise Cancelled()
        trim_inputs = {"pitch": pitch_input} if abs(pitch_input) > 1e-6 else {}
        drag: Dict[str, List[Tuple[float, float]]] = {}
        separate = stab is not engine
        # a second engine trims itself at the cruise speed, so that its
        # derivatives are where the first engine's trim is; with nothing to
        # trim with, every engine holds the lift there
        at_speed = point.speed if separate or held is not None else None
        if separate and request.viscous and engine.profile_drag:
            # the polar's profile drag near cruise, for the derivatives
            drag = section_drag(polar, point.alpha)
        second = stab.run(
            aircraft,
            air,
            [StabilityCase("stability", trim_inputs, request.viscous, detail, drag, at_speed,
                           hold_lift=held is not None)],
            workdir,
            stage("Stability", 0.7, 1.0),
            cancel,
        )
        if separate:
            res.computed_by.append(
                "Stability and flight modes calculated by %s%s."
                % (_who(stab), (", with the profile drag from %s" % engine.name) if drag else "")
            )
        st: StabilityResult = second["stability"]  # type: ignore[assignment]
        if st.error or st.trim is None or st.derivatives is None:
            res.warnings.append("Stability could not be computed: %s" % (st.error or "no trimmed point"))
        else:
            res.derivatives = st.derivatives
            res.engine_eigenvalues = st.eigenvalues
            res.span_load = st.span_loads
            for k, cp in res.control_power.items():
                rad = 180.0 / math.pi
                res.derivatives.controls[k] = {
                    "CL": cp.CL * rad, "Cm": cp.Cm * rad, "Cl": cp.Cl * rad, "Cn": cp.Cn * rad
                }
            # the engine's trim; its drag there (at that speed, the
            # controls set) when it computed the polar's profile drag
            # too, else the polar's at cruise: the speed derivatives need
            # the whole drag
            own = not separate and stab.profile_drag and request.viscous and st.trim.CD > 0.0
            if own:
                cd = st.trim.CD
            elif separate:
                cd = point.CD
            else:
                cd = drag_at_lift(res.polar, st.trim.CL)
            pitch_here = st.trim.pitch if separate else pitch_input
            trim = Trim(st.trim.alpha, st.trim.speed, st.trim.CL, cd, pitch_here)
            if not res.derivatives.values.get("CD_a"):
                # at one speed: a level polar's drag also changes with
                # its speed (Reynolds number) from angle to angle
                at = point.alpha if separate else st.trim.alpha
                res.derivatives.values["CD_a"] = _cd_alpha(lift_points, at)
            if st.neutral_point is not None:
                res.engine_neutral_point = st.neutral_point
            res.stability_trim = trim
            if not separate and held is None:
                res.cruise = trim
            modes = flight_modes(res.derivatives, aircraft.mass, ref, air, trim)
            if modes is None:
                res.warnings.append(("The flight modes could not be calculated, because "
                                     "the inertia is not known."))
            else:
                res.modes = modes
                names = {m.name for m in modes}
                res.rough_modes = {k: v for k, v in stab.rough_modes(aircraft).items() if k in names}
            roll = res.control_power.get("roll")
            if roll is not None and res.derivatives["Cl_p"] < 0.0:
                pb2v = -roll.Cl * request.travel / res.derivatives["Cl_p"]
                res.roll_rate = math.degrees(pb2v * 2.0 * trim.speed / ref.span)
    if on_event:
        on_event("Done", 1.0)
    res.seconds = time.monotonic() - t0
    return res
