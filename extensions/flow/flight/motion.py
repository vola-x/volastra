"""How a flight analysis's numbers move the part: the five flight modes
played on it, its answer to a gust or a touch of the stick, and its trim
at each speed, as tracks for the view to play.

Responsibilities:

- ``LinearFlight``: the linearised flight at cruise from a
  ``FlightResults`` (the derivatives and the cruise trim), the aircraft
  (mass, inertia, control surfaces) and the air: the eight states of
  ``modes.longitudinal`` and ``modes.lateral`` (u, w, q, theta; v, p, r,
  phi: stability axes, x forward, y right, z down), how each pilot input
  and the wind enter them, and a simulation (RK4) of both together with
  the part's path and attitude.
- ``mode_track``: a flight mode played (design 1A), started from a
  small disturbance along the mode's shape (``modes.eigenvector``).
- ``disturb``: a gust (side, up, head) or the stick (pitch or roll),
  20 s from trimmed cruise, with the report's verdicts; another
  simulation flown beside it, in time with it (design 2).
- ``speed_track``: the trim from the stall to top speed, with the zones
  (design 3). Needs no stability, so the wind tunnel's results do too.
- ``in_part_frame``: a track in the part's own frame and millimetres,
  for the view; ``to_layers``: as protocol 2 carries it,
   a ``motion``
  layer of metadata and f32 arrays the host plays; ``validate``: a
  track's keys and sizes.
- ``mode_words``: a mode in the report's words (``flight_report``), so
  the view's caption and the report's row say the same.

**Frame.** A track's positions and attitudes are in an earth frame with
the aircraft axes' directions as they were at the start, in metres
(``model``: x back, y to the right wing, z up). So up is +z and the
trimmed flight goes along -x; the origin is the model's origin, and
the part starts with its centre of gravity where the model has it. A
pose turns the part, as modelled, about its centre of gravity (the
``pivot``) by the attitude, then puts the pivot at the position:
``world = position + R(attitude) (point - pivot)``.

**Attitude** is a unit quaternion (w, x, y, z) in that frame, the part's
rotation from how it is modelled. Not roll, pitch and heading because:
a spiral turns through whole circles (angles wrap, the host would need
to unwrap them); the host interpolates and composes rotations, which
quaternions do without gimbal lock or order conventions; and moving a
track into the part's frame is a rotation of the quaternion's axis
(``in_part_frame``), where Euler angles would need re-deriving. Signs
follow from the frame: nose up is a positive turn about +y, right wing
down about -x, nose right about -z. Neighbouring samples' quaternions
are on the same side (their dot product positive), so the host's
interpolation takes the short way. The traces (roll, pitch, height)
are given in degrees and metres for the bar and the report.

**Motion xN.** Slow, small motions are hard to see on a part a metre
across, so a mode may be shown N times as big: the model's answer to N
times the starting disturbance. Every departure from the trimmed flight
grows by N (attitude, height, sideways, speed), the trimmed flight
itself (speed, heading, height) does not, and the part stays aligned
with its path because both come from the same states. It is computed
here (positions follow the attitude, not linearly) and sent beside the
real one; captions and traces stay real. N is the largest of 1, 2, 3,
5, 10 that keeps the biggest turn of the part under ``TARGET_TURN``.

**Tracks** (``FORMAT``, plain dicts, JSON as is): ``axis`` (n samples
of time, or of speed for the scrubber); ``frame`` (axes, units,
forward, up, right, the ``pivot`` and the ``level`` it started at);
``pose`` (``position`` 3 n, or 3 for one place; ``attitude`` 4 n);
``exaggerated`` (Motion xN's poses, when N > 1); ``surfaces`` (name,
hinge, ``angle`` n or 1 values); ``ghosts`` (times); ``trail``;
``traces`` (n values, real units, the first the playback bar's); and per
kind a ``caption`` (modes), ``runs`` with ``verdicts`` (disturbances),
or ``values``, ``zones``, ``forces`` and ``lines`` (speeds). About 30
samples a second: the phugoid's 40 s is 70 KB of JSON, 124 KB with its
xN poses (as protocol 2's f32 arrays, 43 and 77 KB). The host owns
playing them: play, pause, speed, scrubbing, Motion x1 or xN.

**What is approximate**: small motions about trimmed cruise (the
linear model holds there; a diverging mode stops where it leaves it,
``LIMITS``); longitudinal and lateral do not affect each other in it
(a banked turn does not lose height); the heading turns at the yaw
rate; the stick fixed (the elevons hold their trim) except when the
stick is the disturbance; the gust the same over the whole part; the
derivatives at cruise used at every speed of the motion. The speed
scrubber's stall is the analysis's when it has one (a lift that
peaks), else assumed (``ASSUMED_CL_MAX``).

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import copy
import math
from array import array
from dataclasses import dataclass
from typing import Callable, Dict, List, Optional, Sequence, Tuple

from flow.geometry import Frame

from .analysis import ControlPower, FlightResults, level_speed, trim_at
from .model import INPUTS, Air, Aircraft, ControlSurface, PolarPoint, Vec3
from .modes import eigenvalues, eigenvector, lateral, longitudinal, stability_inertia
from .tunnel import ENGINE as TUNNEL_ENGINE
from .tunnel import densify

FORMAT = "cad.motion/1"

# sampling
SAMPLE_RATE = 30.0  # samples a second, at least
MAX_RATE = 240.0
SAMPLES_PER_PERIOD = 24  # an oscillation's, at most this sparse
SAMPLES_PER_TIME_CONSTANT = 4  # a mode that does not oscillate
STEP_SIZE = 0.1  # the integration step times the fastest root's size: RK4 is exact enough

# how long a mode plays
MIN_DURATION = 2.0  # s: a fast mode is over in a blink; the rest is calm flight
MAX_DURATION = 60.0
PERIODS = 7  # an oscillation: up to seven swings...
HALVINGS = 3  # ...or until it has halved (or doubled) three times
REAL_HALVINGS = 4  # a mode that dies away without swinging: to a sixteenth
REAL_DOUBLINGS = 3  # one that grows: to eight times

# where the small-motion model stops holding: a growing mode is cut there
LIMITS = {"bank": 45.0, "pitch": 30.0, "sideslip": 15.0, "angle": 10.0, "speed": 0.4}

# the starting disturbance of each mode: (subsystem, state, size, unit)
# lon states: 0 u, 1 w, 2 q, 3 theta; lat: 0 v, 1 p, 2 r, 3 phi
STARTS = {
    "short period": ("lon", 3, 2.0, "deg"),
    "phugoid": ("lon", 0, 2.0, "m/s"),
    "dutch roll": ("lat", 0, 2.0, "deg"),  # sideslip
    "roll": ("lat", 3, 5.0, "deg"),
    "spiral": ("lat", 3, 5.0, "deg"),
}
TITLES = {
    "short period": "Short period",
    "phugoid": "Phugoid",
    "dutch roll": "Dutch roll",
    "roll": "Roll",
    "spiral": "Spiral",
}
# the camera's side for each (a hint): side for pitch and height, behind for bank
VIEWS = {"short period": "side", "phugoid": "side", "dutch roll": "behind", "roll": "behind", "spiral": "above"}

# how a mode plays (B): a mode over in a few
# seconds (the short period, the roll) opens at a quarter of real time,
# with ¼× ½× 1× to choose from; the rest at 1×, the host's ½× 1× 2×
FAST_MODE = 3.0  # s: a mode's track this short or shorter is fast
FAST_PLAYBACK = {"rate": 0.25, "rates": [0.25, 0.5, 1.0]}

# Motion xN
TARGET_TURN = 15.0  # degrees: the biggest turn of the part a mode is shown with
FACTORS = (1, 2, 3, 5, 10)

# earlier poses drawn faint
GHOSTS_REAL = 6
MAX_GHOSTS = 32

# disturbances
KINDS = ("side_gust", "updraft", "headwind", "stick")
KIND_TITLES = {"side_gust": "Side gust", "updraft": "Updraft", "headwind": "Headwind", "stick": "Stick"}
DEFAULTS = {"side_gust": (3.0, 1.0), "updraft": (3.0, 1.0), "headwind": (3.0, 1.0), "stick": (2.0, 0.5)}
LEAD_IN = 1.0  # s of calm flight before the disturbance
DISTURB_SECONDS = 20.0  # after it starts
LEVEL_BANK = 2.0  # degrees: wings level again when the bank stays within this
LANE_SPANS = 2.0  # a comparison flies this many spans to the right

# the speed scrubber
SPEED_STEP = 0.25  # m/s between samples
MAX_SPEEDS = 200
STALL_LEAD = 0.85  # the slider starts this far below the stall, so its red shows
ASSUMED_CL_MAX = 0.8  # a flying wing's trimmed maximum lift at model sizes (research §3: 0.7 to 0.9)
EXTRAPOLATE = 6.0  # degrees past the analysed angles the trim may reach towards an assumed stall
SLOW_MARGIN = 1.23  # slow below this times the stall speed (FAR 25.125's approach speed, 1.23 V_SR)
TWITCHY_G_PER_DEGREE = 0.5  # twitchy in pitch when a degree of elevon changes the load by this many g
DEFAULT_TRAVEL = 15.0  # degrees, as analysis.Request.travel


class NoMotion(ValueError):
    """What a track needs is not in the results; the message says what,
    in plain words. ``cause`` names it for what the user can do about it
    (Flow's refusals): ``old`` (a report from before its
    flight could play), ``tunnel`` (the wind tunnel's results), ``stability``
    (none worked out), ``inertia``, ``mode`` (not in the results),
    ``no_controls`` (no body is a control surface), ``no_power`` (no power
    from them), ``polar``, ``lift``, ``trim``."""

    def __init__(self, message: str, cause: str = ""):
        super().__init__(message)
        self.cause = cause


# an aircraft without control surfaces: what needs
# them says so, not that something did not run
NO_CONTROLS = (("%s, and this aircraft does not have any. Give a body the Control "
                "surface role in the Flight simulation's Aircraft settings."))


def no_stability(results: FlightResults) -> Optional[str]:
    """Why ``results`` has no stability to fly, in words true to what ran;
    None when it has it: the derivatives and the point they are at.
    That point is ``stability_trim`` (``cruise`` in results from before
    it): a wing with nothing to trim with has no ``cruise`` but is held
    at its lift there, and its modes are worked out at it."""
    if results.derivatives is not None and (results.stability_trim or results.cruise) is not None:
        return None
    if results.engine == TUNNEL_ENGINE:
        return (("Playing the flight needs the stability at cruise, which the wind "
                 "tunnel does not calculate. Run a Flight Analysis."))
    said = "Stability could not be computed: "
    why = next((w[len(said):] for w in results.warnings if w.startswith(said)), None)
    if why is None and len(results.polar) < 2:
        why = "The polar has fewer than two angles"
    elif why is None and results.derivatives is None:
        why = ("There was no speed to calculate it at. See the warnings in the analysis "
               "for the reason.")
    elif why is None:
        why = "The speed is missing from the analysis"
    else:
        why = why[:1].upper() + why[1:]
    return "The stability at cruise could not be calculated. %s." % why.rstrip(".")


# ----------------------------------------------------------------- numbers


def _r(v: float, places: int) -> float:
    out = round(float(v), places)
    return 0.0 if out == 0.0 else out  # no -0.0


def _flat(values: Sequence[Sequence[float]], places: int) -> List[float]:
    return [_r(x, places) for v in values for x in v]


def _secs(s: float) -> str:
    s = abs(s)
    if s < 1.0:
        return "%.2f s" % s
    if s < 10.0:
        return "%.1f s" % s
    return "%.0f s" % s


def _num(v: float, unit: str = "") -> str:
    a = abs(v)
    text = "%.2f" % a if a < 1.0 else ("%.1f" % a if a < 10.0 else "%.0f" % a)
    return text + unit


def _finite(v: Optional[float]) -> Optional[float]:
    return v if v is not None and math.isfinite(v) else None


# -------------------------------------------------------------- rotations


def _qmul(a: Sequence[float], b: Sequence[float]) -> Tuple[float, float, float, float]:
    aw, ax, ay, az = a
    bw, bx, by, bz = b
    return (
        aw * bw - ax * bx - ay * by - az * bz,
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
    )


def _qaxis(axis: int, angle: float) -> Tuple[float, float, float, float]:
    c, s = math.cos(0.5 * angle), math.sin(0.5 * angle)
    out = [c, 0.0, 0.0, 0.0]
    out[1 + axis] = s
    return (out[0], out[1], out[2], out[3])


def _attitude(psi: float, theta: float, phi: float, alpha0: float) -> Tuple[float, float, float, float]:
    """The part's rotation in the track's frame: heading, pitch and bank
    of the stability axes (x forward, y right, z down; Euler's z-y-x),
    the body pitched up by the trim angle within them, then moved to the
    aircraft axes (x back, z up: a half turn about y, which flips the
    rotation's x and z)."""
    q = _qmul(_qmul(_qmul(_qaxis(2, psi), _qaxis(1, theta)), _qaxis(0, phi)), _qaxis(1, alpha0))
    return (q[0], -q[1], q[2], -q[3])


def rotate(q: Sequence[float], v: Sequence[float]) -> Vec3:
    """``v`` turned by the unit quaternion ``q`` (w, x, y, z)."""
    w, x, y, z = q
    # v + 2 w (u x v) + 2 u x (u x v), u the vector part
    cx, cy, cz = y * v[2] - z * v[1], z * v[0] - x * v[2], x * v[1] - y * v[0]
    dx, dy, dz = y * cz - z * cy, z * cx - x * cz, x * cy - y * cx
    return (v[0] + 2.0 * (w * cx + dx), v[1] + 2.0 * (w * cy + dy), v[2] + 2.0 * (w * cz + dz))


def _euler_matrix(psi: float, theta: float, phi: float) -> Tuple[Tuple[float, ...], ...]:
    cps, sps = math.cos(psi), math.sin(psi)
    cth, sth = math.cos(theta), math.sin(theta)
    cph, sph = math.cos(phi), math.sin(phi)
    return (
        (cth * cps, sph * sth * cps - cph * sps, cph * sth * cps + sph * sps),
        (cth * sps, sph * sth * sps + cph * cps, cph * sth * sps - sph * cps),
        (-sth, sph * cth, cph * cth),
    )


# ------------------------------------------------------------ the model


@dataclass
class Surface:
    """A control surface as a track gives it: its hinge ordered so a
    positive angle (a right-handed turn about the axis from ``hinge[0]``
    to ``hinge[1]``) is trailing edge down, and its mix."""

    name: str
    hinge: Tuple[Vec3, Vec3]
    mix: Dict[str, float]

    @staticmethod
    def of(c: ControlSurface) -> "Surface":
        a, b = c.hinge
        # about an axis pointing to the right wing (+y), a right-handed
        # turn takes the trailing edge (behind, +x) down
        if b[1] < a[1]:
            a, b = b, a
        return Surface(c.name, (a, b), dict(c.mix))

    def angle(self, inputs: Dict[str, float]) -> float:
        return sum(self.mix.get(k, 0.0) * v for k, v in inputs.items())


def surfaces(aircraft: Aircraft) -> List[Surface]:
    return [Surface.of(c) for c in aircraft.controls]


@dataclass
class _Run:
    """A simulation's samples: times, the eight states, heading and the
    position (earth axes x forward, y right, z down, from the start)."""

    t: List[float]
    states: List[List[float]]
    psi: List[float]
    pos: List[Tuple[float, float, float]]
    wind: List[Tuple[float, float, float]]
    inputs: List[Dict[str, float]]

    def cut(self, n: int) -> "_Run":
        return _Run(self.t[:n], self.states[:n], self.psi[:n], self.pos[:n], self.wind[:n], self.inputs[:n])


Inputs = Callable[[float], Dict[str, float]]
Wind = Callable[[float], Tuple[float, float, float]]


class LinearFlight:
    """The linearised flight at cruise (see the module header). ``name``
    names it in a comparison (the simulation's name)."""

    def __init__(self, results: FlightResults, aircraft: Aircraft, air: Optional[Air] = None, name: str = ""):
        missing = no_stability(results)
        if missing is not None:
            raise NoMotion(missing, "tunnel" if results.engine == TUNNEL_ENGINE else "stability")
        if aircraft.mass is None or not aircraft.mass.has_inertia:
            raise NoMotion("Playing the flight needs the weight and the inertia.", "inertia")
        self.results = results
        self.aircraft = aircraft
        self.air = air or Air()
        self.name = name or aircraft.name
        # the point the derivatives are at: the stability engine's own trim
        # when another engine gave them, else cruise
        trim = results.stability_trim or results.cruise
        self.trim = trim
        self.u0 = trim.speed
        self.alpha0 = math.radians(trim.alpha)
        self.cg: Vec3 = aircraft.mass.cg
        self.span = results.reference.span
        d, mass, ref, air = results.derivatives, aircraft.mass, results.reference, self.air
        self.lon = longitudinal(d, mass, ref, air, trim)
        self.lat = lateral(d, mass, ref, air, trim)
        self.lon_roots = eigenvalues(self.lon)
        self.lat_roots = eigenvalues(self.lat)
        self.fastest = max(abs(z) for z in self.lon_roots + self.lat_roots)
        self.columns_per_rad: Dict[str, Dict[str, float]] = {}
        self.columns = {k: self._control_columns(k) for k in INPUTS}
        self.trim_inputs = {"pitch": trim.pitch}
        self.surfaces = surfaces(aircraft)
        pitch = results.control_power.get("pitch")
        if pitch is not None and abs(pitch.Cm) > 1e-9 and len(results.polar) >= 2:
            self.cl_max = stall(results, pitch, aircraft, self.air)["CL"]
        else:
            self.cl_max = ASSUMED_CL_MAX

    def _control_columns(self, name: str) -> Tuple[List[float], List[float]]:
        """How one radian of a pilot input moves the states (the
        dimensional forms of ``modes.longitudinal`` and ``lateral``)."""
        r = self.results
        per_rad = dict(r.derivatives.controls.get(name, {})) if r.derivatives else {}
        if not per_rad and name in r.control_power:
            cp: ControlPower = r.control_power[name]
            per_rad = {k: getattr(cp, k) * 180.0 / math.pi for k in ("CL", "Cm", "Cl", "Cn")}
        self.columns_per_rad[name] = per_rad
        mass, ref, d = self.aircraft.mass, r.reference, r.derivatives
        u0 = self.u0
        qd = 0.5 * self.air.density * u0 * u0
        s, c, b, m = ref.area, ref.chord, ref.span, mass.mass
        ix, iy, iz, ixz = stability_inertia(mass, self.trim.alpha)
        xd = -per_rad.get("CD", 0.0) * qd * s / m
        zd = -per_rad.get("CL", 0.0) * qd * s / m
        md = per_rad.get("Cm", 0.0) * qd * s * c / iy
        zwd = -d["CL_adot"] * c / (2.0 * u0) * qd * s / (m * u0)
        mwd = d["Cm_adot"] * c / (2.0 * u0) * qd * s * c / (u0 * iy)
        f = 1.0 / (1.0 - zwd)
        lon = [xd, zd * f, md + mwd * zd * f, 0.0]
        yd = per_rad.get("CY", 0.0) * qd * s / m
        ld = per_rad.get("Cl", 0.0) * qd * s * b
        nd = per_rad.get("Cn", 0.0) * qd * s * b
        gamma = ix * iz - ixz * ixz
        lat = [yd, (iz * ld + ixz * nd) / gamma, (ixz * ld + ix * nd) / gamma, 0.0]
        return lon, lat

    # -- simulation

    def _derivative(
        self, y: Sequence[float], inputs: Dict[str, float], wind: Tuple[float, float, float]
    ) -> List[float]:
        u, w, q, th, v, p, r, ph = y[0:8]
        ug, vg, wg = wind
        # the air's own motion enters only where the aerodynamics do:
        # the u, w and v columns are all aerodynamic
        ua, wa, va = u - ug, w - wg, v - vg
        lon, lat = self.lon, self.lat
        out = [
            lon[0][0] * ua + lon[0][1] * wa + lon[0][2] * q + lon[0][3] * th,
            lon[1][0] * ua + lon[1][1] * wa + lon[1][2] * q + lon[1][3] * th,
            lon[2][0] * ua + lon[2][1] * wa + lon[2][2] * q + lon[2][3] * th,
            q,
            lat[0][0] * va + lat[0][1] * p + lat[0][2] * r + lat[0][3] * ph,
            lat[1][0] * va + lat[1][1] * p + lat[1][2] * r + lat[1][3] * ph,
            lat[2][0] * va + lat[2][1] * p + lat[2][2] * r + lat[2][3] * ph,
            p,
        ]
        for k, deg in inputs.items():
            if deg:
                rad = math.radians(deg)
                cl, cr = self.columns[k]
                for i in range(4):
                    out[i] += cl[i] * rad
                    out[4 + i] += cr[i] * rad
        # the path: the heading turns at the yaw rate; the velocity
        # (trim speed plus u, v, w) turned by the attitude
        psi = y[8]
        rm = _euler_matrix(psi, th, ph)
        vel = (self.u0 + u, v, w)
        out.append(r)
        for i in range(3):
            out.append(rm[i][0] * vel[0] + rm[i][1] * vel[1] + rm[i][2] * vel[2])
        return out

    def simulate(
        self,
        start: Sequence[float],
        duration: float,
        rate: float,
        inputs: Optional[Inputs] = None,
        wind: Optional[Wind] = None,
    ) -> _Run:
        """From the eight states ``start`` (departures from trim), for
        ``duration`` seconds, ``rate`` samples a second; ``inputs(t)``
        the pilot's inputs in degrees beyond trim, ``wind(t)`` the air's
        velocity (earth axes x forward, y right, z down, m/s)."""
        no_inputs: Dict[str, float] = {}
        calm = (0.0, 0.0, 0.0)
        fi = inputs or (lambda t: no_inputs)
        fw = wind or (lambda t: calm)
        n = int(round(duration * rate))
        dt = 1.0 / rate
        sub = max(1, int(math.ceil(dt * self.fastest / STEP_SIZE)))
        h = dt / sub
        y = list(start) + [0.0, 0.0, 0.0, 0.0]
        run = _Run([], [], [], [], [], [])

        def keep(t: float) -> None:
            run.t.append(t)
            run.states.append(y[0:8])
            run.psi.append(y[8])
            run.pos.append((y[9], y[10], y[11]))
            run.wind.append(fw(t))
            run.inputs.append(fi(t))

        def f(t: float, s: Sequence[float]) -> List[float]:
            return self._derivative(s, fi(t), fw(t))

        keep(0.0)
        for i in range(n):
            t = i * dt
            for j in range(sub):
                t0 = t + j * h
                k1 = f(t0, y)
                k2 = f(t0 + 0.5 * h, [a + 0.5 * h * b for a, b in zip(y, k1)])
                k3 = f(t0 + 0.5 * h, [a + 0.5 * h * b for a, b in zip(y, k2)])
                k4 = f(t0 + h, [a + h * b for a, b in zip(y, k3)])
                y = [a + h / 6.0 * (b1 + 2.0 * b2 + 2.0 * b3 + b4) for a, b1, b2, b3, b4 in zip(y, k1, k2, k3, k4)]
            keep((i + 1) * dt)
        return run

    # -- poses

    def poses(self, run: _Run) -> dict:
        """The run's poses in the track's frame: positions of the pivot
        (m) and attitudes (quaternions), flat, rounded."""
        cx, cy, cz = self.cg
        positions = []
        attitudes = []
        prev = None
        for st, psi, (x, y, z) in zip(run.states, run.psi, run.pos):
            positions.append((cx - x, cy + y, cz - z))
            q = _attitude(psi, st[3], st[7], self.alpha0)
            if prev is not None and sum(a * b for a, b in zip(prev, q)) < 0.0:
                q = (-q[0], -q[1], -q[2], -q[3])
            prev = q
            attitudes.append(q)
        lo = [min(p[i] for p in positions) for i in range(3)]
        hi = [max(p[i] for p in positions) for i in range(3)]
        return {
            "position": _flat(positions, 4),
            "attitude": _flat(attitudes, 5),
            "extent": {"min": [_r(v, 3) for v in lo], "max": [_r(v, 3) for v in hi]},
        }

    def surface_tracks(self, run: Optional[_Run] = None) -> List[dict]:
        """Each control surface's turn about its hinge (degrees, trailing
        edge down positive): one value when it holds its trim."""
        out = []
        for s in self.surfaces:
            if run is None or not any(run.inputs):
                angles = [_r(s.angle(self.trim_inputs), 2)]
            else:
                angles = []
                for extra in run.inputs:
                    total = dict(self.trim_inputs)
                    for k, v in extra.items():
                        total[k] = total.get(k, 0.0) + v
                    angles.append(_r(s.angle(total), 2))
            out.append({"name": s.name, "hinge": [[_r(v, 5) for v in s.hinge[0]], [_r(v, 5) for v in s.hinge[1]]],
                        "angle": angles})
        return out

    def frame(self) -> dict:
        return {
            "axes": "aircraft",
            "units": "m",
            "forward": [-1.0, 0.0, 0.0],
            "up": [0.0, 0.0, 1.0],
            "right": [0.0, 1.0, 0.0],
            "pivot": [_r(v, 5) for v in self.cg],
            "level": _r(self.cg[2], 5),
            "speed": _r(self.u0, 3),
        }


# ------------------------------------------------------------- the modes


def _mode_root(fl: LinearFlight, name: str) -> Tuple[str, complex]:
    mode = fl.results.mode(name)
    if mode is None:
        raise NoMotion("The analysis does not have a %s mode." % TITLES.get(name, name), "mode")
    return STARTS[name][0], complex(mode.real, mode.imag)


def mode_start(fl: LinearFlight, name: str) -> Tuple[List[float], str]:
    """The eight states the mode starts from, along its shape, and what
    that is in plain words. The phase is chosen so the named state
    starts at its full size (a cosine): the disturbance is that state's,
    the others as the mode carries them with it."""
    if name not in STARTS:
        raise NoMotion("No flight mode named %r." % name, "mode")
    sub, root = _mode_root(fl, name)
    _, k, size, unit = STARTS[name]
    a = fl.lon if sub == "lon" else fl.lat
    vec = eigenvector(a, root)
    if unit == "deg":
        amount = math.radians(size)
        if name == "dutch roll":
            amount = fl.u0 * math.tan(amount)  # sideslip: v = V tan(beta)
    else:
        amount = size
    c = amount / vec[k]
    part = [(c * z).real for z in vec]
    states = part + [0.0] * 4 if sub == "lon" else [0.0] * 4 + part
    if name == "short period":
        words = "Nose pushed up by %g°" % size
    elif name == "phugoid":
        words = "Started %g m/s too fast" % size
    elif name == "dutch roll":
        words = "Pushed sideways by %g°, with the air from the right" % size
    elif name == "roll":
        p = math.degrees(states[5])
        words = "Banked %g° right, rolling %s at %.0f°/s" % (size, "left" if p < 0 else "right", abs(p))
    else:
        words = "Banked %g° right" % size
    return states, words


def _mode_timing(root: complex) -> Tuple[float, float, Optional[float]]:
    """(duration, rate, period) for a mode with this root."""
    sigma, omega = root.real, abs(root.imag)
    half = math.log(2.0) / abs(sigma) if abs(sigma) > 1e-9 else float("inf")
    if omega > 1e-9:
        period = 2.0 * math.pi / omega
        duration = min(PERIODS * period, HALVINGS * half)
        duration = max(duration, period)
        need = SAMPLES_PER_PERIOD / period
    else:
        period = None
        duration = (REAL_HALVINGS if sigma < 0 else REAL_DOUBLINGS) * half
        need = SAMPLES_PER_TIME_CONSTANT * abs(sigma)
    duration = min(max(duration, MIN_DURATION), MAX_DURATION)
    rate = SAMPLE_RATE * math.ceil(max(need, SAMPLE_RATE) / SAMPLE_RATE)
    return duration, min(rate, MAX_RATE), period


def _beyond(fl: LinearFlight, st: Sequence[float]) -> Optional[str]:
    """Which small-motion limit the states are past, in words, or None."""
    u, w, _, th, v, _, _, ph = st
    if abs(math.degrees(ph)) > LIMITS["bank"]:
        return "%g° of bank" % LIMITS["bank"]
    if abs(math.degrees(th)) > LIMITS["pitch"]:
        return "%g° of pitch" % LIMITS["pitch"]
    if abs(math.degrees(math.atan2(v, fl.u0))) > LIMITS["sideslip"]:
        return "%g° of sideslip" % LIMITS["sideslip"]
    if abs(math.degrees(math.atan2(w, fl.u0))) > LIMITS["angle"]:
        return "%g° more or less angle to the air" % LIMITS["angle"]
    if abs(u) > LIMITS["speed"] * fl.u0:
        return "%.0f%% faster or slower" % (100 * LIMITS["speed"])
    return None


def _turn(run: _Run) -> float:
    """The biggest turn of the part from its trimmed attitude, degrees."""
    return max(max(abs(st[3]), abs(st[7]), abs(psi)) for st, psi in zip(run.states, run.psi)) * 180.0 / math.pi


def suggested_factor(turn: float) -> int:
    """Motion xN: the largest factor keeping the turn within
    ``TARGET_TURN`` degrees (1 when it is already as big)."""
    best = 1
    for f in FACTORS:
        if f * turn <= TARGET_TURN:
            best = f
    return best


def _active(duration: float, sigma: float) -> float:
    """How long a mode takes to show itself: until it has halved three
    (four, when it does not swing) times, or the whole run when it grows
    or barely changes."""
    if sigma >= -1e-9:
        return duration
    return min(duration, REAL_HALVINGS * math.log(2.0) / -sigma)


def _ghosts(duration: float, period: Optional[float], sigma: float) -> List[float]:
    """When to leave faint copies, while the mode is still moving it
    (``_active``): a quarter period apart (at most ``MAX_GHOSTS``, spread
    wider in quarter periods); a mode that does not swing,
    ``GHOSTS_REAL`` + 1 evenly over that time."""
    active = _active(duration, sigma)
    if period is not None:
        step = period / 4.0
        while active / step > MAX_GHOSTS:
            step += period / 4.0
    else:
        step = active / GHOSTS_REAL
    out = []
    t = 0.0
    while t <= active + 1e-9:
        # never past the time axis's end (rounded to 4 places): a ghost
        # at the run's end rounded to 3 can be
        out.append(min(_r(t, 3), _r(duration, 4)))
        t += step
    return out


def _heights(run: _Run) -> Tuple[float, float]:
    """(gained, lost) height from the start, metres, both positive."""
    zs = [-p[2] for p in run.pos]
    return max(0.0, max(zs)), max(0.0, -min(zs))


def _sig(v: float, digits: int) -> str:
    """``v`` to ``digits`` significant figures (as common.fmt)."""
    if v == 0 or not math.isfinite(v):
        return "0" if v == 0 else "\u2014"
    mag = int(math.floor(math.log10(abs(v))))
    return "%.*f" % (max(0, digits - 1 - mag), v)


def _seconds(t: float) -> str:
    """As the report gives a time (flight_report.seconds)."""
    if t < 1.0:
        return "%s s" % _sig(t, 1)
    if t < 10.0:
        return "%s s" % _sig(t, 2)
    return "%d s" % round(t)


def mode_words(name: str, real: float, imag: float) -> Dict[str, str]:
    """The mode in the report's words and tone, so the view's caption
    reads as its row in the report's Flight modes does
    (flight_report.mode_words; a test holds the two together): a nod, a
    swoop, a wag, rolling to a stop, a spiral; how soon it dies away
    (95% gone) or how fast it doubles."""
    period = 2.0 * math.pi / imag if imag > 1e-9 else None
    if real < 0:
        gone = 3.0 / -real
        if name == "roll":
            return {"tone": "good", "text": "stops rolling %s after the stick centres" % _seconds(1.0 / -real)}
        if name == "spiral":
            return {"tone": "good", "text": "straightens out by itself in about %s" % _seconds(gone)}
        what = {"short period": "a quick nod", "phugoid": "a slow swoop", "dutch roll": "a wag"}.get(name, "a wobble")
        every = " every %s" % _seconds(period) if period else ""
        settle = "settles in %s" if gone < 5 else "dies away in about %s"
        return {"tone": "good", "text": "%s%s, %s" % (what, every, settle % _seconds(gone))}
    doubling = math.log(2.0) / real if real > 1e-12 else math.inf
    if doubling == math.inf:
        if name == "spiral":
            return {"tone": "warning", "text": "stays at the same bank angle"}
        return {"tone": "warning", "text": "does not die away"}
    if name == "spiral":
        if doubling > 10.0:
            return {"tone": "warning", "text": ("slowly tightens, doubling in %s, and is "
                                                "easy to correct") % _seconds(doubling)}
        return {"tone": "error", "text": "tightens quickly, doubling in %s, and is hard to fly" % _seconds(doubling)}
    what = {"short period": "the nod", "phugoid": "the swoop", "dutch roll": "the wag",
            "roll": "the roll"}.get(name, "it")
    return {"tone": "warning" if doubling > 5.0 else "error",
            "text": "%s grows, doubling in %s" % (what, _seconds(doubling))}


def height_label(gained: float, lost: float) -> str:
    """The height lost or gained, in real units, for the view's label."""
    parts = []
    if gained >= 0.01:
        parts.append("+%s m" % _num(gained))
    if lost >= 0.01:
        parts.append("\u2212%s m" % _num(lost))
    return ", ".join(parts) or "0 m"


def mode_track(fl: LinearFlight, name: str, factor: Optional[int] = None) -> dict:
    """One flight mode played (design 1A): ``factor``: Motion xN to send beside the real one (None:
    ``suggested_factor``; 1: none)."""
    states, words = mode_start(fl, name)
    _, root = _mode_root(fl, name)
    duration, rate, period = _mode_timing(root)
    run = fl.simulate(states, duration, rate)
    stopped = None
    for i, st in enumerate(run.states):
        why = _beyond(fl, st)
        if why is not None and root.real > 0:
            run = run.cut(i + 1)
            stopped = why
            break
    duration = run.t[-1]
    turn = _turn(run)
    n = suggested_factor(turn) if factor is None else max(1, int(factor))
    gained, lost = _heights(run)
    sigma = root.real
    half = math.log(2.0) / -sigma if abs(sigma) > 1e-9 else None
    if name == "phugoid":
        trace = {"id": "height", "label": "Height", "unit": "m", "values": [_r(-p[2], 3) for p in run.pos]}
    elif name == "short period":
        trace = {"id": "pitch", "label": "Pitch", "unit": "°",
                 "values": [_r(math.degrees(st[3]), 3) for st in run.states]}
    else:
        trace = {"id": "bank", "label": "Bank", "unit": "°",
                 "values": [_r(math.degrees(st[7]), 3) for st in run.states]}
    bank = max(abs(math.degrees(st[7])) for st in run.states)
    mode = fl.results.mode(name)
    said = mode_words(name, mode.real, mode.imag)
    caption = {
        "title": TITLES[name],
        "tone": said["tone"],
        "words": said["text"],
        "start": words,
        "period": _r(period, 3) if period is not None else None,
        "half_time": _r(half, 3) if half is not None else None,
        "grows": sigma > 0,
        "height": {"gained": _r(gained, 2), "lost": _r(lost, 2)},
        "height_label": height_label(gained, lost),
        "bank": _r(bank, 1),
        "heading": _r(math.degrees(run.psi[-1]), 1),
        "stopped": ("Stopped at %s, because larger motions cannot be calculated" % stopped) if stopped else None,
    }
    track = {
        "format": FORMAT,
        "kind": "mode",
        "id": name.replace(" ", "_"),
        "title": TITLES[name],
        "view": VIEWS[name],
        "frame": fl.frame(),
        "axis": {"quantity": "time", "unit": "s", "values": [_r(t, 4) for t in run.t]},
        "pose": fl.poses(run),
        "surfaces": fl.surface_tracks(),
        "ghosts": _ghosts(duration, period, sigma),
        "trail": {"of": "pivot", "fade": _r(max(2.0 * period, 3.0) if period else duration, 2)},
        "traces": [trace],
        "caption": caption,
        "motion": {"factor": 1, "suggested": suggested_factor(turn)},
    }
    if n > 1:
        big = fl.simulate([n * s for s in states], duration, rate)
        track["exaggerated"] = dict(fl.poses(big), factor=n)
        track["motion"]["factor"] = n
    return track


def mode_tracks(fl: LinearFlight) -> List[dict]:
    """Every mode the analysis found, in its order."""
    return [mode_track(fl, m.name) for m in fl.results.modes if m.name in STARTS]


# ------------------------------------------------------------- disturb it


@dataclass
class Disturbance:
    """What hits it (design 2). ``what``: one of ``KINDS``. ``strength``:
    m/s for a gust (positive: from the left for a side gust, up for an
    updraft, from ahead for a headwind; negative the other way), degrees
    of elevon for the stick (pitch: positive pulls, trailing edges up,
    nose up; roll: positive rolls right). ``lasting``: seconds, the gust
    or the stick rising smoothly to its strength and back (a
    one-minus-cosine, the shape gust standards use). ``axis``: the
    stick's, pitch or roll. None takes ``DEFAULTS``."""

    what: str
    strength: Optional[float] = None
    lasting: Optional[float] = None
    axis: str = "pitch"

    def __post_init__(self):
        if self.what not in KINDS:
            raise ValueError("a disturbance is one of %s" % ", ".join(KINDS))
        if self.axis not in ("pitch", "roll"):
            raise ValueError("the stick's axis is pitch or roll")
        s, l = DEFAULTS[self.what]
        self.strength = s if self.strength is None else float(self.strength)
        self.lasting = l if self.lasting is None else float(self.lasting)
        if not (self.lasting > 0.0):
            raise ValueError("a disturbance lasts some time")

    def shape(self, t: float, start: float) -> float:
        """0 to 1 to 0 over ``lasting`` from ``start``."""
        x = (t - start) / self.lasting
        if x <= 0.0 or x >= 1.0:
            return 0.0
        return 0.5 * (1.0 - math.cos(2.0 * math.pi * x))

    @property
    def unit(self) -> str:
        return "°" if self.what == "stick" else "m/s"

    def words(self) -> str:
        s, l = self.strength, self.lasting
        a = _num(abs(s))
        if self.what == "side_gust":
            return "A %s m/s gust from the %s, over %s" % (a, "left" if s >= 0 else "right", _secs(l))
        if self.what == "updraft":
            return "A %s m/s %s, over %s" % (a, "updraft" if s >= 0 else "downdraft", _secs(l))
        if self.what == "headwind":
            return "A %s m/s %s, over %s" % (a, "headwind" if s >= 0 else "tailwind", _secs(l))
        if self.axis == "pitch":
            return "The stick %s %s° for %s" % ("pulled" if s >= 0 else "pushed", a, _secs(l))
        return "The stick %s° %s for %s" % (a, "right" if s >= 0 else "left", _secs(l))

    def wind(self, start: float) -> Wind:
        s = self.strength
        if self.what == "side_gust":
            vec = (0.0, s, 0.0)  # from the left: the air moves to the right
        elif self.what == "updraft":
            vec = (0.0, 0.0, -s)  # up is -z in earth axes x forward, z down
        elif self.what == "headwind":
            vec = (-s, 0.0, 0.0)  # from ahead: the air moves back
        else:
            vec = (0.0, 0.0, 0.0)
        return lambda t: (vec[0] * self.shape(t, start), vec[1] * self.shape(t, start), vec[2] * self.shape(t, start))

    def inputs(self, start: float) -> Optional[Inputs]:
        if self.what != "stick":
            return None
        if self.axis == "pitch":
            # model.ControlSurface: the pitch input is trailing edges down
            # (nose down) positive; a pull is the other way
            return lambda t: {"pitch": -self.strength * self.shape(t, start)}
        return lambda t: {"roll": self.strength * self.shape(t, start)}


def _level_after(run: _Run, start: float) -> Optional[float]:
    """Seconds after ``start`` until the bank stays within
    ``LEVEL_BANK``: 0 when it never left it, None when it is not back by
    the end."""
    banks = [abs(math.degrees(st[7])) for st in run.states]
    if banks[-1] > LEVEL_BANK:
        return None
    last = None
    for t, b in zip(run.t, banks):
        if b > LEVEL_BANK:
            last = t
    return 0.0 if last is None else max(0.0, last - start)


def _peak(values: Sequence[float]) -> float:
    return max(values, key=abs) if values else 0.0


def _departs(fl: LinearFlight, run: _Run) -> Optional[Tuple[int, str]]:
    """The first sample where the motion itself leaves the small motions
    the model holds for (bank, pitch, speed), and which; None if never.
    The air's angle is the stall's business (``lift``)."""
    for i, st in enumerate(run.states):
        if abs(math.degrees(st[7])) > LIMITS["bank"]:
            return i, "banks past %g°" % LIMITS["bank"]
        if abs(math.degrees(st[3])) > LIMITS["pitch"]:
            return i, "pitches past %g°" % LIMITS["pitch"]
        if abs(st[0]) > LIMITS["speed"] * fl.u0:
            return i, "speed changes by more than %.0f%%" % (100 * LIMITS["speed"])
    return None


def lift(fl: LinearFlight, run: _Run) -> List[float]:
    """The lift coefficient at each sample: the trim's, plus the lift
    slope times the change of the angle the air meets it at (the gust's
    included), plus what the pitch input and the pitch rate add."""
    d = fl.results.derivatives
    cl_a, cl_q = d["CL_a"], d["CL_q"]
    cl_d = fl.columns_per_rad.get("pitch", {}).get("CL", 0.0)
    c = fl.results.reference.chord
    out = []
    for st, wd, extra in zip(run.states, run.wind, run.inputs):
        u, w, q = st[0], st[1], st[2]
        da = math.atan2(w - wd[2], fl.u0 + u - wd[0])
        out.append(fl.trim.CL + cl_a * da + cl_q * q * c / (2.0 * fl.u0)
                   + cl_d * math.radians(extra.get("pitch", 0.0)))
    return out


def verdicts(
    fl: LinearFlight, run: _Run, start: float, after: float, departed: Optional[Tuple[float, str]] = None
) -> dict:
    """The report's table for one run: rolls at most, wings level again
    after, off course after ``after`` seconds from the disturbance's
    start (or where the run stopped), height, pitch at most, speed change
    through the air; and whether it stalls (``lift`` past the stall's,
    ``LinearFlight.cl_max``) or departs (``LIMITS``: the run stops there),
    beyond which only a full simulation can say."""
    banks = [math.degrees(st[7]) for st in run.states]
    roll = _peak(banks)
    level = None if departed else _level_after(run, start)
    rate = (len(run.t) - 1) / run.t[-1] if run.t[-1] > 0 else 1.0
    at = min(len(run.t) - 1, max(0, int(round((start + after) * rate))))
    off = run.pos[at][1]
    heading = math.degrees(run.psi[at])
    heights = [-p[2] for p in run.pos]
    height_end, height_peak = heights[at], _peak(heights[: at + 1])
    pitch = _peak([math.degrees(st[3]) for st in run.states])
    air_speed = [st[0] - wd[0] for st, wd in zip(run.states, run.wind)]
    speed = _peak(air_speed)
    when = max(0.0, run.t[at] - start)
    cls = lift(fl, run)
    top = max(cls)
    stalled = next((t for t, cl in zip(run.t, cls) if cl > fl.cl_max), None)
    out = {
        "roll_max": {"value": _r(roll, 2), "unit": "°",
                     "text": ("Rolls %s° %s at most" % (_num(roll), "right" if roll >= 0 else "left"))
                     if abs(roll) >= 0.05 else "Does not roll"},
        "level_after": {"value": _r(level, 2) if level is not None else None, "unit": "s", "threshold": LEVEL_BANK,
                        "text": ("Wings level again after %s" % _secs(level)) if level
                        else ("Wings stay level (within %g°)" % LEVEL_BANK) if level is not None
                        else ("Goes out of control before its wings are level again" if departed
                              else "The wings are not level again within %s" % _secs(when))},
        "off_course": {"value": _r(off, 2), "unit": "m", "after": _r(when, 2),
                       "text": ("%s m %s of its course after %s" % (_num(off), "right" if off >= 0 else "left",
                                                                   _secs(when)))
                       if abs(off) >= 0.05 else "Back on course after %s" % _secs(when)},
        "heading": {"value": _r(heading, 2), "unit": "°", "after": _r(when, 2),
                    "text": ("Heading %s° %s after %s" % (_num(heading), "right" if heading >= 0 else "left",
                                                         _secs(when)))
                    if abs(heading) >= 0.05 else "Heading unchanged"},
        "height": {"value": _r(height_end, 2), "peak": _r(height_peak, 2), "unit": "m", "after": _r(when, 2),
                   "text": ("%s %s m after %s (%s m at most)" % ("Gains" if height_end >= 0 else "Loses",
                                                               _num(height_end), _secs(when), _num(height_peak)))
                   if abs(height_peak) >= 0.05 else "Holds its height"},
        "pitch_max": {"value": _r(pitch, 2), "unit": "°",
                      "text": ("Pitches %s° nose %s at most" % (_num(pitch), "up" if pitch >= 0 else "down"))
                      if abs(pitch) >= 0.05 else "Does not pitch"},
        "speed": {"value": _r(speed, 2), "end": _r(air_speed[at], 2), "unit": "m/s",
                  "text": ("Through the air %s m/s %s at most" % (_num(speed), "faster" if speed >= 0 else "slower"))
                  if abs(speed) >= 0.05 else "Holds its speed"},
        "stall": {"value": _r(max(0.0, stalled - start), 2) if stalled is not None else None, "unit": "s",
                  "CL": _r(top, 3), "CL_max": _r(fl.cl_max, 3),
                  "text": (("Stalls after %s, when it needs %.0f%% of the wing's maximum "
                            "lift. The motion after that cannot be calculated.")
                           % (_secs(max(0.0, stalled - start)), 100 * top / fl.cl_max))
                  if stalled is not None
                  else "Does not stall (uses at most %.0f%% of the wing's maximum lift)"
                  % (100 * top / fl.cl_max)},
        "departs": {"value": _r(max(0.0, departed[0] - start), 2) if departed else None, "unit": "s",
                    "text": (("The aircraft %s after %s. The motion is only shown up to "
                              "there, because larger motions cannot be calculated.")
                             % (departed[1], _secs(departed[0] - start)))
                    if departed else "Stays within small motions"},
    }
    return out


def _disturbance_run(fl: LinearFlight, d: Disturbance, total: float, rate: float, start: float) -> _Run:
    return fl.simulate([0.0] * 8, total, rate, inputs=d.inputs(start), wind=d.wind(start))


def check_disturbance(fl: LinearFlight, disturbance: Disturbance) -> None:
    """Raises ``NoMotion`` when ``fl`` cannot fly ``disturbance``: the
    stick needs the control surfaces' power on its axis."""
    if disturbance.what == "stick" and not any(fl.columns_per_rad.get(disturbance.axis, {}).values()):
        if not fl.aircraft.controls:
            raise NoMotion(NO_CONTROLS % "The stick moves the control surfaces", "no_controls")
        raise NoMotion(("The analysis does not have the %s power of the control "
                        "surfaces, so the stick cannot be moved.")
                       % disturbance.axis, "no_power")


def disturb(
    fl: LinearFlight,
    disturbance: Disturbance,
    compare: Optional[LinearFlight] = None,
    seconds: float = DISTURB_SECONDS,
    rate: float = SAMPLE_RATE,
    lead_in: float = LEAD_IN,
) -> dict:
    """``disturbance`` hitting trimmed cruise ``lead_in`` seconds into the
    run, flown for ``seconds`` after (design 2); ``compare``: another
    simulation flown through the same, sampled at the same times (the
    axis), in its own lane. A run that departs (``LIMITS``) stops there,
    so it can be shorter than the axis."""
    check_disturbance(fl, disturbance)
    total = lead_in + seconds
    flights = [fl] + ([compare] if compare is not None else [])
    lane = LANE_SPANS * max(f.span for f in flights)
    runs = []
    times: List[float] = []
    for i, f in enumerate(flights):
        run = _disturbance_run(f, disturbance, total, rate, lead_in)
        if len(run.t) > len(times):
            times = run.t
        gone = _departs(f, run)
        departed = None
        if gone is not None:
            run = run.cut(gone[0] + 1)
            departed = (run.t[-1], gone[1])
        banks = [_r(math.degrees(st[7]), 3) for st in run.states]
        runs.append({
            "name": f.name,
            "lane": i,
            "lane_offset": [0.0, _r(lane * i, 3), 0.0],
            "frame": f.frame(),
            "samples": len(run.t),
            "pose": f.poses(run),
            "surfaces": f.surface_tracks(run),
            "ghosts": [],
            "trail": {"of": "pivot", "fade": _r(total, 2)},
            "traces": [
                {"id": "bank", "label": "Bank", "unit": "°", "values": banks},
                {"id": "off_course", "label": "Off course", "unit": "m", "values": [_r(p[1], 3) for p in run.pos]},
                {"id": "height", "label": "Height", "unit": "m", "values": [_r(-p[2], 3) for p in run.pos]},
            ],
            "verdicts": verdicts(f, run, lead_in, seconds, departed),
        })
    shape = [disturbance.strength * disturbance.shape(t, lead_in) for t in times]
    return {
        "format": FORMAT,
        "kind": "disturbance",
        "id": disturbance.what,
        "title": KIND_TITLES[disturbance.what],
        "view": "behind",
        "input": {
            "what": disturbance.what,
            "strength": disturbance.strength,
            "unit": disturbance.unit,
            "lasting": disturbance.lasting,
            "axis": disturbance.axis if disturbance.what == "stick" else None,
            "start": lead_in,
            "words": disturbance.words(),
            "values": [_r(v, 3) for v in shape],
        },
        "marks": [{"t": lead_in, "label": "Hit"}],
        "axis": {"quantity": "time", "unit": "s", "values": [_r(t, 4) for t in times]},
        "runs": runs,
    }


# --------------------------------------------------------- the speed scrubber


def _at(points: Sequence[PolarPoint], alpha: float, attr: str) -> float:
    pts = points
    if alpha <= pts[0].alpha:
        a, b = pts[0], pts[1]
    elif alpha >= pts[-1].alpha:
        a, b = pts[-2], pts[-1]
    else:
        lo, hi = 0, len(pts) - 1
        while hi - lo > 1:
            mid = (lo + hi) // 2
            if pts[mid].alpha <= alpha:
                lo = mid
            else:
                hi = mid
        a, b = pts[lo], pts[hi]
    t = (alpha - a.alpha) / (b.alpha - a.alpha) if b.alpha != a.alpha else 0.0
    return getattr(a, attr) + t * (getattr(b, attr) - getattr(a, attr))


def _trimmed_cl(points: Sequence[PolarPoint], pitch: ControlPower, alpha: float) -> float:
    d = -_at(points, alpha, "Cm") / pitch.Cm
    return _at(points, alpha, "CL") + pitch.CL * d


def stall(
    results: FlightResults, pitch: ControlPower, aircraft: Aircraft, air: Air, given: Optional[float] = None
) -> dict:
    """The stall speed the scrubber starts from, and where it came from:
    ``given`` (an analysis's estimate, such as the wind tunnel's
    ``TunnelFlight.stall.speed``), else where the polar's lift peaks
    (trimmed), else ``ASSUMED_CL_MAX`` (or the most lift the polar
    reached, when that is more: it stalls no sooner)."""
    ref = results.reference
    pts = sorted(results.polar, key=lambda p: p.alpha)
    if given:
        return {"speed": float(given), "source": "given", "CL": None, "alpha": None}
    if len(pts) >= 3:
        top = max(range(len(pts)), key=lambda i: pts[i].CL)
        if top < len(pts) - 1 and pts[top].CL > 0.0:
            cl = _trimmed_cl(pts, pitch, pts[top].alpha)
            return {"speed": level_speed(aircraft, ref, air, cl), "source": "polar", "CL": cl, "alpha": pts[top].alpha}
    reached = _trimmed_cl(pts, pitch, pts[-1].alpha) if pts else 0.0
    cl = max(ASSUMED_CL_MAX, reached)
    return {"speed": level_speed(aircraft, ref, air, cl), "source": "assumed", "CL": cl, "alpha": None}


def _extended(points: Sequence[PolarPoint], by: float) -> List[PolarPoint]:
    """The polar carried on straight past its last angle for ``by``
    degrees, from its last two points (a lattice's is straight; a
    viscous one that has not peaked by then carries on near enough)."""
    pts = list(points)
    if by <= 0.0 or len(pts) < 2:
        return pts
    a, b = pts[-2], pts[-1]
    span = b.alpha - a.alpha
    step = 0.25
    k = 1
    while k * step <= by + 1e-9:
        al = b.alpha + k * step
        t = (al - b.alpha) / span
        vals = {n: getattr(b, n) + t * (getattr(b, n) - getattr(a, n)) for n in ("CL", "CD", "Cm")}
        pts.append(PolarPoint(alpha=al, speed=b.speed, **vals))
        k += 1
    return pts


def twitch(results: FlightResults, pitch: ControlPower) -> Optional[float]:
    """How much a degree of elevon changes the trimmed lift coefficient
    (per degree): its own lift plus the angle it trims to, CL_d + Cm_d /
    static margin (the angle changes by -Cm_d / Cm_a, and Cm_a = -margin
    x CL_a). None when it is unstable in pitch (any touch runs away)."""
    sm = results.static_margin
    if sm is None or sm <= 0.0:
        return None
    return abs(pitch.CL + pitch.Cm / sm)


def speed_track(
    results: FlightResults,
    aircraft: Aircraft,
    air: Optional[Air] = None,
    stall_speed: Optional[float] = None,
    travel: float = DEFAULT_TRAVEL,
    step: float = SPEED_STEP,
) -> dict:
    """The trim at each speed from the stall to top speed (design 3),
    from the polar and the elevons' pitch power (the quick engine's or
    the wind tunnel's results alike), with the zones."""
    air = air or Air()
    pitch = results.control_power.get("pitch")
    if pitch is None or abs(pitch.Cm) < 1e-9:
        if not aircraft.controls:
            raise NoMotion(NO_CONTROLS % ("The speed slider trims the aircraft at each "
                                          "speed with its control surfaces"),
                           "no_controls")
        raise NoMotion(("The speed slider needs the elevon power. Run a Flight Analysis "
                        "with elevons."), "no_power")
    if aircraft.mass is None or len(results.polar) < 2:
        raise NoMotion("The speed slider needs the weight and a polar.", "polar")
    ref = results.reference
    weight = aircraft.mass.weight
    pts = sorted(results.polar, key=lambda p: p.alpha)
    st = stall(results, pitch, aircraft, air, stall_speed)
    v_stall = st["speed"]
    if not math.isfinite(v_stall) or v_stall <= 0.0:
        raise NoMotion("The wing does not make enough lift to fly at this weight.", "lift")
    if st["source"] == "polar":
        pts = [p for p in pts if p.alpha <= st["alpha"]]
        last_analysed = pts[-1].alpha
        flying = densify(pts)
    else:
        last_analysed = pts[-1].alpha
        flying = _extended(densify(pts), EXTRAPOLATE)
    if results.trim_curve:
        top = max(t.speed for t in results.trim_curve)
    else:
        top = 2.65 * v_stall
    top = max(top, v_stall * SLOW_MARGIN * 1.05)
    low = STALL_LEAD * v_stall
    n = min(MAX_SPEEDS, int(math.ceil((top - low) / step)) + 1)
    speeds = [low + (top - low) * i / (n - 1) for i in range(n)]

    k = twitch(results, pitch)
    qs_w = 0.5 * air.density * ref.area / weight  # g per unit of CL, per (m/s)^2
    v_twitchy = math.sqrt(TWITCHY_G_PER_DEGREE / (qs_w * k)) if k else low
    v_slow = SLOW_MARGIN * v_stall

    rows = []
    for v in speeds:
        stalled = v < v_stall
        at = max(v, v_stall)
        cl = 2.0 * weight / (air.density * ref.area * at * at)
        got = trim_at(flying, pitch, cl)
        if got is None:
            rows.append(None)
            continue
        alpha, d = got
        if abs(d) > travel:
            rows.append(None)
            continue
        cd = _at(flying, alpha, "CD")
        rows.append({
            "speed": v, "at": at, "alpha": alpha, "pitch": d, "CL": cl, "CD": cd, "stalled": stalled,
            "extrapolated": alpha > last_analysed + 1e-9,
        })
    if not any(rows):
        raise NoMotion(("The aircraft cannot be trimmed at any speed above the stall "
                        "within the angles analysed."), "trim")
    # untrimmable speeds hold the nearest trimmed pose
    filled: List[dict] = []
    for i, row in enumerate(rows):
        if row is None:
            near = min((j for j, r in enumerate(rows) if r is not None), key=lambda j: abs(j - i))
            row = dict(rows[near], speed=speeds[i], trimmed=False)
        else:
            row = dict(row, trimmed=True)
        filled.append(row)

    surf = surfaces(aircraft)
    alpha_rad = [math.radians(r["alpha"]) for r in filled]
    attitude = [(math.cos(0.5 * a), 0.0, math.sin(0.5 * a), 0.0) for a in alpha_rad]  # nose up about +y
    lines = []
    sink, glide, drag, gpd = [], [], [], []
    for r in filled:
        q = 0.5 * air.density * r["at"] ** 2
        s_rate = r["at"] * r["CD"] / r["CL"] if r["CL"] > 0 else float("inf")
        g = r["CL"] / r["CD"] if r["CD"] > 0 else float("inf")
        sink.append(s_rate)
        glide.append(g)
        drag.append(q * ref.area * r["CD"])
        gpd.append(q * ref.area * k / weight if k else None)
        if r["stalled"]:
            lines.append("Stalls: slower than %s m/s" % _num(v_stall))
        elif not r["trimmed"]:
            lines.append("Cannot be trimmed at %s m/s within the angles analysed" % _num(r["speed"]))
        else:
            e = r["pitch"]
            elevons = "elevons level" if abs(e) < 0.05 else "elevons %s° %s" % (_num(e), "down" if e > 0 else "up")
            lines.append("Nose %s°, %s, sink %s m/s, glide 1 : %.0f" % (_num(r["alpha"]), elevons, _num(s_rate), g))

    zones = []

    def zone(kind: str, label: str, tone: str, a: float, b: float) -> None:
        a, b = max(a, low), min(b, top)
        if b > a + 1e-9:
            zones.append({"zone": kind, "label": label, "tone": tone, "from": _r(a, 3), "to": _r(b, 3)})

    v_tw = max(v_twitchy, v_slow) if k else v_slow
    zone("stalls", "Stalls", "error", low, v_stall)
    zone("slow", "Slow, near the stall", "warning", v_stall, v_slow)
    zone("comfortable", "Comfortable", "success", v_slow, v_tw)
    zone("twitchy", "Fast, twitchy in pitch", "warning", v_tw, top)

    cg = aircraft.mass.cg
    marks = [{"id": "stall", "label": "Stall", "speed": _r(v_stall, 3)}]
    if results.least_sink is not None and math.isfinite(results.least_sink.speed):
        marks.append({"id": "least_sink", "label": "Slowest sink", "speed": _r(results.least_sink.speed, 3)})
    if results.cruise is not None:
        marks.append({"id": "cruise", "label": "Trim", "speed": _r(results.cruise.speed, 3)})
    if results.best_glide is not None and math.isfinite(results.best_glide.speed):
        marks.append({"id": "best_glide", "label": "Best glide", "speed": _r(results.best_glide.speed, 3)})
    markers = [{"id": "cg", "label": "CG", "at": [_r(v, 5) for v in cg]}]
    if results.neutral_point is not None:
        markers.append({"id": "np", "label": "Neutral point", "at": [_r(results.neutral_point, 5), 0.0, _r(cg[2], 5)]})
    stall_note = {
        "given": "from the analysis",
        "polar": "where the lift stops rising",
        "assumed": "rough, assuming a maximum lift of %.2f" % (st["CL"] or ASSUMED_CL_MAX),
    }[st["source"]]
    return {
        "format": FORMAT,
        "kind": "speeds",
        "id": "speeds",
        "title": "Speed",
        "view": "right",
        "frame": {
            "axes": "aircraft", "units": "m", "forward": [-1.0, 0.0, 0.0], "up": [0.0, 0.0, 1.0],
            "right": [0.0, 1.0, 0.0], "pivot": [_r(v, 5) for v in cg], "level": _r(cg[2], 5),
        },
        "axis": {"quantity": "speed", "unit": "m/s", "values": [_r(v, 3) for v in speeds]},
        "pose": {"position": [_r(v, 5) for v in cg], "attitude": _flat(attitude, 5)},
        "surfaces": [
            {"name": s.name, "hinge": [[_r(v, 5) for v in s.hinge[0]], [_r(v, 5) for v in s.hinge[1]]],
             "angle": [_r(s.angle({"pitch": r["pitch"]}), 2) for r in filled]}
            for s in surf
        ],
        "airflow": [1.0, 0.0, 0.0],
        "forces": [
            {"id": "lift", "label": "Lift", "unit": "N", "direction": [0.0, 0.0, 1.0],
             "values": [_r(weight, 3)]},
            {"id": "weight", "label": "Weight", "unit": "N", "direction": [0.0, 0.0, -1.0],
             "values": [_r(weight, 3)]},
            {"id": "drag", "label": "Drag", "unit": "N", "direction": [1.0, 0.0, 0.0],
             "values": [_r(v, 4) for v in drag]},
        ],
        "markers": markers,
        "values": {
            "alpha": [_r(r["alpha"], 3) for r in filled],
            "pitch": [_r(r["pitch"], 3) for r in filled],
            "sink": [_r(v, 4) if math.isfinite(v) else None for v in sink],
            "glide": [_r(v, 2) if math.isfinite(v) else None for v in glide],
            "g_per_degree": [_r(v, 4) if v is not None else None for v in gpd],
            "trimmed": [bool(r["trimmed"] and not r["stalled"]) for r in filled],
            "extrapolated": [bool(r["extrapolated"]) for r in filled],
        },
        "lines": lines,
        "zones": zones,
        "marks": marks,
        "stall": {"speed": _r(v_stall, 3), "source": st["source"], "CL": _finite(st["CL"]), "note": stall_note},
        "twitchy": {"speed": _r(v_twitchy, 3) if k else None, "g_per_degree": TWITCHY_G_PER_DEGREE,
                    "note": None if k else "Unstable in pitch, and twitchy at every speed"},
        "slow": {"speed": _r(v_slow, 3), "margin": SLOW_MARGIN},
        "top": _r(top, 3),
        "travel": travel,
    }


# ------------------------------------------------------------ to the view


def _vec_to_part(frame: Frame, v: Sequence[float]) -> List[float]:
    return list(frame.vector_to_part(v))


def _point_to_part(frame: Frame, v: Sequence[float]) -> List[float]:
    x, y, z = frame.vector_to_part(v)
    return [_r(x * 1000.0, 3), _r(y * 1000.0, 3), _r(z * 1000.0, 3)]


def _flat_points(frame: Frame, flat: Sequence[float]) -> List[float]:
    # the poses' positions to a tenth of a millimetre, as in metres
    out: List[float] = []
    for i in range(0, len(flat), 3):
        x, y, z = frame.vector_to_part(flat[i:i + 3])
        out.extend([_r(x * 1000.0, 1), _r(y * 1000.0, 1), _r(z * 1000.0, 1)])
    return out


def _flat_quats(frame: Frame, flat: Sequence[float]) -> List[float]:
    # R_part = F^T R F: the same turn about the axis seen in the part
    out: List[float] = []
    for i in range(0, len(flat), 4):
        w = flat[i]
        x, y, z = frame.vector_to_part(flat[i + 1:i + 4])
        out.extend([w, _r(x, 5), _r(y, 5), _r(z, 5)])
    return out


def _posed_to_part(frame: Frame, d: dict) -> None:
    if "frame" in d:
        f = d["frame"]
        for k in ("forward", "up", "right"):
            f[k] = _vec_to_part(frame, f[k])
        f["pivot"] = _point_to_part(frame, f["pivot"])
        f["level"] = _r(f["level"] * 1000.0, 3)
        f["axes"], f["units"] = "part", "mm"
    for key in ("pose", "exaggerated"):
        if key in d:
            p = d[key]
            p["position"] = _flat_points(frame, p["position"])
            p["attitude"] = _flat_quats(frame, p["attitude"])
            if "extent" in p:
                xs = p["position"]
                p["extent"] = {"min": [min(xs[i::3]) for i in range(3)], "max": [max(xs[i::3]) for i in range(3)]}
    for s in d.get("surfaces", []):
        s["hinge"] = [_point_to_part(frame, s["hinge"][0]), _point_to_part(frame, s["hinge"][1])]
    for m in d.get("markers", []):
        m["at"] = _point_to_part(frame, m["at"])
    for fc in d.get("forces", []):
        fc["direction"] = _vec_to_part(frame, fc["direction"])
    if "airflow" in d:
        d["airflow"] = _vec_to_part(frame, d["airflow"])
    if "lane_offset" in d:
        d["lane_offset"] = _point_to_part(frame, d["lane_offset"])


def in_part_frame(track: dict, direction: str) -> dict:
    """A copy of ``track`` in the part's frame and millimetres, as the
    view draws the part: ``direction`` is the part's axis the air moves
    along (the Flow study's, "+y" for the showcase; see
    ``planform.part_to_aircraft``). Times, traces, captions and verdicts
    are unchanged."""
    frame = Frame(direction)
    out = copy.deepcopy(track)
    _posed_to_part(frame, out)
    for run in out.get("runs", []):
        _posed_to_part(frame, run)
    return out


# ------------------------------------------------------- protocol 2 layers

Arrays = List[Tuple[str, str, int, array]]

# the report's tones as the protocol's (good, warning, error, info, muted)
_TONES = {"success": "good", "good": "good", "warning": "warning", "error": "error"}
# the speed scrubber's marks, coloured as the design draws them
_MARK_TONES = {"stall": "error", "least_sink": "muted", "cruise": "info", "best_glide": "good"}
# what the air does in a gust, in the model's axes (x back, y right, z up),
# and what the view calls it
_WIND = {"side_gust": ([0.0, 1.0, 0.0], "gust"), "updraft": ([0.0, 0.0, 1.0], "updraft"),
         "headwind": ([1.0, 0.0, 0.0], "headwind")}


def _f32(values: Sequence[Optional[float]]) -> array:
    return array("f", [float("nan") if v is None else float(v) for v in values])


def _frame_meta(f: dict) -> dict:
    out = {k: f[k] for k in ("forward", "up", "right", "pivot") if k in f}
    for k in ("level", "speed"):
        if f.get(k) is not None:
            out[k] = f[k]
    return out


def _posed_layer(d: dict, lid: str, group: str, n: int, head: dict,
                 bodies: Optional[Dict[str, List[str]]]) -> Tuple[dict, Arrays]:
    meta = dict(head, group=group, samples=n, frame=_frame_meta(d["frame"]))
    meta["surfaces"] = [{"name": s["name"], "hinge": s["hinge"], "bodies": list((bodies or {}).get(s["name"], []))}
                        for s in d.get("surfaces", [])]
    meta["traces"] = [{"id": t["id"], "label": t["label"], "unit": t["unit"]} for t in d.get("traces", [])]
    if d.get("ghosts"):
        meta["ghosts"] = d["ghosts"]
    if "trail" in d:
        meta["trail"] = {"fade": d["trail"].get("fade")}
    arrays: Arrays = [
        ("positions", "f32", 3, _f32(d["pose"]["position"])),
        ("attitudes", "f32", 4, _f32(d["pose"]["attitude"])),
    ]
    if "exaggerated" in d:
        meta["exaggerated"] = {"factor": d["exaggerated"]["factor"]}
        arrays.append(("exaggerated.positions", "f32", 3, _f32(d["exaggerated"]["position"])))
        arrays.append(("exaggerated.attitudes", "f32", 4, _f32(d["exaggerated"]["attitude"])))
    surf = d.get("surfaces", [])
    if surf:
        rows = max(len(s["angle"]) for s in surf)
        flat = [s["angle"][i if len(s["angle"]) > 1 else 0] for i in range(rows) for s in surf]
        arrays.append(("angles", "f32", len(surf), _f32(flat)))
    for t in d.get("traces", []):
        arrays.append(("trace." + t["id"], "f32", 1, _f32(t["values"])))
    return {"id": lid, "kind": "motion", "motion": meta}, arrays


def playback_for(track: dict) -> Optional[dict]:
    """How a track opens: a fast mode (its track ``FAST_MODE`` seconds or
    shorter) at a quarter of real time with ``FAST_PLAYBACK``'s rates;
    None for the rest (the kind's own: 1×, ½× 1× 2×)."""
    if track.get("kind") != "mode":
        return None
    v = track["axis"]["values"]
    return dict(FAST_PLAYBACK) if v and v[-1] - v[0] <= FAST_MODE + 1e-9 else None


def to_layers(track: dict, direction: str, lid: str = "motion",
              bodies: Optional[Dict[str, List[str]]] = None,
              playback: Optional[dict] = None) -> List[Tuple[dict, Arrays]]:
    """The track as protocol 2 carries it: in the part's frame and millimetres, one
    ``mode.layer`` of kind ``motion`` per posed part (a mode or the
    speeds: one; a disturbance: one per run, ids ``lid``, ``lid.1``, ...
    in one ``group`` so one playhead plays them), each its layer (``id``,
    ``kind``, ``motion``: the metadata) and its arrays as ``tab.layer``
    takes them (name, dtype, width, array): ``t`` (the axis),
    ``positions`` [n or 1, 3], ``attitudes`` [n, 4], ``angles`` [n or 1,
    surfaces], ``trace.<id>`` [n], ``exaggerated.*``, a gust's ``wind``
    [n] and the speeds' ``force.<id>``. ``bodies``: the part's bodies
    that turn with each control surface, by its name (the simulation's
    roles say which); ``playback``: how it plays, over the kind's own;
    none: ``playback_for`` (a fast mode slower)."""
    if playback is None:
        playback = playback_for(track)
    part = in_part_frame(track, direction)
    axis = part["axis"]
    kind = part["kind"]
    head = {"title": part["title"], "track": kind, "camera": part.get("view"),
            "axis": {"quantity": axis["quantity"], "unit": axis["unit"],
                     "label": "Speed" if axis["quantity"] == "speed" else "Time"}}
    play: dict = {"start": None, "play": kind != "speeds"}
    out: List[Tuple[dict, Arrays]] = []
    if kind == "disturbance":
        inp = part["input"]
        head["caption"] = {"title": part["title"], "lines": [inp["words"]]}
        head["marks"] = [{"at": m["t"], "label": m["label"], "tone": "warning"} for m in part["marks"]]
        head["playback"] = {k: v for k, v in dict(play, **(playback or {})).items() if v is not None}
        frame = Frame(direction)
        for i, run in enumerate(part["runs"]):
            m = run["samples"]
            layer, arrays = _posed_layer(run, lid if i == 0 else "%s.%d" % (lid, i), lid, m, head, bodies)
            meta = layer["motion"]
            meta["lane"] = {"index": run["lane"], "name": run["name"], "offset": run["lane_offset"]}
            departs = run["verdicts"]["departs"]
            if departs.get("value") is not None:
                meta["notes"] = [{"at": _r(inp["start"] + departs["value"], 4), "text": departs["text"]}]
            arrays.insert(0, ("t", "f32", 1, _f32(axis["values"][:m])))
            if inp["what"] in _WIND:
                way, word = _WIND[inp["what"]]
                meta["wind"] = {"direction": list(frame.vector_to_part(way)),
                                "label": "%s, %s %s" % (word, _num(abs(inp["strength"])), inp["unit"]),
                                "strength": inp["strength"]}
                arrays.append(("wind", "f32", 1, _f32(inp["values"][:m])))
            out.append((layer, arrays))
        return out
    n = len(axis["values"])
    if kind == "mode":
        cap = part["caption"]
        head["caption"] = {"title": cap["title"], "lines": [cap["words"], cap["start"]]}
        if cap.get("stopped"):
            head["notes"] = [{"at": axis["values"][-1], "text": cap["stopped"]}]
    if kind == "speeds":
        cruise = next((m["speed"] for m in part["marks"] if m["id"] == "cruise"), None)
        play["start"] = cruise
        st = part["stall"]
        head["caption"] = {"title": part["title"], "lines": ["Stall at %s m/s, %s" % (_num(st["speed"]), st["note"])]}
        head["marks"] = [{"at": m["speed"], "label": m["label"], "tone": _MARK_TONES.get(m["id"], "info")}
                         for m in part["marks"]]
        head["scrubber"] = {"zones": [{"from": z["from"], "to": z["to"], "label": z["label"],
                                       "tone": _TONES.get(z["tone"], "info")} for z in part["zones"]],
                            "lines": part["lines"]}
        head["forces"] = [{"id": f["id"], "label": f["label"], "unit": f["unit"], "direction": f["direction"],
                           "tone": {"lift": "good", "drag": "warning"}.get(f["id"], "info")}
                          for f in part["forces"]]
        head["markers"] = part["markers"]
        head["airflow"] = part["airflow"]
    head["playback"] = {k: v for k, v in dict(play, **(playback or {})).items() if v is not None}
    layer, arrays = _posed_layer(part, lid, lid, n, head, bodies)
    arrays.insert(0, ("t", "f32", 1, _f32(axis["values"])))
    if kind == "speeds":
        for f in part["forces"]:
            arrays.append(("force." + f["id"], "f32", 1, _f32(f["values"])))
    out.append((layer, arrays))
    return out


# --------------------------------------------------------------- checking


def _check_posed(d: dict, n: int, where: str, problems: List[str]) -> None:
    for key in ("frame", "pose", "surfaces"):
        if key not in d:
            problems.append("%s: no %s" % (where, key))
    f = d.get("frame", {})
    for key in ("axes", "units", "forward", "up", "right", "pivot", "level"):
        if key not in f:
            problems.append("%s: the frame has no %s" % (where, key))
    for key in ("pose", "exaggerated"):
        p = d.get(key)
        if p is None:
            continue
        pos, att = p.get("position", []), p.get("attitude", [])
        if len(pos) not in (3 * n, 3):
            problems.append("%s: %s has %d coordinates for %d samples" % (where, key, len(pos), n))
        if len(att) != 4 * n:
            problems.append("%s: %s has %d attitude numbers for %d samples" % (where, key, len(att), n))
        for i in range(0, len(att) - 3, 4):
            norm = math.sqrt(sum(v * v for v in att[i:i + 4]))
            if abs(norm - 1.0) > 1e-3:
                problems.append("%s: %s's attitude %d is not a unit quaternion" % (where, key, i // 4))
                break
    for s in d.get("surfaces", []):
        if len(s.get("hinge", [])) != 2 or any(len(h) != 3 for h in s.get("hinge", [])):
            problems.append("%s: surface %r's hinge is not two points" % (where, s.get("name")))
        if len(s.get("angle", [])) not in (n, 1):
            problems.append("%s: surface %r has %d angles for %d samples"
                            % (where, s.get("name"), len(s.get("angle", [])), n))
    for tr in d.get("traces", []):
        if len(tr.get("values", [])) != n:
            problems.append("%s: trace %r has %d values for %d samples"
                            % (where, tr.get("id"), len(tr.get("values", [])), n))


def validate(track: dict) -> List[str]:
    """What is wrong with a track's shape, keys and sizes (empty when
    nothing): n samples along the axis; positions 3 n (or 3, one for
    all), attitudes 4 n unit quaternions, surface angles n (or 1),
    traces n; a disturbance's runs each by their own ``samples`` (at
    most n). For the tests here and the host's."""
    problems: List[str] = []
    if track.get("format") != FORMAT:
        problems.append("format is not %s" % FORMAT)
    kind = track.get("kind")
    if kind not in ("mode", "disturbance", "speeds"):
        problems.append("unknown kind %r" % kind)
    axis = track.get("axis", {}).get("values", [])
    n = len(axis)
    if n < 2:
        problems.append("fewer than two samples")
    if any(b <= a for a, b in zip(axis, axis[1:])):
        problems.append("the axis does not increase")
    if kind == "disturbance":
        if not track.get("runs"):
            problems.append("no runs")
        for i, run in enumerate(track.get("runs", [])):
            m = run.get("samples", 0)
            if not (2 <= m <= n):
                problems.append("run %d has %d samples of %d" % (i, m, n))
            _check_posed(run, m, "run %d" % i, problems)
            for key in ("roll_max", "level_after", "off_course", "height", "pitch_max", "speed", "stall", "departs"):
                if key not in run.get("verdicts", {}):
                    problems.append("run %d: no verdict %s" % (i, key))
        if len(track.get("input", {}).get("values", [])) != n:
            problems.append("the input's trace is not one value a sample")
    elif kind in ("mode", "speeds"):
        _check_posed(track, n, kind, problems)
    if kind == "mode":
        t_end = axis[-1] if axis else 0.0
        if any(not (0.0 <= g <= t_end + 1e-6) for g in track.get("ghosts", [])):
            problems.append("a ghost outside the track's time")
        if "caption" not in track or "motion" not in track:
            problems.append("a mode needs its caption and motion factor")
    if kind == "speeds":
        for k, vals in track.get("values", {}).items():
            if len(vals) != n:
                problems.append("speeds: %s has %d values for %d speeds" % (k, len(vals), n))
        if len(track.get("lines", [])) != n:
            problems.append("speeds: a line for each speed")
        zones = track.get("zones", [])
        if any(abs(a["to"] - b["from"]) > 1e-6 for a, b in zip(zones, zones[1:])):
            problems.append("speeds: the zones leave a gap")
    return problems
