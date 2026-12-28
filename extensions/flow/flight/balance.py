"""Weight and balance: where the centre of gravity is against the neutral
point, and where to put it.

Responsibilities: ``mass_properties`` (the part's weight as the app
gives it, ``part.mass`` read by ``mass.py``, into the flight package's
``MassProperties``: aircraft axes, the inertia turned with them; typed
weight and CG over the computed ones, as the design's faint values),
``Balance`` (the static margin, its band and verdict, the centre of
gravity to aim for, Cautious / All-round / Lively, and every position as
builders measure it: millimetres behind the root's leading edge and %
of the mean chord, with points in the part's frame for the view's
markers), and ``quick_balance`` (the neutral point from the quick
engine's lattice in under a second, ``analysis.neutral_point`` on a
sweep at one speed). ``Balance.with_cg`` is instant: a CG dragged along
the root moves the margin live.

The aims (after fwcg's "beginners / allround / experts", on the computed neutral point): Cautious 15%, All-round 10%,
Lively 5% static margin. The bands: unstable at 0 or less, low under 5%,
good from 5 to 15%, high (nose-heavy) over 15%.

Units: the flight package's (aircraft axes, metres, kilograms) inside;
``to_json`` gives what the screens show: millimetres, % and points in
the part's frame (mm).

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import math
import tempfile
from dataclasses import dataclass, replace
from typing import Any, List, Optional, Sequence, Tuple

from .analysis import fit, neutral_point
from .engine import Engine, PolarCase, PolarResult
from .model import Air, Aircraft, MassProperties, Reference, Vec3
from .planform import aircraft_to_part, part_to_aircraft, reference

AIMS = (("cautious", "Cautious", 0.15), ("allround", "All-round", 0.10), ("lively", "Lively", 0.05))
LOW = 0.05
HIGH = 0.15
# the angles and speed of the quick engine's sweep for the neutral point,
# as the quick analysis's (analysis.CONTROL_ALPHAS)
ALPHAS = [0.0, 4.0, 8.0]
SPEED = 15.0


def _rotation(direction: str) -> List[List[float]]:
    """The part's frame to aircraft axes (``geometry.Frame``'s quarter
    turn about Z) as a matrix."""
    from flow.geometry import Frame

    frame = Frame(direction)
    cols = [frame.vector_to_canonical(e) for e in ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0))]
    return [[float(cols[j][i]) for j in range(3)] for i in range(3)]


def mass_properties(
    part_mass: Any,
    direction: str,
    mass: Optional[float] = None,
    cg: Optional[Sequence[float]] = None,
) -> MassProperties:
    """``part_mass`` (``mass.PartMass``: kg, the CG in the part's frame in
    mm, the inertia tensor about it in kg m^2 along the part's axes, its
    products minus integral x y dm) in aircraft axes. ``mass`` (kg) and
    ``cg`` (the part's frame, mm) typed by the user replace the computed
    ones (a builder weighs the real thing): the inertia is then scaled by
    the weights' ratio and kept about the computed centre (a payload's
    place is not known). Raises ValueError when nothing weighs and
    nothing is typed."""
    total = float(mass) if mass else float(getattr(part_mass, "mass", 0.0) or 0.0)
    centre = list(cg) if cg is not None else getattr(part_mass, "centre", None)
    if not total > 0.0 or centre is None:
        raise ValueError(("The part does not have a weight. Give its bodies materials, "
                          "or type the weight and CG."))
    tensor = getattr(part_mass, "inertia", None)
    inertia = (0.0, 0.0, 0.0, 0.0)
    if tensor is not None:
        r = _rotation(direction)
        t = [[sum(r[i][k] * tensor[k][l] * r[j][l] for k in range(3) for l in range(3)) for j in range(3)]
             for i in range(3)]
        scale = total / part_mass.mass if part_mass.mass else 1.0
        # the model's Ixz is integral x z dm: minus the tensor's product
        inertia = (t[0][0] * scale, t[1][1] * scale, t[2][2] * scale, -t[0][2] * scale)
    return MassProperties(total, part_to_aircraft(centre, direction), inertia)


def root_leading_edge(aircraft: Aircraft) -> Vec3:
    """The datum builders measure from: the main wing's root station's
    leading edge (aircraft axes, m)."""
    mains = [w for w in aircraft.wings if w.kind == "main"] or aircraft.wings[:1]
    if not mains:
        raise ValueError("an aircraft needs a wing")
    return mains[0].stations[0].leading_edge


def band(margin: Optional[float]) -> str:
    """"unstable", "low", "good" or "high" (the band: red,
    amber, green, amber)."""
    if margin is None:
        return "unknown"
    if margin <= 0.0:
        return "unstable"
    if margin < LOW:
        return "low"
    if margin <= HIGH:
        return "good"
    return "high"


VERDICTS = {
    "unstable": "Unstable: move the CG forward",
    "low": "Barely stable: twitchy in pitch",
    "good": "Stable",
    "high": "Very stable: nose-heavy, and needs more up elevon",
    "unknown": "",
}


@dataclass
class Balance:
    """The aircraft's balance (aircraft axes, m): its reference (area,
    span, mean chord and the mean chord's leading edge), the datum
    (``root_le``), the neutral point along x, the centre of gravity, the
    weight (kg, None when unknown) and where the neutral point came from
    (``source``: "quick" or "wind tunnel"). ``direction`` takes points
    back to the part's frame."""

    direction: str
    reference: Reference
    root_le: Vec3
    neutral_point: float
    cg: Vec3
    mass: Optional[float] = None
    lift_slope: Optional[float] = None
    source: str = "quick"

    @property
    def static_margin(self) -> float:
        """As a fraction of the mean chord (0.1 is 10%)."""
        return (self.neutral_point - self.cg[0]) / self.reference.chord

    def cg_for(self, margin: float) -> float:
        """The CG's x for a static margin (a fraction)."""
        return self.neutral_point - margin * self.reference.chord

    def with_cg(self, cg: Sequence[float]) -> "Balance":
        """The same aircraft with the CG at ``cg`` (aircraft axes, m)."""
        return replace(self, cg=(float(cg[0]), float(cg[1]), float(cg[2])))

    def with_part_cg(self, cg: Sequence[float]) -> "Balance":
        """The same with the CG at a point of the part (mm)."""
        return self.with_cg(part_to_aircraft(cg, self.direction))

    def _place(self, x: float) -> dict:
        """A position along x as the screens give it, and the point on the
        centre line at the CG's height in the part's frame."""
        ref = self.reference
        return {
            "behind_root_le": (x - self.root_le[0]) * 1000.0,
            "mac_percent": ref.percent_mac(x),
            "point": list(aircraft_to_part((x, 0.0, self.cg[2]), self.direction)),
        }

    def to_json(self) -> dict:
        ref = self.reference
        sm = self.static_margin
        b = band(sm)
        le = ref.mac_leading_edge
        mac_le = aircraft_to_part(le, self.direction)
        mac_te = aircraft_to_part((le[0] + ref.chord, le[1], le[2]), self.direction)
        out = {
            "source": self.source,
            "static_margin": sm,
            "band": b,
            "verdict": VERDICTS[b],
            "neutral_point": self._place(self.neutral_point),
            "cg": dict(self._place(self.cg[0]), point=list(aircraft_to_part(self.cg, self.direction))),
            "aims": [
                dict(self._place(self.cg_for(m)), id=key, label=label, margin=m) for key, label, m in AIMS
            ],
            # the range builders mark on the root, front (Cautious) to back (Lively)
            "range": [self._place(self.cg_for(AIMS[0][2]))["behind_root_le"],
                      self._place(self.cg_for(AIMS[-1][2]))["behind_root_le"]],
            "root_le": list(aircraft_to_part(self.root_le, self.direction)),
            "mean_chord": {
                "length": ref.chord * 1000.0,
                "offset": abs(le[1]) * 1000.0,
                "le": list(mac_le),
                "te": list(mac_te),
                "behind_root_le": (le[0] - self.root_le[0]) * 1000.0,
            },
            "area": ref.area,
            "span": ref.span * 1000.0,
            "aspect_ratio": ref.aspect_ratio,
            "lift_slope": self.lift_slope,
            "mass": self.mass,
            # g/dm^2, as builders compare wings
            "wing_loading": (self.mass * 1000.0 / (ref.area * 100.0)) if self.mass else None,
        }
        return out


def quick_neutral_point(
    aircraft: Aircraft, engine: Optional[Engine] = None, workdir: Optional[str] = None
) -> Tuple[float, float]:
    """(neutral point x in aircraft axes, m; lift slope per radian) from a
    sweep at one speed without profile drag, as the quick analysis takes
    them: the built-in lattice by default (under a second), or
    ``engine``. The moments' centre barely matters (the drag's and the
    heights' share: on the showcase a CG 46 mm further back moves it
    0.6 mm, 0.3% of the mean chord); the aircraft's own is used when it
    has one, a quarter of the mean chord otherwise."""
    if engine is None:
        from .lattice import Lattice

        engine = Lattice()
    ref = aircraft.reference or reference(aircraft)
    cg = aircraft.mass.cg if aircraft.mass is not None else (ref.mac_leading_edge[0] + 0.25 * ref.chord, 0.0, 0.0)
    probe = aircraft
    if aircraft.mass is None:
        probe = replace(aircraft, mass=MassProperties(1.0, cg))
    case = PolarCase("lift", list(ALPHAS), SPEED, {}, 0.0, False, "quick")
    with tempfile.TemporaryDirectory() as tmp:
        got = engine.run(probe, Air(), [case], workdir or tmp)
    res = got.get("lift")
    if not isinstance(res, PolarResult) or res.error or len(res.points) < 2:
        raise ValueError("The quick engine could not find the neutral point: %s" % getattr(res, "error", "no result"))
    np_x = neutral_point(res.points, ref, cg[0])
    if np_x is None:
        raise ValueError("The quick engine could not find the neutral point")
    _, slope = fit([p.alpha for p in res.points], [p.CL for p in res.points])
    return np_x, math.degrees(slope)


def quick_balance(
    aircraft: Aircraft,
    direction: str,
    cg: Optional[Sequence[float]] = None,
    engine: Optional[Engine] = None,
) -> Balance:
    """The balance of ``aircraft`` (its CG from its mass, or ``cg`` in
    aircraft axes) with the neutral point from the quick engine
    (``quick_neutral_point``)."""
    ref = aircraft.reference or reference(aircraft)
    np_x, slope = quick_neutral_point(aircraft, engine)
    if cg is None:
        if aircraft.mass is None:
            raise ValueError(("The aircraft does not have a weight. Give its bodies "
                              "materials, or type the weight and CG."))
        cg = aircraft.mass.cg
    mass = aircraft.mass.mass if aircraft.mass is not None else None
    return Balance(direction, ref, root_leading_edge(aircraft), np_x, tuple(cg), mass, slope, "quick")  # type: ignore[arg-type]
