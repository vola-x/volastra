"""The flight engine interface: what an analysis asks an engine to
compute, and what comes back.

An engine computes *cases* on an aircraft in some air; the analysis
(``flight.analysis``) chooses the cases and turns their results into
what the user reads (neutral point, trim, control power, flight modes).
So a new engine (AVL, a panel code, the built-in lattice) implements
``Engine.run`` for two kinds of case and nothing else:

- ``PolarCase``: a sweep of angle of attack, at a fixed speed or in
  level flight (each angle at the speed where lift equals weight, so
  every section is at its own Reynolds number), with the controls set
  by pilot inputs; every point's coefficients and its lift along the
  span.
- ``StabilityCase``: trimmed level flight with the controls set (the
  angle where the pitching moment about the centre of gravity is zero,
  the speed where lift equals weight), the stability derivatives there,
  and the engine's own eigenvalues if it computes them (the analysis
  computes the flight modes from the derivatives itself, the same way
  for every engine, and keeps the engine's as a check).

Engines take the aircraft as ``flight.planform.configure`` leaves it
(deflected airfoils at the stations), never a hinge to rotate, so all
of them see the same geometry.

An engine reports progress through ``on_event(stage, fraction)`` and
stops when ``cancel`` is set, raising ``flow.foam.Cancelled`` (the same
cancel the wind tunnel uses). A case that fails gives a result with
``error`` set, in plain words; the others still come back.
"""

from __future__ import annotations

import threading
from dataclasses import dataclass, field
from typing import Callable, Dict, List, Optional, Sequence, Tuple, Union

from .model import Air, Aircraft, Derivatives, PolarPoint, SpanLoad, Trim

OnEvent = Callable[[str, float], None]


@dataclass
class PolarCase:
    """An angle-of-attack sweep (degrees). ``speed`` m/s, or None for
    level flight at the aircraft's weight. ``inputs``: the pilot's
    inputs, degrees ({"pitch": 5}), see ``planform.deflections``.
    ``viscous``: profile drag from the sections at their Reynolds
    numbers; off, lift and induced drag only (faster, and the lift is
    the same to a few percent). ``detail``: "quick" or "careful", how
    fine the engine's mesh is (the Flight Analysis's Detail)."""

    key: str
    alphas: List[float]
    speed: Optional[float] = None
    inputs: Dict[str, float] = field(default_factory=dict)
    beta: float = 0.0
    viscous: bool = True
    detail: str = "quick"


@dataclass
class StabilityCase:
    """Trimmed level flight with ``inputs`` set, and its derivatives.

    ``section_drag``: each wing's profile drag coefficient along its span
    near this point, ``{wing: [(y, cd), ...]}``, from the polar's engine
    (flow5's sections at their own Reynolds numbers), for an engine with
    no profile drag of its own (AVL) or only a rough one (the built-in
    lattice): they put it into their derivatives, where it is a flying
    wing's yaw damping (Cn_r) as much as the lift is. Empty: the engine's
    own, or none.

    ``speed``: level flight at this speed (m/s) instead, the engine
    finding the pitch input that trims there itself (the others as in
    ``inputs``; ``Trim.pitch`` says what it found): a second engine's
    derivatives are then at the same flight condition as the first's,
    whatever their pitching moments. None: trimmed at ``inputs``, the
    speed following. An engine that cannot trim so (flow5) ignores it.
    ``hold_lift``: with ``speed``, nothing to trim with (no control
    surfaces): the angle gives level flight's lift at that speed and the
    pitching moment is left as it is, the derivatives those of cruise as
    if it were trimmed there (``Trim.pitch`` 0). An engine that trims by
    the moment only (flow5) fails it in words."""

    key: str
    inputs: Dict[str, float] = field(default_factory=dict)
    viscous: bool = True
    detail: str = "quick"
    section_drag: Dict[str, List[Tuple[float, float]]] = field(default_factory=dict)
    speed: Optional[float] = None
    hold_lift: bool = False


Case = Union[PolarCase, StabilityCase]


def drag_at(pairs: Sequence[Tuple[float, float]], y: float) -> Optional[float]:
    """A ``section_drag`` list's profile drag at ``y``: straight between
    its points, held beyond its ends; its mean when it does not spread
    along y (a fin). None when it is empty."""
    pts = sorted(pairs)
    if not pts:
        return None
    if pts[-1][0] - pts[0][0] < 1e-9:
        return sum(cd for _, cd in pts) / len(pts)
    if y <= pts[0][0]:
        return pts[0][1]
    if y >= pts[-1][0]:
        return pts[-1][1]
    for (y0, c0), (y1, c1) in zip(pts, pts[1:]):
        if y0 <= y <= y1:
            return c0 if y1 - y0 < 1e-12 else c0 + (c1 - c0) * (y - y0) / (y1 - y0)
    return pts[-1][1]

DETAILS = ("quick", "careful")


@dataclass
class PolarResult:
    """A sweep's points (angles the engine could not solve are left out
    and named in ``skipped``) and the lift along the span at each, by
    angle."""

    key: str
    points: List[PolarPoint] = field(default_factory=list)
    span_loads: Dict[float, List[SpanLoad]] = field(default_factory=dict)
    skipped: List[float] = field(default_factory=list)
    neutral_point: Optional[float] = None  # x, m, when the engine gives one
    error: str = ""
    skipped_why: str = ""  # why the skipped angles were, in plain words, when the engine says
    # angles whose profile drag the engine could not compute, filled in
    # between those it could (flow5's XFoil)
    filled: List[float] = field(default_factory=list)
    filled_fins: List[float] = field(default_factory=list)  # of those, where only the fins' failed


@dataclass
class StabilityResult:
    """The trimmed point, its derivatives, the engine's eigenvalues
    (complex, 1/s; longitudinal then lateral, as it lists them) and its
    neutral point (x, m) when it gives them."""

    key: str
    trim: Optional[Trim] = None
    derivatives: Optional[Derivatives] = None
    eigenvalues: List[complex] = field(default_factory=list)
    neutral_point: Optional[float] = None
    span_loads: List[SpanLoad] = field(default_factory=list)
    error: str = ""


Result = Union[PolarResult, StabilityResult]


class EngineMissing(Exception):
    """The engine is not installed; ``message`` says how to get it."""

    def __init__(self, message: str):
        super().__init__(message)
        self.message = message


class Engine:
    """A flight engine. ``name`` is the program's (shown in a run's
    details, never as the method's name: the user picks Quick or Wind
    tunnel); ``version`` what it reports."""

    name = "engine"
    version = ""
    # whether its drag includes the sections' profile drag (an engine
    # without it leaves the glide and the phugoid's damping to the polar's)
    profile_drag = True

    def limitations(self, aircraft: Aircraft) -> List[str]:
        """What this engine leaves out of ``aircraft``, in plain words
        (a body it cannot take, say); the analysis shows them."""
        return []

    def stability_limitations(self, aircraft: Aircraft) -> List[str]:
        """What it leaves out when it computes only the stability (another
        engine the polars), in plain words."""
        return []

    def rough_modes(self, aircraft: Aircraft) -> Dict[str, str]:
        """The flight modes its stability derivatives give only roughly on
        ``aircraft``, by name (``model.MODE_NAMES``), each with why in plain
        words; the analysis marks them."""
        return {}

    def run(
        self,
        aircraft: Aircraft,
        air: Air,
        cases: Sequence[Case],
        workdir: str,
        on_event: Optional[OnEvent] = None,
        cancel: Optional[threading.Event] = None,
    ) -> Dict[str, Result]:
        """Compute ``cases``; results by case key. ``workdir`` is the
        engine's to write in (it may leave its files there for whoever
        looks deeper)."""
        raise NotImplementedError
