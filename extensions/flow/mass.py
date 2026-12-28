"""The part's weight as the app gives it (``part.mass``): each body's material, mass, centre and inertia, and
the bodies together, for a flight analysis's balance (the centre of
gravity against the neutral point), trim and stability.

The app's units: millimetres in the part's frame, kilograms, densities
in kg/m³, inertia in kg·m² as the 3x3 tensor along the part's axes (its
products -∫xy dm). A body without a mass (no material, a material the
library lacks, a surface) says why in ``note``; the solids not counted
are in ``unweighed``.

    weight = mass.fetch(peer, session)     # every body
    if weight.unweighed: ...               # say which have no material
    cg = weight.centre                     # mm, None when nothing weighs

Standard library only; Python 3.9+.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, Sequence

Tensor = List[List[float]]


def _tensor(value: Any) -> Optional[Tensor]:
    if value is None:
        return None
    return [[float(x) for x in row] for row in value]


def _point(value: Any) -> Optional[List[float]]:
    return None if value is None else [float(x) for x in value]


def _number(value: Any) -> Optional[float]:
    return None if value is None else float(value)


@dataclass
class BodyMass:
    """One body: ``centre`` in mm, ``mass`` in kg, ``inertia`` in kg·m²
    about ``centre``."""

    id: str
    name: str
    kind: str  # "solid" or "surface"
    material: Optional[str]
    density: Optional[float]
    volume: Optional[float]
    area: float
    mass: Optional[float]
    centre: List[float]
    inertia: Optional[Tensor]
    note: Optional[str]


@dataclass
class PartMass:
    """The bodies asked about, and together: their mass, the centre of
    gravity and the inertia about it (None when nothing weighs)."""

    revision: int
    bodies: List[BodyMass] = field(default_factory=list)
    mass: float = 0.0
    centre: Optional[List[float]] = None
    inertia: Optional[Tensor] = None
    unweighed: List[str] = field(default_factory=list)

    def body(self, id_: str) -> Optional[BodyMass]:
        return next((b for b in self.bodies if b.id == id_), None)


def parse(result: dict) -> PartMass:
    """``part.mass``'s result as Python objects."""
    bodies = [
        BodyMass(
            id=str(b["id"]),
            name=str(b.get("name") or b["id"]),
            kind=str(b.get("kind", "solid")),
            material=b.get("material"),
            density=_number(b.get("density")),
            volume=_number(b.get("volume")),
            area=float(b.get("area", 0.0)),
            mass=_number(b.get("mass")),
            centre=_point(b.get("centre")) or [0.0, 0.0, 0.0],
            inertia=_tensor(b.get("inertia")),
            note=b.get("note"),
        )
        for b in result.get("bodies", [])
    ]
    return PartMass(
        revision=int(result.get("revision", 0)),
        bodies=bodies,
        mass=float(result.get("mass") or 0.0),
        centre=_point(result.get("centre")),
        inertia=_tensor(result.get("inertia")),
        unweighed=[str(x) for x in result.get("unweighed", [])],
    )


def fetch(peer: Any, session: int, bodies: Optional[Sequence[str]] = None) -> PartMass:
    """Asks the app for the part's mass (``bodies``: ids, None for every
    one) and waits: the app measures the part first, so it may take a
    moment. Must not be called on the wire's reader thread."""
    params = {"session": session, "bodies": list(bodies) if bodies is not None else None}
    result, _, _ = peer.call("part.mass", params)
    return parse(result or {})
