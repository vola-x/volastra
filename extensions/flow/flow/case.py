"""Writing the wind-tunnel case for a part.

Responsibilities: from a ``Setup`` and a ``PartMesh``, lay out the virtual
wind tunnel (``Layout``: every size, level and position, computed and
testable without OpenFOAM) and write it as an OpenFOAM case directory.

The case, and why:

- Steady incompressible RANS (``simpleFoam``), k-omega SST with wall
  functions, schemes and linear solvers from OpenFOAM's motorBike
  tutorial, which is this exact problem (external flow round a bluff
  vehicle on a snapped hex mesh). Not its pressure-velocity coupling:
  motorBike's SIMPLEC with U relaxed at 0.9 oscillates on a cube without
  end, round a mean that is 0.93 one run and 1.15 the next (the mesher's
  noise and the number of ranks decide); plain SIMPLE relaxed at p 0.3,
  U 0.7 settles on the same mesh to a steady Cd 1.11 in ~700 iterations,
  at the same cost an iteration.
- Built in the canonical frame (air along +X, Z up, metres); see
  ``geometry.Frame``.
- The tunnel is a box sized from the part's size D = max(length, width,
  height): 3 D upstream, 7 D downstream (the wake of a bluff body is
  several D long and should leave through the outlet, not hit it), 4 D
  beside and above (blockage, the part's frontal area over the tunnel's
  cross-section, is then at most 1/81 = 1.2%). Ground off: the part sits
  in the middle, the four walls slip (no friction, no boundary layer).
  Ground on: the floor is at the part's lowest point plus a tiny
  penetration, and moves with the air (a moving wall at the free-stream
  speed, a road). The penetration (a tenth of the finest surface cell)
  keeps a part resting on the floor from putting its bottom face exactly
  on the tunnel's boundary, a coincidence the mesher may resolve either
  way; the floor cuts the part a hair above its lowest point instead.
  Verified: a 400 x 160 x 120 mm box on the ground meshes (160k cells)
  and settles (Cd 0.83 on its frontal area, Cl 1.31: the suction on its
  top, with nothing under it).
- The background mesh has cubic cells of D/2 (the mesher wants cubes),
  counted from a point a fraction of a cell off the part (``GRID_OFFSET``).
  The mesh is refined to ``levels.surface`` on the part (the second number
  where its surface curves by more than 30 degrees within a cell), to
  ``levels.features`` along its sharp edges, and in two boxes, round the
  part and its near wake (``near``) and round the wake (``wake``). A long
  or flat part gets up to two more levels on and near its surface
  (``slenderness``). Measured on the 100 mm cube (2026-10-16, 4 ranks):
  Coarse 127k cells, meshed in 11 s, whole run ~1 min; Medium 692k cells,
  46 s, whole run ~6 min. Fine is one more level again (estimated 4-5M
  cells; not run).
- No boundary-layer cells: adding them is the mesher's slowest and most
  fragile step, and wall functions take the snapped cells as they are.
  The first cells' y+ is estimated, not measured: ~100 on the 100 mm cube
  at 20 m/s, ~10 on the 10 mm one, hundreds on a car at Coarse.
- Inlet turbulence: intensity 0.5% and eddy-viscosity ratio 10 (a quiet
  wind tunnel / still air): k = 1.5 (0.005 U)^2, omega = k / (10 nu).
- Outputs, all by OpenFOAM's own function objects: force coefficients
  every iteration (``coefficients``), forces of each body in newtons
  (``force_bodyN``), residuals (``residuals``), and at the final write the
  pressure on the part (``partPressure``, raw), 11 velocity slices
  (``slices``, legacy VTK) and the flow itself, velocity and pressure, in
  two lattices round the part (``field``, legacy VTK; ``field_grids``):
  the extension traces streamlines from wherever the user puts them
  without running anything again (``trace``).

The stop when the coefficients have settled is ours (see
``convergence.py``): the run edits ``controlDict``'s ``stopAt`` to
``writeNow``, which OpenFOAM picks up at the next iteration.
"""

from __future__ import annotations

import math
import os
import shutil
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Sequence, Tuple

import wire

from .geometry import (
    Frame,
    PartMesh,
    canonical_bounds,
    region_name,
    write_obj,
)

FLUIDS: Dict[str, Tuple[float, float]] = {
    # name: (density kg/m3, kinematic viscosity m2/s)
    "air": (1.225, 1.5e-5),
    "water": (998.0, 1.0e-6),
}

TURBULENCE_INTENSITY = 0.005
VISCOSITY_RATIO = 10.0

SURFACE_NAME = "part"  # the geometry's name; its regions' boundaries are bodyN
BODIES_GROUP = "bodies"  # every body's boundary is in this group


@dataclass
class Setup:
    """What the user asks for.

    speed: free-stream speed, m/s. direction: the axis of the PART's frame
    the air moves along ('+x', '-x', '+y', '-y'). fluid: 'air' or 'water'.
    ground: a road under the part, moving with the air; off, free air all
    round. mesh: 'coarse', 'medium' or 'fine'. ref_area: m2 (the frontal
    area or the user's value). ref_length: m.
    """

    speed: float
    direction: str
    fluid: str = "air"
    ground: bool = False
    mesh: str = "coarse"
    ref_area: float = 1.0
    ref_length: float = 1.0

    def check(self) -> None:
        if not (self.speed > 0.0):
            raise ValueError("speed must be positive")
        if self.direction not in ("+x", "-x", "+y", "-y"):
            raise ValueError("direction must be +x, -x, +y or -y")
        if self.fluid not in FLUIDS:
            raise ValueError("fluid must be one of %s" % ", ".join(sorted(FLUIDS)))
        if self.mesh not in MESH_LEVELS:
            raise ValueError("mesh must be coarse, medium or fine")
        if not (self.ref_area > 0.0 and self.ref_length > 0.0):
            raise ValueError("the reference area and length must be positive")

    @property
    def density(self) -> float:
        return FLUIDS[self.fluid][0]

    @property
    def viscosity(self) -> float:
        return FLUIDS[self.fluid][1]

    @property
    def reynolds(self) -> float:
        return self.speed * self.ref_length / self.viscosity

    def to_json(self) -> dict:
        return {
            "speed": self.speed,
            "direction": self.direction,
            "fluid": self.fluid,
            "ground": self.ground,
            "mesh": self.mesh,
            "ref_area": self.ref_area,
            "ref_length": self.ref_length,
        }

    @staticmethod
    def from_json(d: dict) -> "Setup":
        return Setup(
            speed=float(d["speed"]),
            direction=str(d["direction"]),
            fluid=str(d.get("fluid", "air")),
            ground=bool(d.get("ground", False)),
            mesh=str(d.get("mesh", "coarse")),
            ref_area=float(d.get("ref_area", 1.0)),
            ref_length=float(d.get("ref_length", 1.0)),
        )


@dataclass(frozen=True)
class MeshLevel:
    """Refinement levels of one mesh setting, counted from the background
    cell (D/2): level n has cells of D / 2^(n+1)."""

    surface: Tuple[int, int]  # (everywhere on the part, where it curves sharply)
    features: int  # along sharp edges
    near: int  # in a box round the part and its near wake
    wake: int  # in a longer box round the wake
    max_iterations: int
    window: int  # iterations the convergence test averages over
    processors: int  # at most, unless CAD_FLOW_PROCESSORS says more


# Four ranks at most by default, whatever the level: a study runs while the
# user keeps working in the app, so it leaves at least half the machine
# free (see ``default_processors``).
MESH_LEVELS: Dict[str, MeshLevel] = {
    "coarse": MeshLevel((4, 5), 5, 3, 2, max_iterations=1000, window=100, processors=4),
    "medium": MeshLevel((5, 6), 6, 4, 3, max_iterations=1500, window=150, processors=4),
    "fine": MeshLevel((6, 7), 7, 5, 4, max_iterations=2000, window=200, processors=4),
}

PROCESSORS_ENV = "CAD_FLOW_PROCESSORS"

UPSTREAM = 3.0  # in D
DOWNSTREAM = 7.0
LATERAL = 4.0
BACKGROUND = 0.5  # background cell, in D
GRID_OFFSET = 0.37  # of the finest cell: the background grid's offset from the part
SLICES = 11
# The flow kept for streamlines placed after the run (``trace``): about this
# many samples in a lattice round the part and its near wake, and in a
# coarser one round that out to the wake; see ``field_grids``.
FIELD_NEAR_POINTS = 250_000
FIELD_FAR_POINTS = 150_000


@dataclass
class Box:
    lo: List[float]
    hi: List[float]


@dataclass
class Grid:
    """A lattice of samples of the flow, canonical frame: point (i, j, k)
    is at ``origin + spacing * (i, j, k)`` for i < counts[0] and so on.
    Metres in the case, millimetres in results (``results.Field``).
    ``name`` is the sample set's, and its file's."""

    name: str
    origin: List[float]
    spacing: float
    counts: Tuple[int, int, int]

    @property
    def size(self) -> int:
        return self.counts[0] * self.counts[1] * self.counts[2]

    def scaled(self, k: float) -> "Grid":
        return Grid(self.name, [v * k for v in self.origin], self.spacing * k, self.counts)

    def to_json(self) -> dict:
        return {"name": self.name, "origin": list(self.origin), "spacing": self.spacing,
                "counts": list(self.counts)}

    @staticmethod
    def from_json(d: dict) -> "Grid":
        c = d["counts"]
        return Grid(str(d["name"]), [float(v) for v in d["origin"]], float(d["spacing"]),
                    (int(c[0]), int(c[1]), int(c[2])))


def lattice(name: str, lo: Sequence[float], hi: Sequence[float], points: int) -> Grid:
    """About ``points`` samples, cubic, covering the box lo..hi. Shifted
    off the box's corner by a small odd fraction of a spacing, so no row
    lies exactly on a face of a box-like part or of the background mesh
    (where a sample falls on either side, a coin toss)."""
    ext = [max(hi[i] - lo[i], 1e-9) for i in range(3)]
    s = (ext[0] * ext[1] * ext[2] / float(max(points, 8))) ** (1.0 / 3.0)
    counts = tuple(max(2, int(math.ceil(e / s)) + 1) for e in ext)
    origin = [lo[i] + 0.0137 * s for i in range(3)]
    return Grid(name, origin, s, counts)  # type: ignore[arg-type]


def field_grids(lo: Sequence[float], hi: Sequence[float], floor: float, ground: bool,
                domain: Box) -> List[Grid]:
    """Where the flow is kept, to trace streamlines from after the run.

    ``near``: round the part and its near wake, sized by the part's middle
    dimension M (a wing's chord, a car's width), not its largest, so a
    long or wide part keeps fine samples: half an M upstream, one M
    downstream, 0.4 M beside, above and below. ``far``: the air the
    streamlines come from and go to, sized by the largest dimension D: one
    D upstream, 2.5 downstream, 0.75 round. The 100 mm cube gets a 3.2 mm
    near lattice (its surface cells are 1.6 to 3.1 mm, the box round it
    6.25 mm), the flying wing 18 mm (its cells 7 to 14 mm on the surface,
    28 mm round it): about as fine as the mesh they sample, finer would
    only interpolate it. Both stay in the tunnel; on the ground they start
    at the floor."""
    ext = [hi[i] - lo[i] for i in range(3)]
    d = max(ext)
    m = sorted(ext)[1] or d

    def clip(a: List[float], b: List[float]) -> Tuple[List[float], List[float]]:
        a = [max(a[i], domain.lo[i]) for i in range(3)]
        b = [min(b[i], domain.hi[i]) for i in range(3)]
        if ground:
            a[2] = max(a[2], floor)
        return a, b

    near = clip([lo[0] - 0.5 * m, lo[1] - 0.4 * m, lo[2] - 0.4 * m],
                [hi[0] + 1.0 * m, hi[1] + 0.4 * m, hi[2] + 0.4 * m])
    far = clip([lo[0] - 1.0 * d, lo[1] - 0.75 * d, lo[2] - 0.75 * d],
               [hi[0] + 2.5 * d, hi[1] + 0.75 * d, hi[2] + 0.75 * d])
    return [lattice("near", near[0], near[1], FIELD_NEAR_POINTS),
            lattice("far", far[0], far[1], FIELD_FAR_POINTS)]


@dataclass
class Layout:
    """Every size and position of the case, canonical frame, metres."""

    frame: Frame
    part: Box  # the part's bounds
    size: float  # D
    cell: float  # background cell
    domain: Box
    divisions: Tuple[int, int, int]
    floor: float  # z of the floor (the domain's bottom)
    location: Tuple[float, float, float]  # a point in the air
    near: Box
    wake: Box
    levels: MeshLevel
    window: Box  # where slices are kept
    slice_y: List[float]  # slice planes, canonical y
    grids: List[Grid]  # where the flow is kept for streamlines
    processors: int
    bodies: List[int] = field(default_factory=list)  # bodies written, by index

    def cell_at(self, level: int) -> float:
        return self.cell / (2 ** level)


def _snap_out(lo: float, hi: float, anchor: float, h: float) -> Tuple[float, float, int]:
    """Grow [lo, hi] to whole cells of size h counted from ``anchor``."""
    n_lo = math.floor((lo - anchor) / h + 1e-9)
    n_hi = math.ceil((hi - anchor) / h - 1e-9)
    return anchor + n_lo * h, anchor + n_hi * h, int(n_hi - n_lo)


def _performance_cores() -> int:
    """Apple silicon's performance cores (0 elsewhere): its efficiency
    cores slow the others down, every rank waiting for the slowest at each
    iteration (12 ranks on an M2 Max ran slower than 8, see run.py)."""
    try:
        import subprocess

        out = subprocess.run(
            ["/usr/sbin/sysctl", "-n", "hw.perflevel0.physicalcpu"],
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=5,
        ).stdout.decode()
        return int(out.strip() or 0)
    except Exception:
        return 0


def default_processors(limit: int) -> int:
    """How many ranks a study runs on.

    ``CAD_FLOW_PROCESSORS``, when set to a positive number, decides
    (up to the machine's cores). Otherwise at most half the machine's
    cores, at most ``limit`` (4, the levels' cap), at most its performance
    cores, at least 1: the app must stay usable while a study runs, and
    the speed-up past 4 ranks is small on meshes of this size (the cube at
    Coarse: 1 rank 38 s, 4 ranks 25 s, 8 ranks 14 s for 150 iterations).
    """
    cores = os.cpu_count() or 1
    wanted = os.environ.get(PROCESSORS_ENV, "").strip()
    if wanted:
        try:
            n = int(wanted)
        except ValueError:
            n = 0
        if n > 0:
            return max(1, min(n, cores))
    n = min(limit, max(1, cores // 2))
    perf = _performance_cores()
    if perf > 0:
        n = min(n, perf)
    return max(1, n)


def slenderness(ext: Sequence[float]) -> int:
    """Extra refinement levels for a long or flat part, 0 to 2.

    The levels count from the background cell, which is sized from the
    part's largest dimension D; the cells on a long part's surface would
    then be coarse across its smaller ones (a box 400 x 160 x 120 got 10
    cells up its height at Coarse). One more level for each doubling from
    the middle dimension up to D, rounded, at most 2: the surface is then
    resolved from the middle dimension, as a cube is from its side.
    """
    middle = sorted(ext)[1]
    if middle <= 0.0:
        return 2
    return int(max(0, min(2, round(math.log(max(ext) / middle, 2)))))


def shifted(lv: MeshLevel, extra: int) -> MeshLevel:
    """``lv`` with ``extra`` more levels on and near the surface (not in
    the wake box, which is sized by D anyway)."""
    if extra <= 0:
        return lv
    return MeshLevel(
        (lv.surface[0] + extra, lv.surface[1] + extra),
        lv.features + extra,
        lv.near + extra,
        lv.wake,
        lv.max_iterations,
        lv.window,
        lv.processors,
    )


def layout(setup: Setup, mesh: PartMesh, processors: Optional[int] = None) -> Layout:
    """Size the tunnel and its refinement for this part and setup."""
    setup.check()
    frame = Frame(setup.direction)
    lo, hi = canonical_bounds(mesh, frame, 0.001)
    ext = [hi[i] - lo[i] for i in range(3)]
    size = max(ext)
    if not size > 0.0:
        raise ValueError("the part has no size")
    levels = shifted(MESH_LEVELS[setup.mesh], slenderness(ext))
    h = BACKGROUND * size
    centre = [(lo[i] + hi[i]) / 2.0 for i in range(3)]
    finest = h / 2 ** max(levels.surface[1], levels.features)

    # The cells are counted from a point a fraction of the finest cell off
    # the part's corner, so no face of a box-like part lies exactly on cell
    # faces at any level (a tie the mesher breaks differently from run to
    # run; measured on the cube: 128 689 to 129 291 cells, and Cd 0.93 or
    # 1.15, from the same dictionaries).
    off = GRID_OFFSET * finest
    x0, x1, nx = _snap_out(lo[0] - UPSTREAM * size, hi[0] + DOWNSTREAM * size, lo[0] - off, h)
    half_y = ext[1] / 2.0 + LATERAL * size
    y0, y1, ny = _snap_out(centre[1] - half_y, centre[1] + half_y, lo[1] - off, h)
    if setup.ground:
        floor = lo[2] + 0.1 * finest
        z0, z1, nz = _snap_out(floor, hi[2] + LATERAL * size, floor, h)
    else:
        half_z = ext[2] / 2.0 + LATERAL * size
        z0, z1, nz = _snap_out(centre[2] - half_z, centre[2] + half_z, lo[2] - off, h)
        floor = z0

    def box(up, down, side, below, above):
        zlo = floor if setup.ground else lo[2] - below * size
        return Box(
            [lo[0] - up * size, lo[1] - side * size, zlo],
            [hi[0] + down * size, hi[1] + side * size, hi[2] + above * size],
        )

    near = box(0.5, 1.5, 0.5, 0.5, 0.5)
    wake = box(1.0, 4.0, 1.0, 1.0, 1.0)

    # Slices: 1 length upstream to 3 downstream, 1.5 above; the length here
    # is max(length, height) so a thin part still gets a window tall enough
    # to show its wake.
    c = max(ext[0], ext[2])
    wz0 = floor if setup.ground else lo[2] - c
    window = Box([lo[0] - c, y0, wz0], [hi[0] + 3.0 * c, y1, hi[2] + 1.5 * c])

    # Slices span the width; the outer two sit just inside the part's
    # sides so they do not graze a flat side face.
    slice_y = []
    for k in range(SLICES):
        t = -1.0 + 2.0 * k / (SLICES - 1)
        slice_y.append(centre[1] + t * 0.98 * ext[1] / 2.0)

    grids = field_grids(lo, hi, floor, setup.ground, Box([x0, y0, z0], [x1, y1, z1]))

    # A point in the air, upstream, off every cell face.
    location = (
        lo[0] - 1.5 * size + 0.0731 * h,
        centre[1] + 0.0317 * h,
        max(centre[2], floor + 0.5 * size) + 0.0173 * h,
    )
    procs = processors if processors is not None else default_processors(levels.processors)
    return Layout(
        frame=frame,
        part=Box(list(lo), list(hi)),
        size=size,
        cell=h,
        domain=Box([x0, y0, z0], [x1, y1, z1]),
        divisions=(nx, ny, nz),
        floor=floor,
        location=location,
        near=near,
        wake=wake,
        levels=levels,
        window=window,
        slice_y=slice_y,
        grids=grids,
        processors=max(1, procs),
    )


# --- writing ---------------------------------------------------------------

_HEADER = """/*--------------------------------*- C++ -*----------------------------------*\\
  Written by %s's flow studies.
\\*---------------------------------------------------------------------------*/
FoamFile
{
    version     2.0;
    format      ascii;
    class       %s;
    object      %s;
}

"""


def _v(p: Sequence[float]) -> str:
    return "(%.9g %.9g %.9g)" % (p[0], p[1], p[2])


def _write(path: str, cls: str, obj: str, body: str) -> None:
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(_HEADER % (wire.APP, cls, obj))
        f.write(body)


def write_case(case_dir: str, setup: Setup, mesh: PartMesh, lay: Layout) -> None:
    """Write the whole case into ``case_dir`` (created; must be empty or
    absent: a case is never written over a previous run)."""
    os.makedirs(case_dir, exist_ok=True)
    tri_dir = os.path.join(case_dir, "constant", "triSurface")
    os.makedirs(tri_dir, exist_ok=True)
    lay.bodies = write_obj(mesh, os.path.join(tri_dir, SURFACE_NAME + ".obj"), lay.frame)
    sysd = os.path.join(case_dir, "system")
    _write(os.path.join(sysd, "blockMeshDict"), "dictionary", "blockMeshDict", block_mesh_dict(setup, lay))
    _write(
        os.path.join(sysd, "surfaceFeatureExtractDict"),
        "dictionary",
        "surfaceFeatureExtractDict",
        SURFACE_FEATURES,
    )
    _write(os.path.join(sysd, "snappyHexMeshDict"), "dictionary", "snappyHexMeshDict", snappy_dict(lay))
    _write(os.path.join(sysd, "meshQualityDict"), "dictionary", "meshQualityDict", MESH_QUALITY)
    _write(os.path.join(sysd, "decomposeParDict"), "dictionary", "decomposeParDict", decompose_dict(lay))
    _write(os.path.join(sysd, "fvSchemes"), "dictionary", "fvSchemes", FV_SCHEMES)
    _write(os.path.join(sysd, "fvSolution"), "dictionary", "fvSolution", FV_SOLUTION)
    _write(os.path.join(sysd, "controlDict"), "dictionary", "controlDict", control_dict(lay))
    _write(os.path.join(sysd, "functions"), "dictionary", "functions", functions_dict(setup, lay))
    cons = os.path.join(case_dir, "constant")
    _write(
        os.path.join(cons, "transportProperties"),
        "dictionary",
        "transportProperties",
        "transportModel  Newtonian;\n\nnu              %.9g;\n" % setup.viscosity,
    )
    _write(os.path.join(cons, "turbulenceProperties"), "dictionary", "turbulenceProperties", TURBULENCE)
    for name, (cls, body) in initial_fields(setup).items():
        _write(os.path.join(case_dir, "0.orig", name), cls, name, body)


def install_fields(case_dir: str, processors: int) -> None:
    """Copy the initial fields where the solver reads them: ``0/``, or each
    ``processorN/0/`` of a parallel run. They only hold uniform values and
    boundary types (by patch group), so they fit whatever mesh the mesher
    made."""
    src = os.path.join(case_dir, "0.orig")
    targets = (
        [os.path.join(case_dir, "processor%d" % i, "0") for i in range(processors)]
        if processors > 1
        else [os.path.join(case_dir, "0")]
    )
    for dst in targets:
        if os.path.isdir(dst):
            shutil.rmtree(dst)
        shutil.copytree(src, dst)


def block_mesh_dict(setup: Setup, lay: Layout) -> str:
    (x0, y0, z0), (x1, y1, z1) = lay.domain.lo, lay.domain.hi
    nx, ny, nz = lay.divisions
    verts = [
        (x0, y0, z0), (x1, y0, z0), (x1, y1, z0), (x0, y1, z0),
        (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1),
    ]
    floor_type = "wall" if setup.ground else "patch"
    return """scale   1;

vertices
(
%s
);

blocks
(
    hex (0 1 2 3 4 5 6 7) (%d %d %d) simpleGrading (1 1 1)
);

edges
(
);

boundary
(
    inlet
    {
        type patch;
        faces ((0 4 7 3));
    }
    outlet
    {
        type patch;
        faces ((2 6 5 1));
    }
    sides
    {
        type patch;
        faces ((1 5 4 0) (3 7 6 2));
    }
    top
    {
        type patch;
        faces ((4 5 6 7));
    }
    floor
    {
        type %s;
        faces ((0 3 2 1));
    }
);
""" % (
        "\n".join("    " + _v(p) for p in verts),
        nx,
        ny,
        nz,
        floor_type,
    )


SURFACE_FEATURES = """part.obj
{
    extractionMethod    extractFromSurface;

    // Edges where the faces meet at less than 150 degrees are sharp.
    includedAngle       150;

    subsetFeatures
    {
        nonManifoldEdges    no;
        openEdges           yes;
    }

    writeObj            no;
}
"""


def snappy_dict(lay: Layout) -> str:
    lv = lay.levels
    return """castellatedMesh true;
snap            true;
addLayers       false;

geometry
{
    part.obj
    {
        type triSurfaceMesh;
        name %(surface)s;
        // Each body's region named for itself: OpenFOAM would otherwise
        // name a lone region after the surface, and several after both.
        regions
        {
%(regions)s        }
    }
    nearBox
    {
        type box;
        min  %(near_lo)s;
        max  %(near_hi)s;
    }
    wakeBox
    {
        type box;
        min  %(wake_lo)s;
        max  %(wake_hi)s;
    }
}

castellatedMeshControls
{
    maxLocalCells       2000000;
    maxGlobalCells      40000000;
    minRefinementCells  10;
    maxLoadUnbalance    0.10;
    nCellsBetweenLevels 3;

    features
    (
        {
            file "part.eMesh";
            level %(features)d;
        }
    );

    refinementSurfaces
    {
        %(surface)s
        {
            level (%(smin)d %(smax)d);
            patchInfo
            {
                type wall;
                inGroups (%(group)s);
            }
        }
    }

    resolveFeatureAngle 30;

    refinementRegions
    {
        nearBox
        {
            mode inside;
            levels ((1E15 %(near)d));
        }
        wakeBox
        {
            mode inside;
            levels ((1E15 %(wake)d));
        }
    }

    locationInMesh %(location)s;
    allowFreeStandingZoneFaces true;
}

snapControls
{
    nSmoothPatch            3;
    tolerance               2.0;
    nSolveIter              30;
    nRelaxIter              5;
    nFeatureSnapIter        10;
    implicitFeatureSnap     false;
    explicitFeatureSnap     true;
    multiRegionFeatureSnap  false;
}

addLayersControls
{
    relativeSizes           true;
    layers
    {
    }
    expansionRatio          1.0;
    finalLayerThickness     0.3;
    minThickness            0.1;
    nGrow                   0;
    featureAngle            60;
    slipFeatureAngle        30;
    nRelaxIter              3;
    nSmoothSurfaceNormals   1;
    nSmoothNormals          3;
    nSmoothThickness        10;
    maxFaceThicknessRatio   0.5;
    maxThicknessToMedialRatio 0.3;
    minMedialAxisAngle      90;
    nBufferCellsNoExtrude   0;
    nLayerIter              50;
}

meshQualityControls
{
    #include "meshQualityDict"
    nSmoothScale    4;
    errorReduction  0.75;
}

writeFlags
(
);

mergeTolerance 1e-6;
""" % {
        "surface": SURFACE_NAME,
        "group": BODIES_GROUP,
        "near_lo": _v(lay.near.lo),
        "near_hi": _v(lay.near.hi),
        "wake_lo": _v(lay.wake.lo),
        "wake_hi": _v(lay.wake.hi),
        "features": lv.features,
        "smin": lv.surface[0],
        "smax": lv.surface[1],
        "near": lv.near,
        "wake": lv.wake,
        "location": _v(lay.location),
        "regions": "".join(
            "            %s { name %s; }\n" % (region_name(b), region_name(b)) for b in lay.bodies
        ),
    }


MESH_QUALITY = """#includeEtc "caseDicts/meshQualityDict"

minFaceWeight 0.02;
"""


def decompose_dict(lay: Layout) -> str:
    return """numberOfSubdomains %d;

method          scotch;
""" % lay.processors


FV_SCHEMES = """ddtSchemes
{
    default         steadyState;
}

gradSchemes
{
    default         Gauss linear;
    grad(U)         cellLimited Gauss linear 1;
}

divSchemes
{
    default         none;
    div(phi,U)      bounded Gauss linearUpwindV grad(U);
    turbulence      bounded Gauss upwind;
    div(phi,k)      $turbulence;
    div(phi,omega)  $turbulence;
    div((nuEff*dev2(T(grad(U))))) Gauss linear;
}

laplacianSchemes
{
    default         Gauss linear corrected;
}

interpolationSchemes
{
    default         linear;
}

snGradSchemes
{
    default         corrected;
}

wallDist
{
    method          meshWave;
}
"""

FV_SOLUTION = """solvers
{
    p
    {
        solver          GAMG;
        smoother        GaussSeidel;
        tolerance       1e-7;
        relTol          0.01;
    }

    Phi
    {
        $p;
    }

    U
    {
        solver          smoothSolver;
        smoother        GaussSeidel;
        tolerance       1e-8;
        relTol          0.1;
        nSweeps         1;
    }

    "(k|omega)"
    {
        solver          smoothSolver;
        smoother        GaussSeidel;
        tolerance       1e-8;
        relTol          0.1;
        nSweeps         1;
    }
}

SIMPLE
{
    nNonOrthogonalCorrectors 0;
    consistent      no;
}

potentialFlow
{
    nNonOrthogonalCorrectors 10;
}

// Plain SIMPLE, strongly relaxed, not motorBike's SIMPLEC (U 0.9): on the
// cube that one never settles; it oscillates (lift +-0.3) round one of two
// means, Cd 0.93 or 1.15, picked by mesher noise and the number of ranks.
// This one settles to the steady solution, Cd 1.11, at the same cost an
// iteration.
relaxationFactors
{
    fields
    {
        p               0.3;
    }
    equations
    {
        U               0.7;
        k               0.7;
        omega           0.7;
    }
}

cache
{
    grad(U);
}
"""

TURBULENCE = """simulationType      RAS;

RAS
{
    RASModel        kOmegaSST;
    turbulence      on;
    printCoeffs     on;
}
"""


def control_dict(lay: Layout, stop_at: str = "endTime") -> str:
    n = lay.levels.max_iterations
    return """application     simpleFoam;

startFrom       startTime;
startTime       0;
stopAt          %s;
endTime         %d;
deltaT          1;

// Only the last iteration is written: the outputs we keep come from
// function objects; the fields are written once, for whoever looks deeper.
writeControl    timeStep;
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
""" % (stop_at, n, n)


def functions_dict(
    setup: Setup,
    lay: Layout,
    cofr: Optional[Sequence[float]] = None,
    drag_dir: Sequence[float] = (1.0, 0.0, 0.0),
    lift_dir: Sequence[float] = (0.0, 0.0, 1.0),
    slices: bool = True,
) -> str:
    """The function objects: what the run measures and samples.

    ``cofr``: the point the coefficients' moments are about (canonical,
    m; the part's centre by default); ``drag_dir`` and ``lift_dir`` the
    coefficients' axes (a flight sweep turns them with the air,
    ``flight.sweep``); ``slices``: the speed slices, left out of a sweep.
    """
    rho = setup.density
    centre = [(lay.part.lo[i] + lay.part.hi[i]) / 2.0 for i in range(3)]
    reference = list(cofr) if cofr is not None else centre
    out = []
    out.append(
        """coefficients
{
    type            forceCoeffs;
    libs            (forces);
    writeControl    timeStep;
    writeInterval   1;
    log             false;
    patches         (%(group)s);
    rho             rhoInf;
    rhoInf          %(rho).9g;
    // Drag along +X (e1), lift along +Z (e3); OpenFOAM's side force is
    // along e2 = e3 x e1 = +Y. Both directions are required (the header's
    // documentation says CofR alone does; v2606 asks for them).
    CofR            %(cofr)s;
    dragDir         %(drag)s;
    liftDir         %(lift)s;
    magUInf         %(speed).9g;
    lRef            %(lref).9g;
    Aref            %(aref).9g;
}
"""
        % {
            "group": BODIES_GROUP,
            "rho": rho,
            "cofr": _v(reference),
            "drag": _v(drag_dir),
            "lift": _v(lift_dir),
            "speed": setup.speed,
            "lref": setup.ref_length,
            "aref": setup.ref_area,
        }
    )
    for body in lay.bodies:
        out.append(
            """force_%(region)s
{
    type            forces;
    libs            (forces);
    writeControl    timeStep;
    writeInterval   1;
    log             false;
    patches         (%(region)s);
    rho             rhoInf;
    rhoInf          %(rho).9g;
    CofR            %(cofr)s;
}
"""
            % {
                "region": region_name(body),
                "rho": rho,
                "cofr": _v(centre),
            }
        )
    out.append(
        """residuals
{
    type            solverInfo;
    libs            (utilityFunctionObjects);
    fields          (U p k omega);
    writeResidualFields no;
}
"""
    )
    w = lay.window
    out.append(
        """partPressure
{
    type            surfaces;
    libs            (sampling);
    writeControl    writeTime;
    fields          (p);
    surfaceFormat   raw;
    formatOptions
    {
        raw
        {
            precision 8;
        }
    }
    surfaces
    {
        part
        {
            type        patch;
            patches     (%s);
            interpolate false;
        }
    }
}
"""
        % BODIES_GROUP
    )
    planes = []
    for k, y in enumerate(lay.slice_y):
        planes.append(
            """        slice%d
        {
            type        cuttingPlane;
            point       (0 %.9g 0);
            normal      (0 1 0);
            bounds      %s %s;
            interpolate true;
        }
"""
            % (k, y, _v(w.lo), _v(w.hi))
        )
    if slices:
        out.append(
            """slices
{
    type            surfaces;
    libs            (sampling);
    writeControl    writeTime;
    fields          (U);
    interpolationScheme cellPoint;
    surfaceFormat   vtk;
    formatOptions
    {
        vtk
        {
            format  binary;
            legacy  true;
        }
    }
    surfaces
    {
%s    }
}
"""
            % "".join(planes)
        )
    sets = []
    for g in lay.grids:
        # OpenFOAM's array set puts point i at origin + i * span / (n + 1)
        # for i = 1..n: an origin one spacing back and a span of n + 1
        # spacings give exactly the lattice
        sets.append(
            """        %s
        {
            type        array;
            axis        xyz;
            origin      %s;
            rotation
            {
                type    axes;
                e1      (1 0 0);
                e2      (0 1 0);
            }
            pointsDensity (%d %d %d);
            spanBox     %s;
        }
"""
            % (
                g.name,
                _v([g.origin[i] - g.spacing for i in range(3)]),
                g.counts[0],
                g.counts[1],
                g.counts[2],
                _v([g.spacing * (g.counts[i] + 1) for i in range(3)]),
            )
        )
    out.append(
        """field
{
    // the flow round the part, kept for the streamlines the extension
    // traces after the run (velocity and kinematic pressure)
    type            sets;
    libs            (sampling);
    writeControl    writeTime;
    interpolationScheme cellPoint;
    setFormat       vtk;
    formatOptions
    {
        vtk
        {
            format  binary;
            legacy  true;
        }
    }
    fields          (U p);
    sets
    {
%s    }
}
"""
        % "".join(sets)
    )
    return "\n".join(out)


def inlet_turbulence(setup: Setup) -> Tuple[float, float]:
    """(k, omega) of the free stream: intensity 0.5%, eddy-viscosity ratio 10."""
    k = 1.5 * (TURBULENCE_INTENSITY * setup.speed) ** 2
    omega = k / (VISCOSITY_RATIO * setup.viscosity)
    return k, omega


def initial_fields(setup: Setup) -> Dict[str, Tuple[str, str]]:
    """name -> (class, body) of each field in ``0.orig``. Boundaries are
    named by patch and by group, so the files fit any mesh."""
    k, omega = inlet_turbulence(setup)
    u = "(%.9g 0 0)" % setup.speed
    ground = setup.ground

    def bc(inlet, outlet, slip, floor, body, internal, dims, cls):
        return (
            cls,
            """dimensions      %s;

internalField   uniform %s;

boundaryField
{
    #includeEtc "caseDicts/setConstraintTypes"

    inlet
    {
%s
    }
    outlet
    {
%s
    }
    "(sides|top)"
    {
%s
    }
    floor
    {
%s
    }
    %s
    {
%s
    }
}
"""
            % (dims, internal, inlet, outlet, slip, floor if ground else slip, BODIES_GROUP, body),
        )

    def ind(s):
        return "\n".join("        " + line for line in s.strip().splitlines())

    fields = {}
    fields["U"] = bc(
        ind("type fixedValue;\nvalue $internalField;"),
        ind("type inletOutlet;\ninletValue uniform (0 0 0);\nvalue $internalField;"),
        ind("type slip;"),
        ind("type fixedValue;\nvalue uniform %s;" % u),  # the road moves with the air
        ind("type noSlip;"),
        u,
        "[0 1 -1 0 0 0 0]",
        "volVectorField",
    )
    fields["p"] = bc(
        ind("type zeroGradient;"),
        ind("type fixedValue;\nvalue uniform 0;"),
        ind("type slip;"),
        ind("type zeroGradient;"),
        ind("type zeroGradient;"),
        "0",
        "[0 2 -2 0 0 0 0]",
        "volScalarField",
    )
    fields["k"] = bc(
        ind("type fixedValue;\nvalue $internalField;"),
        ind("type inletOutlet;\ninletValue $internalField;\nvalue $internalField;"),
        ind("type slip;"),
        ind("type kqRWallFunction;\nvalue $internalField;"),
        ind("type kqRWallFunction;\nvalue $internalField;"),
        "%.9g" % k,
        "[0 2 -2 0 0 0 0]",
        "volScalarField",
    )
    fields["omega"] = bc(
        ind("type fixedValue;\nvalue $internalField;"),
        ind("type inletOutlet;\ninletValue $internalField;\nvalue $internalField;"),
        ind("type slip;"),
        ind("type omegaWallFunction;\nvalue $internalField;"),
        ind("type omegaWallFunction;\nvalue $internalField;"),
        "%.9g" % omega,
        "[0 0 -1 0 0 0 0]",
        "volScalarField",
    )
    fields["nut"] = bc(
        ind("type calculated;\nvalue uniform 0;"),
        ind("type calculated;\nvalue uniform 0;"),
        ind("type calculated;\nvalue uniform 0;"),
        ind("type nutkWallFunction;\nvalue uniform 0;"),
        ind("type nutkWallFunction;\nvalue uniform 0;"),
        "0",
        "[0 2 -1 0 0 0 0]",
        "volScalarField",
    )
    return fields


def set_stop(case_dir: str, lay: Layout, stop_at: str) -> None:
    """Rewrite ``controlDict`` with a new ``stopAt`` ('writeNow' ends the run
    at the next iteration, writing; the solver re-reads the file as it runs).
    Written to a temporary file and renamed so it is never read half
    written."""
    path = os.path.join(case_dir, "system", "controlDict")
    tmp = path + ".tmp"
    with open(tmp, "w") as f:
        f.write(_HEADER % (wire.APP, "dictionary", "controlDict"))
        f.write(control_dict(lay, stop_at))
    os.replace(tmp, path)
