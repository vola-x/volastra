"""When the coefficients have settled: the run's stopping rule.

A steady RANS solution round a bluff body rarely settles to a constant:
the wake keeps the coefficients wandering by a few percent over hundreds
of iterations. So the rule compares MEANS, not values: the run has settled
when, for each of Cd, Cl and Cs, the mean over the last ``window``
iterations differs from the mean over the ``window`` before it by at most
``tolerance`` (1%) of a scale, and at least three windows have run (the
first is the start-up transient). The scale is the coefficient's own mean
for Cd, and the larger of its own and Cd's for Cl and Cs (a lift or side
force near zero is judged against the drag, not against itself), with a
floor of 0.01. The result reported is the mean over the last window.

Measured on the 100 mm cube at Coarse (127k cells, SIMPLE relaxed at
p 0.3 / U 0.7): Cd climbs from 0.87 to 1.16 between iterations 100 and
400, then settles on 1.11; this rule stops at ~675. The climb is never
flat enough over two windows to stop it early.
"""

from __future__ import annotations

from typing import Dict, List, Sequence

TOLERANCE = 0.01


def _mean(v: Sequence[float]) -> float:
    return sum(v) / len(v)


def settled(
    history: Dict[str, List[float]], window: int, tolerance: float = TOLERANCE
) -> bool:
    """True when the coefficients in ``history`` ({Cd, Cl, Cs: [...]}) have
    settled by the rule above."""
    cd = history.get("Cd", [])
    n = len(cd)
    if window <= 0 or n < 3 * window:
        return False
    cd_now = _mean(cd[-window:])
    for name in ("Cd", "Cl", "Cs"):
        values = history.get(name, [])
        if len(values) < 2 * window:
            return False
        now = _mean(values[-window:])
        before = _mean(values[-2 * window : -window])
        scale = abs(now) if name == "Cd" else max(abs(now), abs(cd_now))
        scale = max(scale, 0.01)
        if abs(now - before) > tolerance * scale:
            return False
    return True
