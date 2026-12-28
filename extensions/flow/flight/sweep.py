"""The wind tunnel swept over angles of attack: one mesh, the air turned.

Responsibilities: ``SweepSetup`` (what a flight's Wind Tunnel asks for),
``SweepRun`` (the run: the case written once, meshed once, then solved
at each angle in turn, each started from the last) and ``SweepResults``
(a polar in the app's aircraft axes, ``model.PolarPoint``, about the
centre of gravity, on the wing's area; and at each angle the tunnel's
own results, pressure on the part and the flow round it, for the views).

Why turn the air and not the part:
the mesh is made once, so the mesher's run-to-run noise (a few hundred
cells, a percent or so of drag) stays out of the slopes the neutral
point comes from, and each angle starts from the flow at the one before
(two degrees away), so it settles in a few hundred iterations instead of
starting from rest. The tunnel is the Flow study's (``case.layout``:
sized from the part, refined round it and its wake) with every outer
face a free-stream boundary: OpenFOAM's ``freestreamVelocity`` and
``freestreamPressure`` (v2606: the velocity is fixed where the air comes
in and free where it goes out, blended by the direction of the flow at
each face; the pressure the other way round), ``freestream`` for the
turbulence. So the air may come in through the floor and leave through
the roof, at any angle. Verified against the v2606 tree
(``src/finiteVolume/fields/fvPatchFields/derived/freestream*``; the
``airFoil2D`` tutorial uses the same set).

Between angles the run edits the solution it wrote (each rank's
``U``: its ``freestreamValue`` entries, text even in a binary file),
turns the force coefficients' axes (``dragDir``, ``liftDir``) to the new
air, and starts the solver again from the latest time. The moments are
about the centre of gravity given (``CofR``), on the mean chord; a
different centre of gravity later moves them (``transfer``).

Signs and axes are the flight package's (``model``): x back, y to the
right wing, z up (the tunnel's canonical frame in metres); angle of
attack positive nose up (the air comes from below: U = V (cos a, 0,
sin a)); lift perpendicular to the air, up; drag along it; pitch nose
up, roll right wing down, yaw nose right, side force to the right.
OpenFOAM's coefficient axes are e1 = drag, e3 = lift, e2 = e3 x e1 = +y
(the right wing): its CmPitch is nose up, its CmRoll (about e1, back)
and CmYaw (about e3, up) are the opposite of ours, and its moments are
all on one length (the chord), ours for roll and yaw on the span.

The tunnel's cells are counted from the wing's mean chord, not from the
part's lowest corner as a Flow study's (``flight_layout``: counted from
the corner, a symmetric wing lifted at zero angle at Coarse).

Stopping, per angle: the coefficients' means over a window, as a Flow
study's (``convergence``), and the pitching moment's too (it is what the
trim and the neutral point come from). The first angle runs to the mesh
level's cap; the others, starting from a converged flow, to
``RESTART_ITERATIONS`` with half the window.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import math
import os
import re
import shutil
import threading
import time
from dataclasses import dataclass, field
from typing import Callable, Dict, List, Optional, Sequence, Tuple

import wire
from flow.case import (
    BODIES_GROUP,
    FLUIDS,
    LATERAL,
    Layout,
    Setup,
    _HEADER,
    _snap_out,
    functions_dict,
    inlet_turbulence,
    layout,
    write_case,
)
from flow.foam import MISSING_MESSAGE, Cancelled, Foam, RunFailed
from flow.geometry import Frame, PartMesh, region_name
from flow.field import read_field
from flow.results import (
    RESIDUALS,
    DatTail,
    Results,
    downsample,
    mean,
    read_dat,
    read_surface,
    thin,
    tunnel_box,
)
from flow.run import MESH_END, Run, _RESIDUAL, _TIME, _finite, _num

from .model import PolarPoint, Reference, Vec3

DEFAULT_ANGLES = [float(a) for a in range(-4, 13, 2)]  # -4 to 12 in steps of 2
OUTER = "(inlet|outlet|sides|top|floor)"  # the tunnel's outer faces
RESTART_ITERATIONS = 600
TOLERANCE = 0.01  # the coefficients' window means move less than this share
HISTORY_POINTS = 100  # per angle, kept with the results
SOLVE_END = 0.97
_FREESTREAM = re.compile(rb"(freestreamValue\s+uniform\s+)\(([^)]*)\)")


@dataclass
class SweepSetup:
    """What a flight's Wind Tunnel runs.

    speed: the free stream (m/s); direction: the part's axis the air
    moves along at zero angle, nose to tail ("+y" for the showcase, whose
    nose points -Y); angles: degrees, run in this order, each from the
    last (ascending is best); reference: the wing's area, span and mean
    chord (``planform.reference``), which the coefficients are on;
    cg: the centre of gravity in aircraft axes (m), the moments' centre;
    mesh: "coarse", "medium" or "fine"; fluid: "air" or "water";
    first_iterations: a cap below the mesh level's for the first angle,
    restart_iterations the cap for the others (tests use small ones).
    """

    speed: float
    direction: str
    reference: Reference
    cg: Vec3 = (0.0, 0.0, 0.0)
    angles: List[float] = field(default_factory=lambda: list(DEFAULT_ANGLES))
    mesh: str = "coarse"
    fluid: str = "air"
    first_iterations: Optional[int] = None
    restart_iterations: int = RESTART_ITERATIONS

    def check(self) -> None:
        self.case_setup().check()
        if not self.angles:
            raise ValueError("a sweep needs at least one angle")
        if any(abs(a) > 30.0 for a in self.angles):
            raise ValueError("angles of attack beyond 30 degrees are not a flight")
        if len(set(self.angles)) != len(self.angles):
            raise ValueError("each angle once")
        if not (self.reference.span > 0.0):
            raise ValueError("the reference span must be positive")

    def case_setup(self) -> Setup:
        """The tunnel's own setup: coefficients on the wing's area and
        its mean chord, free air (no ground)."""
        return Setup(
            speed=self.speed,
            direction=self.direction,
            fluid=self.fluid,
            ground=False,
            mesh=self.mesh,
            ref_area=self.reference.area,
            ref_length=self.reference.chord,
        )

    @property
    def density(self) -> float:
        return FLUIDS[self.fluid][0]

    def to_json(self) -> dict:
        return {
            "speed": self.speed,
            "direction": self.direction,
            "reference": self.reference.to_json(),
            "cg": list(self.cg),
            "angles": list(self.angles),
            "mesh": self.mesh,
            "fluid": self.fluid,
            "first_iterations": self.first_iterations,
            "restart_iterations": self.restart_iterations,
        }

    @staticmethod
    def from_json(d: dict) -> "SweepSetup":
        first = d.get("first_iterations")
        return SweepSetup(
            speed=float(d["speed"]),
            direction=str(d["direction"]),
            reference=Reference.from_json(d["reference"]),
            cg=tuple(float(v) for v in d.get("cg", (0.0, 0.0, 0.0))),  # type: ignore[arg-type]
            angles=[float(a) for a in d.get("angles", DEFAULT_ANGLES)],
            mesh=str(d.get("mesh", "coarse")),
            fluid=str(d.get("fluid", "air")),
            first_iterations=int(first) if first else None,
            restart_iterations=int(d.get("restart_iterations", RESTART_ITERATIONS)),
        )


# --- the air at an angle --------------------------------------------------------


def free_stream(speed: float, alpha: float) -> Vec3:
    """The air's velocity at angle of attack ``alpha`` (degrees),
    aircraft axes (the tunnel's canonical frame)."""
    a = math.radians(alpha)
    return (speed * math.cos(a), 0.0, speed * math.sin(a))


def wind_axes(alpha: float) -> Tuple[Vec3, Vec3]:
    """(drag direction, lift direction) at ``alpha`` (degrees)."""
    a = math.radians(alpha)
    return (math.cos(a), 0.0, math.sin(a)), (-math.sin(a), 0.0, math.cos(a))


def transfer(points: Sequence[PolarPoint], ref: Reference, old: Vec3, new: Vec3) -> List[PolarPoint]:
    """The polar's moments moved from the centre ``old`` to ``new``
    (aircraft axes, m): M_new = M_old + (old - new) x F, the force from
    the coefficients (wind axes turned back into the body's), each moment
    then in wind axes again. A centre of gravity typed or dragged after
    the run needs no new run."""
    a = (old[0] - new[0], old[1] - new[1], old[2] - new[2])
    out = []
    for p in points:
        al = math.radians(p.alpha)
        ca, sa = math.cos(al), math.sin(al)
        # body components (x back, y right, z up) of the force coefficient
        fx = p.CD * ca - p.CL * sa
        fy = p.CY
        fz = p.CD * sa + p.CL * ca
        # (a x F) / (q S): the moment's change, body axes, ours: x back, z up
        mx = a[1] * fz - a[2] * fy
        my = a[2] * fx - a[0] * fz
        mz = a[0] * fy - a[1] * fx
        # into wind axes (x along the air, z along the lift), then the
        # model's signs: roll positive right wing down = about -x, yaw
        # nose right = about -z
        roll_w = ca * mx + sa * mz
        yaw_w = -sa * mx + ca * mz
        q = PolarPoint(**p.to_json())
        q.Cm = p.Cm + my / ref.chord
        q.Cl = p.Cl - roll_w / ref.span
        q.Cn = p.Cn - yaw_w / ref.span
        out.append(q)
    return out


# --- writing the case ------------------------------------------------------------


def sweep_fields(setup: SweepSetup, alpha: float) -> Dict[str, Tuple[str, str]]:
    """name -> (class, body) of each initial field: the air at ``alpha``
    everywhere, every outer face a free-stream boundary."""
    case = setup.case_setup()
    k, omega = inlet_turbulence(case)
    u = "(%.9g %.9g %.9g)" % free_stream(setup.speed, alpha)

    def bc(outer: str, body: str, internal: str, dims: str, cls: str) -> Tuple[str, str]:
        return (
            cls,
            """dimensions      %s;

internalField   uniform %s;

boundaryField
{
    #includeEtc "caseDicts/setConstraintTypes"

    "%s"
    {
%s
    }
    %s
    {
%s
    }
}
"""
            % (dims, internal, OUTER, outer, BODIES_GROUP, body),
        )

    def ind(s: str) -> str:
        return "\n".join("        " + line for line in s.strip().splitlines())

    return {
        "U": bc(
            ind("type freestreamVelocity;\nfreestreamValue uniform %s;" % u),
            ind("type noSlip;"),
            u,
            "[0 1 -1 0 0 0 0]",
            "volVectorField",
        ),
        "p": bc(
            ind("type freestreamPressure;\nfreestreamValue uniform 0;"),
            ind("type zeroGradient;"),
            "0",
            "[0 2 -2 0 0 0 0]",
            "volScalarField",
        ),
        "k": bc(
            ind("type freestream;\nfreestreamValue uniform %.9g;" % k),
            ind("type kqRWallFunction;\nvalue uniform %.9g;" % k),
            "%.9g" % k,
            "[0 2 -2 0 0 0 0]",
            "volScalarField",
        ),
        "omega": bc(
            ind("type freestream;\nfreestreamValue uniform %.9g;" % omega),
            ind("type omegaWallFunction;\nvalue uniform %.9g;" % omega),
            "%.9g" % omega,
            "[0 0 -1 0 0 0 0]",
            "volScalarField",
        ),
        "nut": bc(
            ind("type calculated;\nvalue uniform 0;"),
            ind("type nutkWallFunction;\nvalue uniform 0;"),
            "0",
            "[0 2 -1 0 0 0 0]",
            "volScalarField",
        ),
    }


def sweep_functions(setup: SweepSetup, lay: Layout, alpha: float) -> str:
    """The Flow study's function objects with the coefficients turned to
    the air at ``alpha`` and taken about the centre of gravity; no
    slices."""
    drag, lift = wind_axes(alpha)
    return functions_dict(setup.case_setup(), lay, cofr=setup.cg, drag_dir=drag, lift_dir=lift, slices=False)


def sweep_control(start: float, iterations: int, stop_at: str = "endTime") -> str:
    """controlDict for one angle: from the latest time, ``iterations``
    more, written once at the end (``runTime`` writes count from the
    run's own start, so the write falls at the end whatever it is)."""
    return """application     simpleFoam;

startFrom       latestTime;
startTime       0;
stopAt          %s;
endTime         %d;
deltaT          1;

writeControl    runTime;
writeInterval   %d;
purgeWrite      0;
writeFormat     binary;
writePrecision  8;
writeCompression off;
timeFormat      general;
timePrecision   8;

runTimeModifiable true;

functions
{
    #include "functions"
}
""" % (stop_at, int(start) + int(iterations), int(iterations))


def _write_text(path: str, cls: str, obj: str, body: str) -> None:
    tmp = path + ".tmp"
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(tmp, "w") as f:
        f.write(_HEADER % (wire.APP, cls, obj))
        f.write(body)
    os.replace(tmp, path)


def flight_layout(setup: SweepSetup, mesh: PartMesh, processors: Optional[int] = None) -> Layout:
    """The Flow study's tunnel (``case.layout``) with its cells counted
    up and down from the wing's mean chord (its height, half the finest
    cell above it), not from the part's lowest corner.

    Why: counted from the corner, the coarser levels' cell faces fall
    unevenly above and below a thin wing, the mesh is refined and snapped
    differently on its two sides, and a symmetric section lifts at zero
    angle. Measured on the real test's wing (NACA 0012, 240 x 600 mm,
    Coarse): from the corner CL 0.092 and Cm -0.035 at 0° (as if it were
    cambered: -1.8° of zero lift); from the chord's height CL -0.001,
    Cm 0.000; half the finest cell above it CL 0.003, Cm -0.002, which
    keeps the corner's rule that no part lies exactly on a cell face;
    at Medium from the corner, 0.003. The cells and the time are the
    same."""
    lay = layout(setup.case_setup(), mesh, processors)
    finest = lay.cell_at(max(lay.levels.surface[1], lay.levels.features))
    anchor = setup.reference.mac_leading_edge[2] + 0.5 * finest
    lo, hi = lay.part.lo, lay.part.hi
    centre = 0.5 * (lo[2] + hi[2])
    half = 0.5 * (hi[2] - lo[2]) + LATERAL * lay.size
    z0, z1, nz = _snap_out(centre - half, centre + half, anchor, lay.cell)
    lay.domain.lo[2], lay.domain.hi[2] = z0, z1
    lay.divisions = (lay.divisions[0], lay.divisions[1], nz)
    lay.floor = z0
    return lay


def write_sweep_case(case_dir: str, setup: SweepSetup, mesh: PartMesh, lay: Layout) -> None:
    """The Flow study's case (``case.write_case``: geometry, mesh
    dictionaries, schemes, solvers), its fields and function objects
    made a sweep's at the first angle."""
    write_case(case_dir, setup.case_setup(), mesh, lay)
    alpha = setup.angles[0]
    for name, (cls, body) in sweep_fields(setup, alpha).items():
        _write_text(os.path.join(case_dir, "0.orig", name), cls, name, body)
    _write_text(os.path.join(case_dir, "system", "functions"), "dictionary", "functions",
                sweep_functions(setup, lay, alpha))


def time_dirs(folder: str) -> List[Tuple[float, str]]:
    """(time, name) of the time directories in ``folder``, in order."""
    out = []
    try:
        names = os.listdir(folder)
    except OSError:
        return out
    for n in names:
        try:
            out.append((float(n), n))
        except ValueError:
            pass
    out.sort()
    return out


def solution_dirs(case_dir: str, processors: int) -> List[str]:
    """Where the solver writes: each rank's folder, or the case's."""
    if processors > 1:
        return [os.path.join(case_dir, "processor%d" % i) for i in range(processors)]
    return [case_dir]


def set_free_stream(case_dir: str, processors: int, time_name: str, velocity: Vec3) -> int:
    """Point every free-stream velocity in the solution at ``time_name``
    along ``velocity``: each rank's ``U``, its ``freestreamValue
    uniform (...)`` entries (text in a binary file too: only lists are
    binary). Returns how many were changed; ranks with none of the outer
    faces have none (an empty list, left alone)."""
    new = ("(%.9g %.9g %.9g)" % velocity).encode()
    changed = 0
    for d in solution_dirs(case_dir, processors):
        path = os.path.join(d, time_name, "U")
        if not os.path.isfile(path):
            raise RunFailed("The flow at the last angle could not be saved.")
        with open(path, "rb") as f:
            data = f.read()
        data, n = _FREESTREAM.subn(lambda m: m.group(1) + new, data)
        changed += n
        tmp = path + ".tmp"
        with open(tmp, "wb") as f:
            f.write(data)
        os.replace(tmp, path)
    return changed


# --- results ------------------------------------------------------------------------


@dataclass
class SweepResults:
    """A sweep: ``points`` the polar at the tunnel's speed (aircraft
    axes, wind-axis coefficients on the wing's area; Cm about
    ``setup.cg`` on the mean chord, Cl and Cn on the span), ``angles``
    the tunnel's results at each angle (``flow.results.Results``:
    coefficients on the wing's area, forces, pressure on the part, the
    flow round it, by body), ``runs`` what each angle took
    ({angle, iterations, converged, seconds}).
    """

    setup: dict = field(default_factory=dict)
    points: List[PolarPoint] = field(default_factory=list)
    angles: List[Results] = field(default_factory=list)
    runs: List[dict] = field(default_factory=list)
    cells: int = 0
    elapsed: float = 0.0
    engine: dict = field(default_factory=dict)

    @property
    def sweep_setup(self) -> SweepSetup:
        return SweepSetup.from_json(self.setup)

    def at(self, alpha: float) -> Optional[Results]:
        """The tunnel's results at the angle nearest ``alpha``."""
        if not self.angles:
            return None
        k = min(range(len(self.points)), key=lambda i: abs(self.points[i].alpha - alpha))
        return self.angles[k]

    def summary(self) -> dict:
        return {
            "setup": self.setup,
            "points": [p.to_json() for p in self.points],
            "runs": self.runs,
            "cells": self.cells,
            "elapsed": self.elapsed,
            "engine": self.engine,
        }


def _column(names: List[str], name: str) -> int:
    return names.index(name) if name in names else -1


def _table(path: str) -> Tuple[List[str], List[List[str]]]:
    """A function object's table, or nothing when it wrote none."""
    return read_dat(path) if os.path.isfile(path) else ([], [])


def read_angle(
    case_dir: str,
    setup: SweepSetup,
    frame: Frame,
    alpha: float,
    start: str,
    window: int,
    bodies: Sequence[Tuple[int, str]],
    lay: Layout,
    grids=None,
) -> Tuple[PolarPoint, Results]:
    """One angle's polar point and tunnel results, from the outputs its
    run (started at time ``start``) wrote: the coefficients' means over
    the last ``window`` iterations."""
    post = os.path.join(case_dir, "postProcessing")
    names, rows = _table(os.path.join(post, "coefficients", start, "coefficient.dat"))
    if not rows:
        raise RunFailed("The flow calculation did not give any forces at %g°." % alpha)
    w = min(window, len(rows)) if window > 0 else len(rows)
    tail = rows[-w:]

    def col(name: str) -> List[float]:
        i = _column(names, name)
        return [_num(r[i]) for r in rows] if i >= 0 else [0.0] * len(rows)

    def avg(name: str) -> float:
        i = _column(names, name)
        return mean([_num(r[i]) for r in tail]) if i >= 0 else 0.0

    cd, cl, cs = avg("Cd"), avg("Cl"), avg("Cs")
    cm, croll, cyaw = avg("CmPitch"), avg("CmRoll"), avg("CmYaw")
    ref = setup.reference
    k = ref.chord / ref.span
    point = PolarPoint(
        alpha=float(alpha),
        speed=setup.speed,
        CL=cl,
        CD=cd,
        Cm=cm,
        CY=cs,
        Cl=-croll * k,
        Cn=-cyaw * k,
    )
    case = setup.case_setup()
    q = 0.5 * case.density * setup.speed ** 2
    qs = q * ref.area
    iters = [int(_num(r[0])) for r in rows]
    idx = downsample(len(rows), HISTORY_POINTS)
    history = {
        "iteration": thin(iters, idx),
        "Cd": thin(col("Cd"), idx),
        "Cl": thin(col("Cl"), idx),
        "Cs": thin([-v for v in col("Cs")], idx),  # Results' side is drag x up: the left
        "Cm": thin(col("CmPitch"), idx),
    }
    rnames, rrows = _table(os.path.join(post, "residuals", start, "solverInfo.dat"))
    residuals: Dict[str, list] = {"iteration": []}
    for r in RESIDUALS:
        residuals[r] = []
    if rrows:
        ridx = downsample(len(rrows), HISTORY_POINTS)
        residuals["iteration"] = thin([int(_num(r[0])) for r in rrows], ridx)
        for name in RESIDUALS:
            c = _column(rnames, name + "_initial")
            residuals[name] = thin([_num(r[c]) if 0 <= c < len(r) else 0.0 for r in rrows], ridx)
    drag_dir, lift_dir = wind_axes(alpha)
    by_body = []
    for index, label in bodies:
        bn, br = _table(os.path.join(post, "force_" + region_name(index), start, "force.dat"))
        if not br:
            continue
        br = br[-w:]
        ix = _column(bn, "total_x")
        ix = ix if ix >= 0 else 1
        f = [mean([_num(r[ix + j]) for r in br]) for j in range(3)]
        by_body.append({
            "body": label,
            "drag": sum(f[j] * drag_dir[j] for j in range(3)),
            "lift": sum(f[j] * lift_dir[j] for j in range(3)),
            "side": -f[1],  # Results' convention: drag x up, the left
        })
    tunnel = tunnel_box(lay.domain.lo, lay.domain.hi, frame)
    results = Results(
        setup=dict(case.to_json(), angle=float(alpha)),
        coefficients={"Cd": cd, "Cl": cl, "Cs": -cs, "Cm": cm},
        forces={"drag": cd * qs, "lift": cl * qs, "side": -cs * qs},
        reynolds=case.reynolds,
        cells=0,
        iterations=len(rows),
        converged=False,
        elapsed=0.0,
        window=w,
        history=history,
        residuals=residuals,
        by_body=by_body,
        tunnel=tunnel,
        flow_axis=[float(v) for v in frame.vector_to_part(free_stream(1.0, alpha))],
        lateral_axis=[float(v) for v in frame.side_axis],
        surface=read_surface(case_dir, frame, setup.speed),
        slices=[],
        streamlines=[],
        engine={},
        flow=read_field(case_dir, setup.direction, setup.speed, grids) if grids else None,
    )
    return point, results


# --- the run ---------------------------------------------------------------------------


def _settled(history: Dict[str, List[float]], window: int, tolerance: float = TOLERANCE) -> bool:
    """The Flow study's rule (``convergence.settled``) on drag, lift, side
    force and the pitching moment: each window's mean moved less than
    ``tolerance`` of a scale (its own size or the drag's, at least 0.01)
    from the window before, after three windows."""
    cd = history.get("Cd", [])
    if window <= 0 or len(cd) < 3 * window:
        return False
    cd_now = mean(cd[-window:])
    for name in ("Cd", "Cl", "Cs", "Cm"):
        v = history.get(name, [])
        if len(v) < 2 * window:
            return False
        now = mean(v[-window:])
        before = mean(v[-2 * window: -window])
        scale = abs(now) if name == "Cd" else max(abs(now), abs(cd_now))
        if abs(now - before) > tolerance * max(scale, 0.01):
            return False
    return True


class SweepRun(Run):
    """A sweep. ``run()`` blocks (run it on a thread) and returns
    ``SweepResults``; ``Cancelled`` and ``RunFailed`` as a Flow study's.

    Events, as a study's (``flow.run.Run``) with these added:
      {"kind": "stage", ..., "message": "Solving at 4° (3 of 9)"}
      {"kind": "iteration", ..., "angle": 4.0, "coefficients":
       {Cd, Cl, Cs, Cm}} (coefficients on the wing's area, Cm about the
       centre of gravity)
      {"kind": "angle", "index", "count", "angle", "point":
       PolarPoint's JSON, "iterations", "converged"} as each angle ends
    Fractions: meshing 0-0.30 (the study's), the angles share 0.30-0.97
    equally, reading the last 0.97-1.
    """

    def __init__(
        self,
        foam: Foam,
        setup: SweepSetup,
        mesh: PartMesh,
        case_dir: str,
        on_event: Callable[[dict], None],
        cancel: threading.Event,
        processors: Optional[int] = None,
    ):
        super().__init__(foam, setup.case_setup(), mesh, case_dir, on_event, cancel, processors)
        self.sweep = setup

    def run(self) -> SweepResults:  # type: ignore[override]
        start = time.monotonic()
        sw = self.sweep
        sw.check()
        self.mesh.check()
        if self.mesh.triangle_count == 0:
            raise RunFailed("The part does not have a surface to put in the wind tunnel.")
        self._stage("mesh", "Preparing the wind tunnel", 0.0)
        self._prepare_dir()
        lay = flight_layout(sw, self.mesh, self.processors)
        self.layout = lay
        write_sweep_case(self.case_dir, sw, self.mesh, lay)
        if self.cancel.is_set():
            raise Cancelled()
        self._mesh()
        labels = self.mesh.bodies or ["Body"]
        bodies = [(i, labels[i] if i < len(labels) else "Body %d" % (i + 1)) for i in lay.bodies]
        out = SweepResults(setup=sw.to_json())
        level = lay.levels
        first_cap = min(level.max_iterations, sw.first_iterations or level.max_iterations)
        t_now = 0
        count = len(sw.angles)
        solve_time = 0.0
        for k, alpha in enumerate(sw.angles):
            share = (SOLVE_END - MESH_END) / count
            f0 = MESH_END + share * k
            t_name = self._latest_time()
            if k > 0:
                n = set_free_stream(self.case_dir, lay.processors, t_name, free_stream(sw.speed, alpha))
                if n == 0:
                    raise RunFailed(("The direction of the air in the wind tunnel could "
                                     "not be changed."))
            _write_text(os.path.join(self.case_dir, "system", "functions"), "dictionary", "functions",
                        sweep_functions(sw, lay, alpha))
            cap = first_cap if k == 0 else sw.restart_iterations
            window = level.window if k == 0 else max(10, level.window // 2)
            _write_text(os.path.join(self.case_dir, "system", "controlDict"), "dictionary", "controlDict",
                        sweep_control(t_now, cap))
            self._stage("solve", "Solving at %s (%d of %d)" % (_deg(alpha), k + 1, count), f0)
            t = time.monotonic()
            converged, iterations = self._solve_angle(alpha, t_name, t_now, cap, window, f0, share)
            seconds = time.monotonic() - t
            solve_time += seconds
            if self.cancel.is_set():
                raise Cancelled()
            point, res = read_angle(self.case_dir, sw, lay.frame, alpha, t_name, window, bodies, lay, lay.grids)
            res.cells = self.cells
            res.converged = converged
            res.elapsed = seconds
            res.engine = {"openfoam": self.foam.version, "processors": lay.processors}
            out.points.append(point)
            out.angles.append(res)
            run = {"angle": float(alpha), "iterations": iterations, "converged": converged,
                   "seconds": round(seconds, 2)}
            out.runs.append(run)
            self._emit({
                "kind": "angle", "index": k, "count": count, "angle": float(alpha),
                "point": point.to_json(), "iterations": iterations, "converged": converged,
            })
            t_new = self._latest_time()
            if float(t_new) <= float(t_name):
                raise RunFailed("The flow calculation at %s did not give any results." % _deg(alpha), self._log("solve"))
            self._drop_times(keep=t_new)
            t_now = int(round(float(t_new)))
        self.timings["solve"] = solve_time
        self._stage("sample", "Reading the results", SOLVE_END)
        out.cells = self.cells
        out.elapsed = time.monotonic() - start
        out.engine = {
            "openfoam": self.foam.version,
            "processors": lay.processors,
            "seconds": {k: round(v, 2) for k, v in self.timings.items()},
        }
        self._stage("sample", "Done", 1.0)
        return out

    def _latest_time(self) -> str:
        lay = self.layout
        assert lay is not None
        times = time_dirs(solution_dirs(self.case_dir, lay.processors)[0])
        if not times:
            raise RunFailed("The flow around the part could not be started.")
        return times[-1][1]

    def _drop_times(self, keep: str) -> None:
        """Every rank's solutions but the latest (and the initial ``0``):
        each is tens of megabytes, and only the latest starts the next
        angle."""
        lay = self.layout
        assert lay is not None
        for d in solution_dirs(self.case_dir, lay.processors):
            for value, name in time_dirs(d):
                if name not in (keep, "0"):
                    shutil.rmtree(os.path.join(d, name), ignore_errors=True)

    def _set_stop(self, start: int, cap: int) -> None:
        _write_text(os.path.join(self.case_dir, "system", "controlDict"), "dictionary", "controlDict",
                    sweep_control(start, cap, "writeNow"))

    def _solve_angle(
        self, alpha: float, t_name: str, t_now: int, cap: int, window: int, f0: float, share: float
    ) -> Tuple[bool, int]:
        tail = DatTail(os.path.join(self.case_dir, "postProcessing", "coefficients", t_name, "coefficient.dat"))
        history: Dict[str, List[float]] = {"Cd": [], "Cl": [], "Cs": [], "Cm": []}
        state = {"iteration": 0, "residuals": {}, "last_emit": 0.0, "stopping": False,
                 "converged": False, "pending": None}

        def read() -> None:
            rows = tail.read()
            if not rows:
                return
            cols = [tail.column(n) for n in ("Cd", "Cl", "Cs", "CmPitch")]
            if min(cols) < 0:
                return
            for r in rows:
                for key, c in zip(("Cd", "Cl", "Cs", "Cm"), cols):
                    history[key].append(_num(r[c]))

        def flush(force: bool = False) -> None:
            it = state["iteration"]
            if it <= t_now:
                return
            read()
            coeffs = {k: v[-1] for k, v in history.items() if v}
            if "Cs" in coeffs:
                coeffs["Cs"] = -coeffs["Cs"]  # as a study's events: drag x up
            done = min((it - t_now) / float(cap), 1.0)
            event = {
                "kind": "iteration",
                "iteration": it,
                "angle": float(alpha),
                "fraction": round(f0 + share * done, 4),
                "residuals": _finite(state["residuals"]),
                "coefficients": _finite(coeffs),
            }
            now = time.monotonic()
            if force or now - state["last_emit"] >= 0.1:
                self._fraction = max(self._fraction, event["fraction"])
                self._emit(event)
                state["last_emit"] = now
                state["pending"] = None
            else:
                state["pending"] = event
            if not state["stopping"] and _settled(history, window):
                state["stopping"] = True
                state["converged"] = True
                self._set_stop(t_now, cap)

        def on_line(line: str) -> None:
            m = _TIME.match(line)
            if m:
                flush()
                state["iteration"] = int(float(m.group(1)))
                state["residuals"] = {}
                return
            m = _RESIDUAL.search(line)
            if m:
                name = m.group(1)
                if name in ("Ux", "Uy", "Uz", "p", "k", "omega") and name not in state["residuals"]:
                    state["residuals"][name] = _num(m.group(2))

        status = self._program("simpleFoam", [], "solve", parallel=True, on_line=on_line)
        flush(force=True)
        if state["pending"] is not None:
            self._emit(state["pending"])
        if status != 0:
            raise RunFailed(self._solver_failure(), self._log("solve"))
        read()
        return bool(state["converged"]), len(history["Cd"])


def _deg(alpha: float) -> str:
    return ("%g°" % alpha).replace("-", "−")


def run_sweep(
    setup: SweepSetup,
    mesh: PartMesh,
    case_dir: str,
    on_event: Callable[[dict], None] = lambda e: None,
    cancel: Optional[threading.Event] = None,
    foam: Optional[Foam] = None,
) -> SweepResults:
    """Convenience: locate OpenFOAM and run one sweep."""
    foam = foam or Foam.locate()
    if foam is None:
        raise RunFailed(MISSING_MESSAGE)
    return SweepRun(foam, setup, mesh, case_dir, on_event, cancel or threading.Event()).run()


__all__ = [
    "DEFAULT_ANGLES",
    "SweepResults",
    "SweepRun",
    "SweepSetup",
    "flight_layout",
    "free_stream",
    "read_angle",
    "run_sweep",
    "set_free_stream",
    "sweep_control",
    "sweep_fields",
    "sweep_functions",
    "transfer",
    "wind_axes",
    "write_sweep_case",
]
