"""The aircraft, the air and what a flight analysis gives back, in
the app's terms and no engine's.

Responsibilities: the types every flight engine takes and returns, their
checks, and their JSON (a study saves its setup and results; recordings
replay them). Nothing here computes anything.

**Axes.** Everything is in *aircraft axes*, SI units:

- x back, from the nose to the tail (the way the air moves past the
  aircraft in level flight);
- y to the right wing (the pilot's right);
- z up.

The part's frame maps to these by a quarter turn about Z
(``flow.geometry.Frame`` with the direction the air moves, which is how a
Flow study already says where the air comes from) and millimetres to
metres: ``flight.planform.part_to_aircraft``. Lengths in metres, masses
in kilograms, inertias in kg m^2 about the centre of gravity, speeds in
m/s, angles in degrees. These are the "geometry axes" of AVL and flow5,
so an engine adapter needs no rotation, only its own file format.

**Signs.** Angle of attack positive nose up; sideslip positive with the
air coming from the right. A control surface's deflection is positive
trailing edge down. Moments about the centre of gravity: roll (Cl)
positive right wing down, pitch (Cm) positive nose up, yaw (Cn) positive
nose right. Lift positive up, drag positive back, side force positive to
the right.

**Wings and fins** are stations across their span, each saying which
way the span runs through it (``Station.dihedral``: a wing's along y, a
fin's or a winglet's up), so a fin is a wing of kind "fin" (a pair
mirrored, or one on the plane of symmetry) and a winglet a fin joined
to its wing's tip (``Wing.joins``).

**Coefficients** use the reference area, span and chord of
``Reference`` (the wing's planform area, its span, and its mean
aerodynamic chord): Cl and Cn on the span, Cm on the chord. Derivatives
are per radian, rates non-dimensional (p b / 2V, q c / 2V, r b / 2V),
in stability axes.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Sequence, Tuple

Vec3 = Tuple[float, float, float]
Point2 = Tuple[float, float]

G = 9.80665  # m/s^2, standard gravity


def _vec(v: Sequence[float]) -> Vec3:
    if len(v) != 3:
        raise ValueError("a point needs three coordinates, got %r" % (v,))
    return (float(v[0]), float(v[1]), float(v[2]))


# ------------------------------------------------------------------ geometry


@dataclass
class Airfoil:
    """A wing section's shape at unit chord.

    ``points`` run from the trailing edge over the upper surface to the
    leading edge and back along the lower surface (Selig's order, as
    ``.dat`` files have them), x along the chord from the leading edge
    (0) to the trailing edge (1), y up. ``name`` names it to the user and,
    made unique, to the engine.
    """

    name: str
    points: List[Point2]

    def check(self) -> None:
        if len(self.points) < 10:
            raise ValueError("airfoil %r has too few points (%d)" % (self.name, len(self.points)))
        xs = [p[0] for p in self.points]
        if min(xs) < -0.02 or max(xs) > 1.02:
            raise ValueError("airfoil %r is not at unit chord (x from %g to %g)" % (self.name, min(xs), max(xs)))

    def to_json(self) -> dict:
        return {"name": self.name, "points": [[round(x, 7), round(y, 7)] for x, y in self.points]}

    @staticmethod
    def from_json(d: dict) -> "Airfoil":
        return Airfoil(str(d["name"]), [(float(p[0]), float(p[1])) for p in d["points"]])


@dataclass
class Station:
    """One section of a wing, as the kernel cuts it: where its leading
    edge is, its chord, its twist (degrees, nose up positive), its shape,
    and which way the span runs through it.

    ``dihedral`` (degrees) is that way, turned from +y towards +z: 0 on a
    wing (the section cut at one y, its upper side up), 90 on a fin or a
    winglet that runs up (cut at one z, its upper side to -y: inboard on
    the right half), -90 on one that runs down. The section lies in the
    plane through its leading edge across the span, a plane that always
    holds the flight direction x; its upper side faces x cross the span,
    as AVL and flow5 orient a surface by the order of its sections. Twist
    turns the section in that plane, its trailing edge away from the
    upper side for nose up. On a symmetric wing's left half (mirrored by
    ``planform.configure``) a station carries minus its right twin's
    dihedral: its span then runs back towards the root, and its upper
    side stays the same side."""

    leading_edge: Vec3
    chord: float
    twist: float
    airfoil: Airfoil
    dihedral: float = 0.0

    def __post_init__(self):
        self.leading_edge = _vec(self.leading_edge)
        self.dihedral = float(self.dihedral)

    @property
    def span_direction(self) -> Vec3:
        """Which way the span runs through the section (unit, in the y-z
        plane): the normal of the plane it is cut in."""
        d = math.radians(self.dihedral)
        return (0.0, math.cos(d), math.sin(d))

    @property
    def normal(self) -> Vec3:
        """The untwisted section's upper side (unit): x cross the span."""
        d = math.radians(self.dihedral)
        return (0.0, -math.sin(d), math.cos(d))

    @property
    def chord_direction(self) -> Vec3:
        """From the leading edge to the trailing edge (unit), twisted."""
        t = math.radians(self.twist)
        n = self.normal
        return (math.cos(t), -math.sin(t) * n[1], -math.sin(t) * n[2])

    @property
    def up(self) -> Vec3:
        """The twisted section's upper side (unit), across its chord."""
        t = math.radians(self.twist)
        n = self.normal
        return (math.sin(t), math.cos(t) * n[1], math.cos(t) * n[2])

    def point(self, u: float, v: float = 0.0) -> Vec3:
        """A point of the section in aircraft axes: ``u`` along the chord
        from the leading edge, ``v`` towards the upper side, in chords."""
        x, y, z = self.leading_edge
        a, n = self.chord_direction, self.up
        c = self.chord
        return (x + c * (u * a[0] + v * n[0]), y + c * (u * a[1] + v * n[1]), z + c * (u * a[2] + v * n[2]))

    @property
    def quarter_chord(self) -> Vec3:
        """The quarter-chord point of the twisted section."""
        return self.point(0.25)

    @property
    def trailing_edge(self) -> Vec3:
        return self.point(1.0)

    def mirrored(self) -> "Station":
        """The station on the other side of the plane of symmetry (y to
        -y, the dihedral negated: see the class's notes)."""
        x, y, z = self.leading_edge
        return Station((x, -y, z), self.chord, self.twist, self.airfoil, -self.dihedral)

    def to_json(self) -> dict:
        return {
            "leading_edge": list(self.leading_edge),
            "chord": self.chord,
            "twist": self.twist,
            "airfoil": self.airfoil.to_json(),
            "dihedral": self.dihedral,
        }

    @staticmethod
    def from_json(d: dict) -> "Station":
        return Station(
            _vec(d["leading_edge"]),
            float(d["chord"]),
            float(d.get("twist", 0.0)),
            Airfoil.from_json(d["airfoil"]),
            float(d.get("dihedral", 0.0)),
        )


WING_KINDS = ("main", "tail", "fin")


@dataclass
class Wing:
    """A lifting surface: its stations from the root outwards along its
    span, whichever way that runs (each station's ``dihedral``).

    ``symmetric``: the stations are the right half (y >= 0) and the left
    half is its mirror: a flying wing or a tailplane (the root at the
    plane of symmetry), or a pair of winglets or twin fins. A single fin
    on the plane of symmetry is not symmetric. ``kind`` says what it
    does: "main" (the wing: the reference area, span and chord are its),
    "tail" (a tailplane or canard), "fin" (a fin or a winglet: it keeps
    the nose into the wind).

    ``joins``: the wing whose tip this one grows from (a winglet's
    wing). The engines run its surface on from that wing's last station,
    through the curl, to its own first: so its stations are only the
    ones cut across its own span (a winglet's at one height each), and
    the curl between is one panel (``planform.configure``)."""

    name: str
    stations: List[Station]
    symmetric: bool = True
    kind: str = "main"
    joins: str = ""

    def check(self) -> None:
        if len(self.stations) < (1 if self.joins else 2):
            raise ValueError("wing %r needs at least two stations" % self.name)
        if self.kind not in WING_KINDS:
            raise ValueError("wing kind must be one of %s" % ", ".join(WING_KINDS))
        if self.joins == self.name:
            raise ValueError("wing %r cannot join itself" % self.name)
        for s in self.stations:
            if not (s.chord > 0.0):
                raise ValueError("wing %r has a station with no chord" % self.name)
            s.airfoil.check()
        if self.symmetric and self.stations[0].leading_edge[1] < -1e-9:
            raise ValueError("a symmetric wing's stations are its right half (y >= 0)")
        for a, b in zip(self.stations, self.stations[1:]):
            # out along the span: the step between leading edges, seen
            # across the flight direction, goes the way both stations say
            dy, dz = b.leading_edge[1] - a.leading_edge[1], b.leading_edge[2] - a.leading_edge[2]
            sa, sb = a.span_direction, b.span_direction
            if dy * (sa[1] + sb[1]) + dz * (sa[2] + sb[2]) <= 1e-12:
                raise ValueError(
                    "wing %r: its stations run out along its span from the root, each station's dihedral "
                    "saying which way (0 along +y, 90 up for a fin)" % self.name
                )

    def to_json(self) -> dict:
        return {
            "name": self.name,
            "stations": [s.to_json() for s in self.stations],
            "symmetric": self.symmetric,
            "kind": self.kind,
            "joins": self.joins,
        }

    @staticmethod
    def from_json(d: dict) -> "Wing":
        return Wing(
            str(d["name"]),
            [Station.from_json(s) for s in d["stations"]],
            bool(d.get("symmetric", True)),
            str(d.get("kind", "main")),
            str(d.get("joins", "")),
        )


@dataclass
class ControlSurface:
    """A control surface (an elevon, an aileron, an elevator): the part
    of a wing behind a hinge that turns.

    ``hinge``: two points on the hinge axis, the user's pick (an edge or a
    reference axis), in aircraft axes; the surface turns about it. ``span``
    the y range it covers on its wing (from the inboard end to the
    outboard one: on the left half of a symmetric wing, negative y). A
    symmetric wing's left and right elevons are two control surfaces.
    ``mix``: how the pilot's inputs move it, as gains per input
    ("pitch", "roll", "yaw"); its deflection is the sum of gain times
    input. The inputs are in degrees of deflection: "pitch" positive is
    trailing edges down (as an elevator's: nose down), "roll" positive
    rolls right (right wing down), "yaw" positive yaws right. So an
    elevon on the right is {"pitch": 1, "roll": -1} (a right roll lifts
    its trailing edge), its partner on the left {"pitch": 1, "roll": 1}.
    """

    name: str
    wing: str
    hinge: Tuple[Vec3, Vec3]
    span: Tuple[float, float]
    mix: Dict[str, float] = field(default_factory=dict)

    def __post_init__(self):
        self.hinge = (_vec(self.hinge[0]), _vec(self.hinge[1]))
        self.span = (float(self.span[0]), float(self.span[1]))

    def check(self) -> None:
        a, b = self.hinge
        if math.dist(a, b) < 1e-6:
            raise ValueError("control surface %r: the hinge's two points coincide" % self.name)
        if abs(self.span[1] - self.span[0]) < 1e-6:
            raise ValueError("control surface %r covers no span" % self.name)
        if abs(b[1] - a[1]) < 1e-9:
            raise ValueError("control surface %r: the hinge must run along the span" % self.name)
        for k in self.mix:
            if k not in INPUTS:
                raise ValueError("control surface %r: unknown input %r (pitch, roll, yaw)" % (self.name, k))

    def to_json(self) -> dict:
        return {
            "name": self.name,
            "wing": self.wing,
            "hinge": [list(self.hinge[0]), list(self.hinge[1])],
            "span": list(self.span),
            "mix": dict(self.mix),
        }

    @staticmethod
    def from_json(d: dict) -> "ControlSurface":
        return ControlSurface(
            str(d["name"]),
            str(d["wing"]),
            (_vec(d["hinge"][0]), _vec(d["hinge"][1])),
            (float(d["span"][0]), float(d["span"][1])),
            {str(k): float(v) for k, v in d.get("mix", {}).items()},
        )


INPUTS = ("pitch", "roll", "yaw")


@dataclass
class Body:
    """A body that is not a wing: a pod, a fuselage, a canopy. A closed
    triangle mesh in aircraft axes (metres). Engines that cannot take it
    leave it out and say so."""

    name: str
    positions: List[float]
    triangles: List[int]

    def to_json(self) -> dict:
        return {"name": self.name, "positions": list(self.positions), "triangles": list(self.triangles)}

    @staticmethod
    def from_json(d: dict) -> "Body":
        return Body(str(d["name"]), [float(v) for v in d["positions"]], [int(i) for i in d["triangles"]])


@dataclass
class MassProperties:
    """The flying weight and its balance: mass (kg), centre of gravity
    (m, aircraft axes) and inertia about the centre of gravity (kg m^2,
    aircraft axes: Ixx roll, Iyy pitch, Izz yaw, Ixz the product of x and
    z, as ``integral of x z dm``)."""

    mass: float
    cg: Vec3
    inertia: Tuple[float, float, float, float] = (0.0, 0.0, 0.0, 0.0)

    def __post_init__(self):
        self.cg = _vec(self.cg)
        self.inertia = tuple(float(v) for v in self.inertia)  # type: ignore[assignment]

    @property
    def weight(self) -> float:
        return self.mass * G

    @property
    def has_inertia(self) -> bool:
        return all(v > 0.0 for v in self.inertia[:3])

    def check(self) -> None:
        if not (self.mass > 0.0):
            raise ValueError("the mass must be positive")
        if len(self.inertia) != 4:
            raise ValueError("inertia is (Ixx, Iyy, Izz, Ixz)")

    def to_json(self) -> dict:
        return {"mass": self.mass, "cg": list(self.cg), "inertia": list(self.inertia)}

    @staticmethod
    def from_json(d: dict) -> "MassProperties":
        return MassProperties(float(d["mass"]), _vec(d["cg"]), tuple(d.get("inertia", (0, 0, 0, 0))))


@dataclass
class Reference:
    """The reference area (m^2), span (m) and chord (m) the coefficients
    use, and where the mean aerodynamic chord's leading edge is (m,
    aircraft axes): the datum for "% MAC". ``flight.planform.reference``
    measures them from the main wing; the user may type others."""

    area: float
    span: float
    chord: float
    mac_leading_edge: Vec3 = (0.0, 0.0, 0.0)

    def __post_init__(self):
        self.mac_leading_edge = _vec(self.mac_leading_edge)

    @property
    def aspect_ratio(self) -> float:
        return self.span * self.span / self.area

    def percent_mac(self, x: float) -> float:
        """Where x lies along the mean chord, in % (0 at its leading edge)."""
        return 100.0 * (x - self.mac_leading_edge[0]) / self.chord

    def to_json(self) -> dict:
        return {
            "area": self.area,
            "span": self.span,
            "chord": self.chord,
            "mac_leading_edge": list(self.mac_leading_edge),
        }

    @staticmethod
    def from_json(d: dict) -> "Reference":
        le = _vec(d.get("mac_leading_edge", (0, 0, 0)))
        return Reference(float(d["area"]), float(d["span"]), float(d["chord"]), le)


@dataclass
class Aircraft:
    """What flies: wings, control surfaces, bodies, mass, reference."""

    name: str
    wings: List[Wing]
    controls: List[ControlSurface] = field(default_factory=list)
    bodies: List[Body] = field(default_factory=list)
    mass: Optional[MassProperties] = None
    reference: Optional[Reference] = None

    def wing(self, name: str) -> Wing:
        for w in self.wings:
            if w.name == name:
                return w
        raise KeyError("no wing named %r" % name)

    def check(self) -> None:
        if not self.wings:
            raise ValueError("an aircraft needs a wing")
        names = [w.name for w in self.wings]
        if len(set(names)) != len(names):
            raise ValueError("wing names must be unique")
        for w in self.wings:
            w.check()
            if w.joins:
                parent = self.wing(w.joins)
                if parent.joins:
                    raise ValueError("wing %r joins %r, which joins another: one curl at a time" % (w.name, parent.name))
                if parent.symmetric != w.symmetric:
                    raise ValueError("wing %r joins %r: both are mirrored or neither is" % (w.name, parent.name))
        cnames = [c.name for c in self.controls]
        if len(set(cnames)) != len(cnames):
            raise ValueError("control surface names must be unique")
        for c in self.controls:
            c.check()
            self.wing(c.wing)
        if self.mass is not None:
            self.mass.check()

    def to_json(self) -> dict:
        return {
            "name": self.name,
            "wings": [w.to_json() for w in self.wings],
            "controls": [c.to_json() for c in self.controls],
            "bodies": [b.to_json() for b in self.bodies],
            "mass": self.mass.to_json() if self.mass else None,
            "reference": self.reference.to_json() if self.reference else None,
        }

    @staticmethod
    def from_json(d: dict) -> "Aircraft":
        return Aircraft(
            str(d["name"]),
            [Wing.from_json(w) for w in d["wings"]],
            [ControlSurface.from_json(c) for c in d.get("controls", [])],
            [Body.from_json(b) for b in d.get("bodies", [])],
            MassProperties.from_json(d["mass"]) if d.get("mass") else None,
            Reference.from_json(d["reference"]) if d.get("reference") else None,
        )


# ----------------------------------------------------------------------- air


@dataclass
class Air:
    """The air: density (kg/m^3) and kinematic viscosity (m^2/s). The
    default is the standard atmosphere at sea level, 15 C."""

    density: float = 1.225
    viscosity: float = 1.4607e-5

    @staticmethod
    def at(altitude: float = 0.0, temperature: Optional[float] = None) -> "Air":
        """The standard atmosphere at ``altitude`` (m), its temperature
        offset to ``temperature`` (C) when given: the troposphere's lapse
        rate for pressure, the ideal gas for density, Sutherland's law for
        viscosity."""
        t_std = 288.15 - 0.0065 * altitude
        p = 101325.0 * (t_std / 288.15) ** 5.25588
        t = (temperature + 273.15) if temperature is not None else t_std
        rho = p / (287.05287 * t)
        mu = 1.458e-6 * t ** 1.5 / (t + 110.4)
        return Air(rho, mu / rho)

    def reynolds(self, speed: float, length: float) -> float:
        return speed * length / self.viscosity

    def to_json(self) -> dict:
        return {"density": self.density, "viscosity": self.viscosity}

    @staticmethod
    def from_json(d: dict) -> "Air":
        return Air(float(d.get("density", 1.225)), float(d.get("viscosity", 1.4607e-5)))


# ------------------------------------------------------------------- results


@dataclass
class SpanLoad:
    """Lift and drag along the span at one operating point: per strip,
    its centre's y (m), chord (m, when the engine says), Reynolds number,
    local lift coefficient, induced and profile drag coefficients, and
    its centre's z (m, when the engine says: a fin's strips are told
    apart by it). A strip's lift is across its own span: a fin's is
    sideways, its upper side's way positive."""

    y: List[float]
    reynolds: List[float]
    cl: List[float]
    cd_induced: List[float]
    cd_profile: List[float]
    chord: List[float] = field(default_factory=list)
    wing: str = ""
    z: List[float] = field(default_factory=list)

    def to_json(self) -> dict:
        return {
            "wing": self.wing,
            "y": self.y,
            "z": self.z,
            "chord": self.chord,
            "reynolds": self.reynolds,
            "cl": self.cl,
            "cd_induced": self.cd_induced,
            "cd_profile": self.cd_profile,
        }

    @staticmethod
    def from_json(d: dict) -> "SpanLoad":
        return SpanLoad(
            [float(v) for v in d["y"]],
            [float(v) for v in d["reynolds"]],
            [float(v) for v in d["cl"]],
            [float(v) for v in d["cd_induced"]],
            [float(v) for v in d["cd_profile"]],
            [float(v) for v in d.get("chord", [])],
            str(d.get("wing", "")),
            [float(v) for v in d.get("z", [])],
        )


@dataclass
class PolarPoint:
    """One operating point: the angles (degrees), the speed (m/s) and the
    coefficients (see the module header for axes and signs). Cm, Cl and
    Cn are about the centre of gravity."""

    alpha: float
    speed: float
    CL: float
    CD: float
    Cm: float
    CD_induced: float = 0.0
    CD_profile: float = 0.0
    CY: float = 0.0
    Cl: float = 0.0
    Cn: float = 0.0
    beta: float = 0.0

    @property
    def glide_ratio(self) -> float:
        return self.CL / self.CD if self.CD > 0 else float("inf")

    def to_json(self) -> dict:
        return dict(self.__dict__)

    @staticmethod
    def from_json(d: dict) -> "PolarPoint":
        return PolarPoint(**{k: float(v) for k, v in d.items()})


@dataclass
class Derivatives:
    """Stability derivatives at a trimmed point: non-dimensional, per
    radian, stability axes, rates as p b/2V, q c/2V, r b/2V. Missing ones
    are 0 (an engine that does not give them).

    Longitudinal: CL_a, CD_a, Cm_a, CL_q, Cm_q, Cm_adot, CL_u, CD_u, Cm_u
    (the u ones are changes of the coefficients with speed, 0 at low Mach
    without thrust). Lateral: CY_b, Cl_b, Cn_b, CY_p, Cl_p, Cn_p, CY_r,
    Cl_r, Cn_r. Controls: ``controls[name] = {CL, CD, CY, Cl, Cm, Cn}``
    per radian of that input (a mix such as pitch or roll)."""

    values: Dict[str, float] = field(default_factory=dict)
    controls: Dict[str, Dict[str, float]] = field(default_factory=dict)

    def __getitem__(self, key: str) -> float:
        return self.values.get(key, 0.0)

    def to_json(self) -> dict:
        return {"values": dict(self.values), "controls": {k: dict(v) for k, v in self.controls.items()}}

    @staticmethod
    def from_json(d: dict) -> "Derivatives":
        return Derivatives(
            {k: float(v) for k, v in d.get("values", {}).items()},
            {k: {kk: float(vv) for kk, vv in v.items()} for k, v in d.get("controls", {}).items()},
        )


MODE_NAMES = ("short period", "phugoid", "roll", "spiral", "dutch roll")


@dataclass
class Mode:
    """A flight mode: its name (one of ``MODE_NAMES``), its root (the
    eigenvalue, 1/s: real part the decay, imaginary the frequency), and
    what that means. ``period`` is None for a mode that does not
    oscillate; ``damping`` is the damping ratio (1 for a real root that
    decays, -1 for one that grows); ``half_time`` the seconds to halve
    (negative: to double)."""

    name: str
    real: float
    imag: float

    @property
    def stable(self) -> bool:
        return self.real < 0.0

    @property
    def frequency(self) -> float:
        """Natural frequency, rad/s."""
        return math.hypot(self.real, self.imag)

    @property
    def damping(self) -> float:
        w = self.frequency
        return -self.real / w if w > 0 else 0.0

    @property
    def period(self) -> Optional[float]:
        return 2.0 * math.pi / abs(self.imag) if abs(self.imag) > 1e-9 else None

    @property
    def half_time(self) -> float:
        """Seconds to halve (positive) or to double (negative)."""
        if abs(self.real) < 1e-12:
            return float("inf")
        return -math.log(2.0) / self.real

    def to_json(self) -> dict:
        return {"name": self.name, "real": self.real, "imag": self.imag}

    @staticmethod
    def from_json(d: dict) -> "Mode":
        return Mode(str(d["name"]), float(d["real"]), float(d["imag"]))


@dataclass
class Trim:
    """Steady level flight with the pitching moment about the CG at zero:
    angle of attack, speed, lift and drag coefficients, and the pitch
    input (degrees of the "pitch" mix, trailing edge down positive) it
    needs; 0 when it was trimmed with the controls neutral."""

    alpha: float
    speed: float
    CL: float
    CD: float
    pitch: float = 0.0

    @property
    def glide_ratio(self) -> float:
        return self.CL / self.CD if self.CD > 0 else float("inf")

    @property
    def sink_rate(self) -> float:
        """m/s, gliding at this point (small angles)."""
        return self.speed * self.CD / self.CL if self.CL > 0 else float("inf")

    def to_json(self) -> dict:
        return dict(self.__dict__)

    @staticmethod
    def from_json(d: dict) -> "Trim":
        return Trim(**{k: float(v) for k, v in d.items()})
