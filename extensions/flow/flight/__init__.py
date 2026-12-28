"""Flight analysis for Flow studies: the quick engine (seconds) beside
the wind tunnel (minutes).

Polars at each section's Reynolds number, trim, the neutral point and
static margin, control power, stability derivatives and the five flight
modes, lift along the span, for an aircraft made of wing sections cut
from the part.

    aircraft = Aircraft(...)                 # model: aircraft axes, SI
    polars, stability = default_engines()    # flow5 and AVL, else the lattice
    results = analyse(polars, aircraft, Request(...), workdir, stability=stability)

Modules: ``model`` (the types, in the app's terms), ``sections``
(airfoils: from the kernel's cut, blended, deflected about a hinge),
``planform`` (reference values; the wings as engines see them),
``engine`` (the interface: cases in, results out), ``analysis`` (which
cases, and what they mean), ``modes`` (flight modes from derivatives),
``flow5`` (flow5 driven by its scripts), ``avl`` (AVL driven by its
commands: the stability's reference), ``lattice`` (a small vortex
lattice in Python: the stand-in, no program needed); and beside the
quick engine: ``balance`` (part.mass in aircraft
axes, the static margin and the CG to aim for), ``sweep`` (the wind
tunnel over angles: one mesh, the air turned), ``tunnel`` (what a
sweep means for flying, as ``analysis.FlightResults``) and
``sweep_store`` (saving, recording and replaying sweeps).

Only this package knows its engines' names and files. Python 3.9+,
standard library only.
"""

from __future__ import annotations

from .engine import Engine, EngineMissing, PolarCase, PolarResult, StabilityCase, StabilityResult
from .model import (
    Air,
    Aircraft,
    Airfoil,
    Body,
    ControlSurface,
    Derivatives,
    MassProperties,
    Mode,
    PolarPoint,
    Reference,
    SpanLoad,
    Station,
    Trim,
    Wing,
)

__all__ = [
    "Air",
    "Aircraft",
    "Airfoil",
    "Body",
    "ControlSurface",
    "Derivatives",
    "Engine",
    "EngineMissing",
    "MassProperties",
    "Mode",
    "PolarCase",
    "PolarPoint",
    "PolarResult",
    "Reference",
    "SpanLoad",
    "StabilityCase",
    "StabilityResult",
    "Station",
    "Trim",
    "Wing",
]
