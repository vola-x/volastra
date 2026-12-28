"""What a study found, read from OpenFOAM's outputs, in the part's frame.

Responsibilities:

- Parsers for the files the case's function objects write: the ``.dat``
  tables (coefficients, forces, residuals), raw surface samples, and
  legacy VTK polydata (slices and streamlines, binary or ASCII).
- ``Results`` and its parts (``Surface``, ``Slice``, ``Streamline``): every
  position in the PART's frame, in millimetres; velocities in m/s.
- ``collect``: build ``Results`` from a finished case, the flow kept
  round the part with them (``field``).
- ``map_to_vertices``: the pressure coefficient at each vertex of a
  tessellation of the part (nearest sample, through a uniform grid).

Axes, in the part's frame: drag along the flow direction, lift along +Z,
side along drag x up (positive to the right looking downstream). The
reference pressure of Cp is the far field (the outlet holds the pressure
at 0, and the solver's pressure is kinematic, p / rho): Cp = p / (U^2/2).
"""

from __future__ import annotations

import math
import os
import struct
from array import array
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Sequence, Tuple

from .field import Field, read_field
from .geometry import Frame, PartMesh

HISTORY_POINTS = 500
COEFFICIENTS = ("Cd", "Cl", "Cs")
RESIDUALS = ("Ux", "Uy", "Uz", "p", "k", "omega")


# --- results -------------------------------------------------------------


@dataclass
class Surface:
    """Pressure on the part: sample points (part frame, mm, flat xyz) and
    the pressure coefficient at each (far-field reference)."""

    positions: array = field(default_factory=lambda: array("f"))
    cp: array = field(default_factory=lambda: array("f"))

    @property
    def count(self) -> int:
        return len(self.cp)


@dataclass
class Slice:
    """Velocity on a plane normal to the lateral (side) axis. ``offset`` is
    the plane's coordinate along that axis (part frame, mm, measured from
    the part frame's origin); positions are part frame, mm, flat xyz;
    triangles flat; speed the velocity magnitude at each point, m/s."""

    offset: float
    positions: array = field(default_factory=lambda: array("f"))
    triangles: array = field(default_factory=lambda: array("I"))
    speed: array = field(default_factory=lambda: array("f"))


@dataclass
class Streamline:
    """One streamline: positions (part frame, mm, flat xyz) and the speed
    at each, m/s, from its seed downstream. OpenFOAM's own, from a fixed
    rake: results of the first format have them; later ones keep the flow
    instead (``field``) and the extension traces its own."""

    positions: array = field(default_factory=lambda: array("f"))
    speed: array = field(default_factory=lambda: array("f"))


@dataclass
class Results:
    """Everything a study found. All positions in the PART's frame, mm.

    coefficients: {Cd, Cl, Cs}, the mean over the last ``window``
    iterations. forces: {drag, lift, side} in N, the same means times
    rho U^2/2 A_ref. Drag is along the flow, lift along +Z, side along
    drag x up. by_body: [{body, drag, lift, side}] in N, per body.
    history and residuals: per iteration, downsampled to at most 500
    points. lateral_axis: the slices' normal (the side axis), part frame.
    """

    setup: dict = field(default_factory=dict)
    coefficients: Dict[str, float] = field(default_factory=dict)
    forces: Dict[str, float] = field(default_factory=dict)
    reynolds: float = 0.0
    cells: int = 0
    iterations: int = 0
    converged: bool = False
    elapsed: float = 0.0
    window: int = 0
    history: Dict[str, list] = field(default_factory=dict)
    residuals: Dict[str, list] = field(default_factory=dict)
    by_body: List[dict] = field(default_factory=list)
    tunnel: Dict[str, list] = field(default_factory=dict)
    flow_axis: List[float] = field(default_factory=list)
    lateral_axis: List[float] = field(default_factory=list)
    surface: Surface = field(default_factory=Surface)
    slices: List[Slice] = field(default_factory=list)
    streamlines: List[Streamline] = field(default_factory=list)
    engine: dict = field(default_factory=dict)
    flow: Optional[Field] = None  # the flow round the part, for streamlines

    def summary(self) -> dict:
        """The JSON-friendly part (everything but the big arrays)."""
        return {
            "setup": self.setup,
            "coefficients": self.coefficients,
            "forces": self.forces,
            "reynolds": self.reynolds,
            "cells": self.cells,
            "iterations": self.iterations,
            "converged": self.converged,
            "elapsed": self.elapsed,
            "window": self.window,
            "history": self.history,
            "residuals": self.residuals,
            "by_body": self.by_body,
            "tunnel": self.tunnel,
            "flow_axis": self.flow_axis,
            "lateral_axis": self.lateral_axis,
            "engine": self.engine,
            "surface_points": self.surface.count,
            "slice_offsets": [s.offset for s in self.slices],
            "streamline_count": len(self.streamlines),
        }


# --- parsing ---------------------------------------------------------------


def read_dat(path: str) -> Tuple[List[str], List[List[str]]]:
    """A function object's table: (column names, rows of strings). The
    names are on the last comment line before the data."""
    names: List[str] = []
    rows: List[List[str]] = []
    with open(path) as f:
        for line in f:
            if line.startswith("#"):
                if not rows:
                    words = line[1:].split()
                    if words and words[0] == "Time":
                        names = words
                continue
            words = line.split()
            if words:
                rows.append(words)
    return names, rows


class DatTail:
    """Reads the complete lines a growing ``.dat`` file gained since the
    last call: the run's progress follows the solver through them."""

    def __init__(self, path: str):
        self.path = path
        self.names: List[str] = []
        self._pos = 0
        self._partial = ""

    def read(self) -> List[List[str]]:
        try:
            with open(self.path) as f:
                f.seek(self._pos)
                chunk = f.read()
                self._pos = f.tell()
        except OSError:
            return []
        text = self._partial + chunk
        lines = text.split("\n")
        self._partial = lines.pop()  # incomplete last line, if any
        rows = []
        for line in lines:
            if line.startswith("#"):
                words = line[1:].split()
                if words and words[0] == "Time":
                    self.names = words
                continue
            words = line.split()
            if words:
                rows.append(words)
        return rows

    def column(self, name: str) -> int:
        return self.names.index(name) if name in self.names else -1


def read_raw_surface(path: str) -> Tuple[array, array]:
    """A raw surface sample of a scalar: (flat xyz, values)."""
    xyz = array("d")
    vals = array("d")
    with open(path) as f:
        for line in f:
            if line.startswith("#"):
                continue
            w = line.split()
            if len(w) >= 4:
                xyz.extend((float(w[0]), float(w[1]), float(w[2])))
                vals.append(float(w[3]))
    return xyz, vals


@dataclass
class VtkPolyData:
    points: array  # flat xyz, float64 or float32
    polygons: List[List[int]]
    lines: List[List[int]]
    point_data: Dict[str, Tuple[int, array]]  # name -> (components, flat values)


def read_vtk(path: str) -> VtkPolyData:
    """A legacy VTK POLYDATA file, ASCII or binary (big-endian), as OpenFOAM
    writes them: FIELD arrays, POINTS, POLYGONS / LINES / VERTICES,
    POINT_DATA / CELL_DATA as FIELD arrays (cell data is skipped)."""
    with open(path, "rb") as f:
        data = f.read()
    pos = 0

    def line() -> str:
        nonlocal pos
        end = data.index(b"\n", pos)
        s = data[pos:end].decode("ascii", "replace").strip()
        pos = end + 1
        return s

    def next_line() -> str:
        while pos < len(data):
            s = line()
            if s:
                return s
        return ""

    line()  # "# vtk DataFile Version ..."
    line()  # title
    binary = line().upper().startswith("BINARY")
    tokens: List[str] = []

    def read_numbers(count: int, kind: str):
        """count numbers of kind 'f' (float32), 'd' (float64) or 'i'."""
        nonlocal pos
        if binary:
            size = {"f": 4, "d": 8, "i": 4}[kind]
            out = array(kind)
            out.frombytes(data[pos : pos + count * size])
            if struct.pack("=i", 1) != struct.pack(">i", 1):
                out.byteswap()  # legacy VTK binary is big-endian
            pos += count * size
            # the newline after a binary block
            if pos < len(data) and data[pos : pos + 1] == b"\n":
                pos += 1
            return out
        out = array("d" if kind != "i" else "i")
        while len(out) < count:
            s = line()
            for w in s.split():
                out.append(float(w) if kind != "i" else int(w))
        return out

    def kind_of(vtk_type: str) -> str:
        t = vtk_type.lower()
        if t in ("float",):
            return "f"
        if t in ("double",):
            return "d"
        return "i"

    points = array("f")
    polygons: List[List[int]] = []
    lines_: List[List[int]] = []
    point_data: Dict[str, Tuple[int, array]] = {}
    section = None  # None, "point", "cell"
    while pos < len(data):
        header = next_line()
        if not header:
            break
        words = header.split()
        key = words[0].upper()
        if key == "DATASET":
            continue
        if key == "FIELD":
            n = int(words[2])
            for _ in range(n):
                name, ncomp, ntup, typ = next_line().split()[:4]
                vals = read_numbers(int(ncomp) * int(ntup), kind_of(typ))
                if section == "point":
                    point_data[name] = (int(ncomp), vals)
            continue
        if key == "POINTS":
            n = int(words[1])
            points = read_numbers(3 * n, kind_of(words[2]))
            continue
        if key in ("POLYGONS", "LINES", "VERTICES"):
            n, size = int(words[1]), int(words[2])
            if data[pos : pos + 7] == b"OFFSETS":
                # VTK 5.1's layout; OpenFOAM v2606 writes the classic one
                raise ValueError("%s: VTK 5.1 cell layout is not read" % path)
            flat = read_numbers(size, "i")
            cells = []
            k = 0
            for _ in range(n):
                m = int(flat[k])
                cells.append([int(v) for v in flat[k + 1 : k + 1 + m]])
                k += 1 + m
            if key == "POLYGONS":
                polygons = cells
            elif key == "LINES":
                lines_ = cells
            continue
        if key == "POINT_DATA":
            section = "point"
            continue
        if key == "CELL_DATA":
            section = "cell"
            continue
        if key in ("SCALARS", "VECTORS", "NORMALS"):
            name = words[1]
            typ = words[2] if len(words) > 2 else "float"
            ncomp = 3 if key != "SCALARS" else (int(words[3]) if len(words) > 3 else 1)
            n = len(points) // 3 if section == "point" else 0
            if key == "SCALARS":
                look = next_line()  # LOOKUP_TABLE default
                del look
            vals = read_numbers(ncomp * n, kind_of(typ))
            if section == "point":
                point_data[name] = (ncomp, vals)
            continue
        if key == "METADATA":
            # skip to the blank line that ends it
            while pos < len(data) and line():
                pass
            continue
        raise ValueError("%s: unexpected VTK section %r" % (path, header[:40]))
    return VtkPolyData(points, polygons, lines_, point_data)


# --- building results --------------------------------------------------------


def downsample(n: int, limit: int = HISTORY_POINTS) -> List[int]:
    """Indices of at most ``limit`` evenly strided rows, the last kept."""
    if n <= limit:
        return list(range(n))
    stride = int(math.ceil(n / float(limit - 1)))
    idx = list(range(0, n - 1, stride))
    idx.append(n - 1)
    return idx[:limit] if idx[-1] == n - 1 else idx


def mean(values: Sequence[float]) -> float:
    return sum(values) / len(values) if values else 0.0


def _latest_dir(root: str) -> Optional[str]:
    if not os.path.isdir(root):
        return None
    times = []
    for name in os.listdir(root):
        try:
            times.append((float(name), name))
        except ValueError:
            pass
    if not times:
        return None
    return os.path.join(root, max(times)[1])


def _dat_files(case_dir: str, fo: str, name: str) -> List[str]:
    """A function object's table, in every start-time directory (a solver
    restarted writes a second one), oldest first."""
    root = os.path.join(case_dir, "postProcessing", fo)
    if not os.path.isdir(root):
        return []
    out = []
    for t in sorted(os.listdir(root), key=lambda s: float(s) if _isfloat(s) else -1):
        p = os.path.join(root, t, name)
        if os.path.isfile(p):
            out.append(p)
    return out


def _isfloat(s: str) -> bool:
    try:
        float(s)
        return True
    except ValueError:
        return False


def read_table(case_dir: str, fo: str, name: str) -> Tuple[List[str], List[List[str]]]:
    names: List[str] = []
    rows: List[List[str]] = []
    for p in _dat_files(case_dir, fo, name):
        n, r = read_dat(p)
        names = names or n
        rows.extend(r)
    return names, rows


def coefficient_history(case_dir: str) -> Dict[str, List[float]]:
    """{iteration, Cd, Cl, Cs} per iteration, Cs in OUR sign (drag x up,
    which is OpenFOAM's -Y side direction in the canonical frame)."""
    names, rows = read_table(case_dir, "coefficients", "coefficient.dat")
    out: Dict[str, List[float]] = {"iteration": [], "Cd": [], "Cl": [], "Cs": []}
    if not rows:
        return out
    ic, il, is_ = names.index("Cd"), names.index("Cl"), names.index("Cs")
    for r in rows:
        out["iteration"].append(int(float(r[0])))
        out["Cd"].append(float(r[ic]))
        out["Cl"].append(float(r[il]))
        out["Cs"].append(-float(r[is_]))
    return out


def residual_history(case_dir: str) -> Dict[str, List[float]]:
    names, rows = read_table(case_dir, "residuals", "solverInfo.dat")
    out: Dict[str, List[float]] = {"iteration": []}
    for k in RESIDUALS:
        out[k] = []
    if not rows:
        return out
    cols = {}
    for k in RESIDUALS:
        col = k + "_initial"
        cols[k] = names.index(col) if col in names else -1
    for r in rows:
        out["iteration"].append(int(float(r[0])))
        for k in RESIDUALS:
            c = cols[k]
            out[k].append(float(r[c]) if 0 <= c < len(r) else 0.0)
    return out


def body_forces(case_dir: str, region: str, window: int) -> Optional[Tuple[float, float, float]]:
    """(drag, lift, side) of one body in N, the mean over the last
    ``window`` iterations, from its canonical-frame force vector."""
    names, rows = read_table(case_dir, "force_" + region, "force.dat")
    if not rows:
        return None
    rows = rows[-window:] if window > 0 else rows
    ix = names.index("total_x") if "total_x" in names else 1
    fx = mean([float(r[ix]) for r in rows])
    fy = mean([float(r[ix + 1]) for r in rows])
    fz = mean([float(r[ix + 2]) for r in rows])
    return fx, fz, -fy


def thin(values: Sequence[float], idx: List[int]) -> List[float]:
    return [values[i] for i in idx]


def _speed(u: Tuple[int, array]) -> array:
    ncomp, vals = u
    out = array("f", bytes(4 * (len(vals) // ncomp)))
    if ncomp == 1:
        for i, v in enumerate(vals):
            out[i] = abs(v)
        return out
    for i in range(len(out)):
        x, y, z = vals[3 * i], vals[3 * i + 1], vals[3 * i + 2]
        out[i] = math.sqrt(x * x + y * y + z * z)
    return out


def _triangulate(polygons: List[List[int]]) -> array:
    tris = array("I")
    for poly in polygons:
        for k in range(1, len(poly) - 1):
            tris.extend((poly[0], poly[k], poly[k + 1]))
    return tris


def read_slices(case_dir: str, frame: Frame, slice_y: Optional[Sequence[float]] = None) -> List[Slice]:
    """The velocity slices of the final write, in the part's frame, ordered
    by offset along the lateral axis (left to right looking downstream)."""
    d = _latest_dir(os.path.join(case_dir, "postProcessing", "slices"))
    out: List[Slice] = []
    if d is None:
        return out
    names = [n for n in os.listdir(d) if n.startswith("slice") and n.endswith(".vtk")]
    names.sort(key=lambda n: int(n[5:-4]))
    lateral = frame.side_axis
    for n in names:
        vtk = read_vtk(os.path.join(d, n))
        pos = frame.points_to_part(vtk.points, 1000.0)
        tris = _triangulate(vtk.polygons)
        u = vtk.point_data.get("U")
        speed = _speed(u) if u else array("f", bytes(4 * (len(pos) // 3)))
        k = int(n[5:-4])
        if slice_y is not None and k < len(slice_y):
            # the plane as it was asked for (its points carry float32 noise)
            offset = -slice_y[k] * 1000.0  # lateral is canonical -Y
        elif len(pos) >= 3:
            ys = sorted(pos[i] * lateral[0] + pos[i + 1] * lateral[1] + pos[i + 2] * lateral[2] for i in range(0, len(pos), 3))
            offset = round(ys[len(ys) // 2], 2)
        else:
            offset = 0.0
        out.append(Slice(offset=float(round(offset, 6)) + 0.0, positions=pos, triangles=tris, speed=speed))
    out.sort(key=lambda s: s.offset)
    return out


def read_streamlines(case_dir: str, frame: Frame) -> List[Streamline]:
    root = os.path.join(case_dir, "postProcessing", "sets", "streamLines")
    d = _latest_dir(root)
    out: List[Streamline] = []
    if d is None:
        return out
    files = [n for n in os.listdir(d) if n.endswith(".vtk")]
    if not files:
        return out
    vtk = read_vtk(os.path.join(d, sorted(files)[0]))
    pos = frame.points_to_part(vtk.points, 1000.0)
    u = vtk.point_data.get("U")
    speed = _speed(u) if u else array("f", bytes(4 * (len(pos) // 3)))
    for line in vtk.lines:
        if len(line) < 2:
            continue
        p = array("f")
        s = array("f")
        for i in line:
            p.extend(pos[3 * i : 3 * i + 3])
            s.append(speed[i])
        out.append(Streamline(positions=p, speed=s))
    return out


def read_surface(case_dir: str, frame: Frame, speed: float) -> Surface:
    d = _latest_dir(os.path.join(case_dir, "postProcessing", "partPressure"))
    if d is None:
        return Surface()
    path = os.path.join(d, "p_part.raw")
    if not os.path.isfile(path):
        return Surface()
    xyz, p = read_raw_surface(path)
    q = 0.5 * speed * speed
    cp = array("f", [v / q for v in p])
    return Surface(positions=frame.points_to_part(xyz, 1000.0), cp=cp)


def tunnel_box(lo: Sequence[float], hi: Sequence[float], frame: Frame) -> Dict[str, list]:
    corners = frame.points_to_part(list(lo) + list(hi), 1000.0)
    a, b = corners[0:3], corners[3:6]
    return {
        "min": [float(min(a[i], b[i])) for i in range(3)],
        "max": [float(max(a[i], b[i])) for i in range(3)],
    }


def collect(
    case_dir: str,
    setup,
    frame: Frame,
    bodies: List[Tuple[int, str]],
    window: int,
    converged: bool,
    cells: int,
    elapsed: float,
    tunnel: Tuple[Sequence[float], Sequence[float]],
    engine: Optional[dict] = None,
    slice_y: Optional[Sequence[float]] = None,
    grids: Optional[Sequence] = None,
) -> Results:
    """Read a finished case into ``Results``. ``bodies`` lists (index,
    label) of the bodies written; ``window`` is how many final iterations
    the coefficients are averaged over; ``slice_y`` the slice planes'
    canonical y, in the order they were written; ``grids`` the lattices
    the flow was sampled on (``case.Grid``)."""
    hist = coefficient_history(case_dir)
    n = len(hist["Cd"])
    w = min(window, n) if window > 0 else n
    coeffs = {k: (mean(hist[k][-w:]) if n else 0.0) for k in COEFFICIENTS}
    q = 0.5 * setup.density * setup.speed ** 2
    forces = {
        "drag": coeffs["Cd"] * q * setup.ref_area,
        "lift": coeffs["Cl"] * q * setup.ref_area,
        "side": coeffs["Cs"] * q * setup.ref_area,
    }
    idx = downsample(n)
    history = {k: thin(hist[k], idx) for k in ("iteration",) + COEFFICIENTS}
    res = residual_history(case_dir)
    ridx = downsample(len(res["iteration"]))
    residuals = {k: thin(res[k], ridx) for k in ("iteration",) + RESIDUALS}
    by_body = []
    from .geometry import region_name

    for index, label in bodies:
        f = body_forces(case_dir, region_name(index), w)
        if f is None:
            continue
        by_body.append({"body": label, "drag": f[0], "lift": f[1], "side": f[2]})
    return Results(
        setup=setup.to_json(),
        coefficients=coeffs,
        forces=forces,
        reynolds=setup.reynolds,
        cells=cells,
        iterations=hist["iteration"][-1] if n else 0,
        converged=converged,
        elapsed=elapsed,
        window=w,
        history=history,
        residuals=residuals,
        by_body=by_body,
        tunnel=tunnel_box(tunnel[0], tunnel[1], frame),
        flow_axis=[float(v) for v in frame.drag_axis],
        lateral_axis=[float(v) for v in frame.side_axis],
        surface=read_surface(case_dir, frame, setup.speed),
        slices=read_slices(case_dir, frame, slice_y),
        streamlines=read_streamlines(case_dir, frame),
        engine=engine or {},
        flow=read_field(case_dir, setup.direction, setup.speed, grids) if grids else None,
    )


# --- mapping onto a tessellation ---------------------------------------------


def map_to_vertices(surface: Surface, mesh: PartMesh) -> array:
    """Cp at each vertex of ``mesh`` (part frame, mm): the value of the
    nearest sample.

    The samples go into a uniform grid whose cell is about the samples'
    spacing. Each vertex looks in the block of cells round its own (its
    cell clamped into the grid when it lies outside it), radius 1 first,
    wider only when the nearest found is farther than the block's radius:
    any sample outside a block of radius r is at least r cells away along
    some axis, so the answer is the exact nearest. Candidates are cached
    per cell, and vertices come in surface order, so neighbours share
    them. ~2 s for 200k vertices.
    """
    nv = len(mesh.positions) // 3
    out = array("f", bytes(4 * nv))
    ns = surface.count
    if ns == 0 or nv == 0:
        return out
    sp = surface.positions
    sx, sy, sz = list(sp[0::3]), list(sp[1::3]), list(sp[2::3])
    lo = [min(sx), min(sy), min(sz)]
    hi = [max(sx), max(sy), max(sz)]
    ext = [max(hi[i] - lo[i], 1e-9) for i in range(3)]
    area = 2.0 * (ext[0] * ext[1] + ext[1] * ext[2] + ext[0] * ext[2])
    cell = max(math.sqrt(area / ns), max(ext) / 512.0, 1e-9)
    inv = 1.0 / cell
    dims = [int(ext[i] * inv) + 1 for i in range(3)]
    nx, ny, nz = dims
    grid: Dict[Tuple[int, int, int], List[int]] = {}
    for i in range(ns):
        key = (
            min(int((sx[i] - lo[0]) * inv), nx - 1),
            min(int((sy[i] - lo[1]) * inv), ny - 1),
            min(int((sz[i] - lo[2]) * inv), nz - 1),
        )
        b = grid.get(key)
        if b is None:
            grid[key] = [i]
        else:
            b.append(i)
    cp = surface.cp
    mp = mesh.positions
    cache: Dict[Tuple[int, int, int, int], List[int]] = {}
    maxr = max(dims)

    def candidates(kx, ky, kz, r):
        ck = (kx, ky, kz, r)
        c = cache.get(ck)
        if c is not None:
            return c
        c = []
        get = grid.get
        for ix in range(max(kx - r, 0), min(kx + r, nx - 1) + 1):
            for iy in range(max(ky - r, 0), min(ky + r, ny - 1) + 1):
                for iz in range(max(kz - r, 0), min(kz + r, nz - 1) + 1):
                    b = get((ix, iy, iz))
                    if b:
                        c.extend(b)
        cache[ck] = c
        return c

    floor = math.floor
    for v in range(nv):
        x, y, z = mp[3 * v], mp[3 * v + 1], mp[3 * v + 2]
        kx = min(max(int(floor((x - lo[0]) * inv)), 0), nx - 1)
        ky = min(max(int(floor((y - lo[1]) * inv)), 0), ny - 1)
        kz = min(max(int(floor((z - lo[2]) * inv)), 0), nz - 1)
        r = 1
        while True:
            c = candidates(kx, ky, kz, r)
            if c:
                best = min(c, key=lambda s: (sx[s] - x) ** 2 + (sy[s] - y) ** 2 + (sz[s] - z) ** 2)
                d2 = (sx[best] - x) ** 2 + (sy[best] - y) ** 2 + (sz[best] - z) ** 2
                if d2 <= (r * cell) ** 2 or r >= maxr:
                    break
                r = min(max(r + 1, int(math.ceil(math.sqrt(d2) * inv))), maxr)
            else:
                r = min(r * 2, maxr)
        out[v] = cp[best]
    return out
