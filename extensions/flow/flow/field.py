"""The flow round the part, kept after a run, and streamlines traced in it.

Responsibilities:

- ``Field``: the velocity and the pressure coefficient sampled on two
  lattices round the part (``case.field_grids``: a fine one round the
  part and its near wake, a coarse one out to the wake), in the CANONICAL
  frame (air along +X, Z up), millimetres and m/s. Read from a finished
  case (``read_field``), kept compactly (``encode``, ``decode``), sampled
  anywhere by trilinear interpolation (``Field.sample``).
- ``trace``: streamlines from seed points, upstream and downstream of
  each, with the speed and the pressure coefficient along them, in the
  PART's frame.

Why keep the flow, and not only OpenFOAM's own streamlines: the user moves
the seeds after the run, and a streamline from new seeds must come in a
fraction of a second, on any computer that has the results, without
OpenFOAM (replays, a part opened elsewhere). OpenFOAM's post-processing
would need the case (hundreds of megabytes, removed after a run) and a few
seconds to load it each time. The lattices are about as fine as the mesh
round the part (``case.field_grids``), so tracing in them shows what the
solver found, as finely as it found it.

Samples that are not in the air (inside the part, past the tunnel) have
none: there the velocity counts as zero, the wall's, so a line slows as it
nears the part and stops where every corner round it is solid.

Kept as int16, scaled to the free stream (velocity / U * 2048, the
pressure coefficient * 2048: sixteen times the free stream at most, to
1/2048 of it, a hundredth of a metre a second at 20 m/s), planar per
quantity, LZMA-compressed: the 10 mm cube's 430k samples take 1.3 MB
(as float32 they would be 6.9 MB; zlib made 2.0 MB of the same int16s).

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import math
import os
import lzma
from array import array
from dataclasses import dataclass, field
from typing import List, Optional, Sequence, Tuple

from .geometry import Frame

SCALE = 2048.0
NONE = -32768  # no sample there (int16's least)
LIMIT = 32767


@dataclass
class Lattice:
    """Samples at ``origin + spacing * (i, j, k)``, canonical frame, mm.

    ``ux``, ``uy``, ``uz`` (m/s) and ``cp`` are 0 where ``w`` is 0 (no
    sample: inside the part or out of the air); ``w`` is 1 elsewhere.
    Point (i, j, k) is at index i + nx * (j + ny * k)."""

    origin: Tuple[float, float, float]
    spacing: float
    counts: Tuple[int, int, int]
    ux: array = field(default_factory=lambda: array("f"))
    uy: array = field(default_factory=lambda: array("f"))
    uz: array = field(default_factory=lambda: array("f"))
    cp: array = field(default_factory=lambda: array("f"))
    w: array = field(default_factory=lambda: array("f"))

    @property
    def size(self) -> int:
        return self.counts[0] * self.counts[1] * self.counts[2]

    @staticmethod
    def empty(origin: Sequence[float], spacing: float, counts: Sequence[int]) -> "Lattice":
        n = counts[0] * counts[1] * counts[2]
        z = bytes(4 * n)
        return Lattice(
            (float(origin[0]), float(origin[1]), float(origin[2])),
            float(spacing),
            (int(counts[0]), int(counts[1]), int(counts[2])),
            array("f", z), array("f", z), array("f", z), array("f", z), array("f", z),
        )

    def hi(self) -> Tuple[float, float, float]:
        s, o, c = self.spacing, self.origin, self.counts
        return (o[0] + s * (c[0] - 1), o[1] + s * (c[1] - 1), o[2] + s * (c[2] - 1))

    def coverage(self) -> float:
        """The share of points with a sample."""
        n = len(self.w)
        return sum(self.w) / n if n else 0.0


@dataclass
class Field:
    """The flow kept from a run: ``lattices`` finest first, canonical
    frame, mm; ``direction`` the part's axis the air moved along (the
    frame); ``speed`` the free stream, m/s."""

    direction: str
    speed: float
    lattices: List[Lattice] = field(default_factory=list)

    @property
    def frame(self) -> Frame:
        return Frame(self.direction)

    def sample(self, x: float, y: float, z: float):
        """(ux, uy, uz, cp, solid, spacing) at a canonical point (mm), or
        None outside every lattice. ``solid`` is the share of the
        interpolation's weight on points without a sample (1: inside the
        part); the velocity counts those as zero, the pressure leaves them
        out."""
        for lat in self.lattices:
            r = _sample(lat, x, y, z)
            if r is not None:
                return r
        return None

    def bounds(self) -> Tuple[List[float], List[float]]:
        """The box the lattices cover, canonical mm."""
        lo = [min(l.origin[i] for l in self.lattices) for i in range(3)]
        hi = [max(l.hi()[i] for l in self.lattices) for i in range(3)]
        return lo, hi


def _sample(lat: Lattice, x: float, y: float, z: float):
    inv = 1.0 / lat.spacing
    fx = (x - lat.origin[0]) * inv
    fy = (y - lat.origin[1]) * inv
    fz = (z - lat.origin[2]) * inv
    nx, ny, nz = lat.counts
    if fx < 0.0 or fy < 0.0 or fz < 0.0:
        return None
    i, j, k = int(fx), int(fy), int(fz)
    if i >= nx - 1 or j >= ny - 1 or k >= nz - 1:
        return None
    tx, ty, tz = fx - i, fy - j, fz - k
    sx = 1 - tx
    sy = 1 - ty
    sz = 1 - tz
    b = i + nx * (j + ny * k)
    c1 = b + 1
    c2 = b + nx
    c3 = c2 + 1
    plane = nx * ny
    c4 = b + plane
    c5 = c4 + 1
    c6 = c4 + nx
    c7 = c6 + 1
    w0 = sx * sy * sz
    w1 = tx * sy * sz
    w2 = sx * ty * sz
    w3 = tx * ty * sz
    w4 = sx * sy * tz
    w5 = tx * sy * tz
    w6 = sx * ty * tz
    w7 = tx * ty * tz
    ux, uy, uz, cp, wt = lat.ux, lat.uy, lat.uz, lat.cp, lat.w
    have = (w0 * wt[b] + w1 * wt[c1] + w2 * wt[c2] + w3 * wt[c3]
            + w4 * wt[c4] + w5 * wt[c5] + w6 * wt[c6] + w7 * wt[c7])
    if have <= 1e-6:
        return (0.0, 0.0, 0.0, 0.0, 1.0, lat.spacing)
    vx = (w0 * ux[b] + w1 * ux[c1] + w2 * ux[c2] + w3 * ux[c3]
          + w4 * ux[c4] + w5 * ux[c5] + w6 * ux[c6] + w7 * ux[c7])
    vy = (w0 * uy[b] + w1 * uy[c1] + w2 * uy[c2] + w3 * uy[c3]
          + w4 * uy[c4] + w5 * uy[c5] + w6 * uy[c6] + w7 * uy[c7])
    vz = (w0 * uz[b] + w1 * uz[c1] + w2 * uz[c2] + w3 * uz[c3]
          + w4 * uz[c4] + w5 * uz[c5] + w6 * uz[c6] + w7 * uz[c7])
    p = (w0 * cp[b] + w1 * cp[c1] + w2 * cp[c2] + w3 * cp[c3]
         + w4 * cp[c4] + w5 * cp[c5] + w6 * cp[c6] + w7 * cp[c7]) / have
    return (vx, vy, vz, p, 1.0 - have, lat.spacing)


# --- reading a case ------------------------------------------------------------


def read_field(case_dir: str, direction: str, speed: float, grids) -> Optional[Field]:
    """The field the case's ``field`` function object wrote at its last
    time, on ``grids`` (``case.Grid``, canonical metres), or None when it
    wrote none. Each sample's place on its lattice comes from its position
    (OpenFOAM writes them in no particular order when the run is parallel)."""
    from .results import _latest_dir, read_vtk  # results imports this module

    d = _latest_dir(os.path.join(case_dir, "postProcessing", "field"))
    if d is None:
        return None
    q = 0.5 * speed * speed
    out = Field(direction=direction, speed=float(speed))
    for g in grids:
        path = os.path.join(d, g.name + ".vtk")
        if not os.path.isfile(path):
            return None
        vtk = read_vtk(path)
        lat = Lattice.empty([v * 1000.0 for v in g.origin], g.spacing * 1000.0, g.counts)
        u = vtk.point_data.get("U")
        p = vtk.point_data.get("p")
        if u is None or p is None or u[0] != 3:
            return None
        pts, uv, pv = vtk.points, u[1], p[1]
        nx, ny, nz = lat.counts
        inv = 1.0 / g.spacing
        ox, oy, oz = g.origin
        for n in range(len(pts) // 3):
            i = int(round((pts[3 * n] - ox) * inv))
            j = int(round((pts[3 * n + 1] - oy) * inv))
            k = int(round((pts[3 * n + 2] - oz) * inv))
            if not (0 <= i < nx and 0 <= j < ny and 0 <= k < nz):
                continue
            m = i + nx * (j + ny * k)
            lat.ux[m] = uv[3 * n]
            lat.uy[m] = uv[3 * n + 1]
            lat.uz[m] = uv[3 * n + 2]
            lat.cp[m] = pv[n] / q
            lat.w[m] = 1.0
        out.lattices.append(lat)
    # finest first: a point inside both is read from the fine one
    out.lattices.sort(key=lambda l: l.spacing)
    return out


# --- keeping it ------------------------------------------------------------------


def _quantise(values: array, w: array, scale: float) -> array:
    out = array("h", bytes(2 * len(values)))
    for i, v in enumerate(values):
        if w[i] == 0.0:
            out[i] = NONE
        else:
            q = int(round(v * scale))
            out[i] = LIMIT if q > LIMIT else (-LIMIT if q < -LIMIT else q)
    return out


def encode(f: Field) -> Tuple[dict, bytes]:
    """(the JSON part, the compressed samples) of a field."""
    meta = {
        "direction": f.direction,
        "speed": f.speed,
        "scale": SCALE,
        "lattices": [
            {"origin": list(l.origin), "spacing": l.spacing, "counts": list(l.counts)}
            for l in f.lattices
        ],
    }
    k = SCALE / f.speed
    raw = array("h")
    for l in f.lattices:
        raw.extend(_quantise(l.ux, l.w, k))
        raw.extend(_quantise(l.uy, l.w, k))
        raw.extend(_quantise(l.uz, l.w, k))
        raw.extend(_quantise(l.cp, l.w, SCALE))
    data = raw
    if data.itemsize != 2:
        raise RuntimeError("int16 arrays are not 2 bytes here")
    import sys

    if sys.byteorder == "big":
        data = array("h", data)
        data.byteswap()
    return meta, lzma.compress(data.tobytes())


def decode(meta: dict, blob: bytes) -> Field:
    """The field ``encode`` kept."""
    import sys

    raw = array("h")
    raw.frombytes(lzma.decompress(blob))
    if sys.byteorder == "big":
        raw.byteswap()
    speed = float(meta["speed"])
    scale = float(meta.get("scale", SCALE))
    ku = speed / scale
    kp = 1.0 / scale
    out = Field(direction=str(meta["direction"]), speed=speed)
    at = 0
    for lm in meta["lattices"]:
        lat = Lattice.empty(lm["origin"], lm["spacing"], lm["counts"])
        n = lat.size
        planes = [raw[at + q * n : at + (q + 1) * n] for q in range(4)]
        at += 4 * n
        qx, qy, qz, qp = planes
        lat.w = array("f", [0.0 if v == NONE else 1.0 for v in qx])
        lat.ux = array("f", [0.0 if v == NONE else v * ku for v in qx])
        lat.uy = array("f", [0.0 if v == NONE else v * ku for v in qy])
        lat.uz = array("f", [0.0 if v == NONE else v * ku for v in qz])
        lat.cp = array("f", [0.0 if v == NONE else v * kp for v in qp])
        out.lattices.append(lat)
    return out


# --- streamlines ---------------------------------------------------------------------


@dataclass
class Line:
    """One streamline, part frame: ``positions`` flat xyz (mm), ``speed``
    (m/s) and ``cp`` at each point, from upstream to downstream."""

    positions: array = field(default_factory=lambda: array("f"))
    speed: array = field(default_factory=lambda: array("f"))
    cp: array = field(default_factory=lambda: array("f"))

    @property
    def count(self) -> int:
        return len(self.speed)


STEP = 0.6  # of the spacing of the lattice a step starts in
# A line ends where this share of the samples round it is in the part: it
# has met the part. Trilinear samples cut a corner by up to a spacing;
# ending at 0.6 keeps a line within half a spacing of the surface (the
# 100 mm cube: 1.4 mm into it at most, 2.7 mm when only a fully solid
# cell ended it), and shortens lines near the part by 5%.
SOLID_STOP = 0.6
SLOW = 0.01  # of the free stream: a line stops where the air does
MAX_STEPS = 700  # each way


def _half(f: Field, x: float, y: float, z: float, sign: float, step: float, max_steps: int,
          region=None):
    """Points from (x, y, z) along the flow (sign 1) or against it (-1),
    canonical mm, the start excluded: xs, ys, zs, speeds, cps. Second-order
    (midpoint) steps of ``step`` spacings along the line, whatever the
    speed, so a line crosses slow air as finely as fast. It ends where the
    air stops, at the part, past the lattices or out of ``region`` (lo,
    hi, canonical mm)."""
    if region is not None:
        (x0, y0, z0), (x1, y1, z1) = region
    else:
        x0 = y0 = z0 = -math.inf
        x1 = y1 = z1 = math.inf
    xs: List[float] = []
    ys: List[float] = []
    zs: List[float] = []
    sp: List[float] = []
    cps: List[float] = []
    slow = SLOW * f.speed
    sample = f.sample
    s = sample(x, y, z)
    sqrt = math.sqrt
    for _ in range(max_steps):
        if s is None or s[4] > SOLID_STOP:
            break
        ux, uy, uz, _cp, _solid, h = s
        m = sqrt(ux * ux + uy * uy + uz * uz)
        if m < slow:
            break
        d = sign * step * h / m
        mid = sample(x + 0.5 * d * ux, y + 0.5 * d * uy, z + 0.5 * d * uz)
        if mid is None or mid[4] > SOLID_STOP:
            break
        vx, vy, vz = mid[0], mid[1], mid[2]
        mm = sqrt(vx * vx + vy * vy + vz * vz)
        if mm < slow:
            break
        d = sign * step * h / mm
        x += d * vx
        y += d * vy
        z += d * vz
        if not (x0 <= x <= x1 and y0 <= y <= y1 and z0 <= z <= z1):
            break
        s = sample(x, y, z)
        if s is None or s[4] > SOLID_STOP:
            break
        xs.append(x)
        ys.append(y)
        zs.append(z)
        sp.append(sqrt(s[0] * s[0] + s[1] * s[1] + s[2] * s[2]))
        cps.append(s[3])
    return xs, ys, zs, sp, cps


def trace(
    f: Field,
    seeds: Sequence[Tuple[float, float, float]],
    step: float = STEP,
    max_steps: int = MAX_STEPS,
    min_points: int = 4,
    upstream: bool = True,
    region: Optional[Tuple[Sequence[float], Sequence[float]]] = None,
) -> List[Line]:
    """A streamline through each seed (PART frame, mm) that is in the air,
    traced downstream, and upstream too unless ``upstream`` is False (a
    smoke rake's lines start at the rake); seeds inside the part, outside
    the lattices or in still air give none. ``step``: in spacings of the
    lattice each step starts in. ``region`` (lo, hi; part frame, mm): the
    lines end where they leave it."""
    frame = f.frame
    flat: List[float] = []
    for p in seeds:
        flat.extend(p)
    canon = frame.points_to_canonical(flat, 1.0)
    box = None
    if region is not None:
        c = frame.points_to_canonical(list(region[0]) + list(region[1]), 1.0)
        box = ([min(c[i], c[i + 3]) for i in range(3)], [max(c[i], c[i + 3]) for i in range(3)])
    out: List[Line] = []
    for n in range(len(canon) // 3):
        x, y, z = canon[3 * n], canon[3 * n + 1], canon[3 * n + 2]
        s = f.sample(x, y, z)
        if s is None or s[4] > 0.5:
            continue
        if upstream:
            bx, by, bz, bs, bc = _half(f, x, y, z, -1.0, step, max_steps, box)
        else:
            bx, by, bz, bs, bc = [], [], [], [], []
        fx, fy, fz, fs, fc = _half(f, x, y, z, 1.0, step, max_steps, box)
        k = len(bx) + 1 + len(fx)
        if k < min_points:
            continue
        bx.reverse()
        by.reverse()
        bz.reverse()
        bs.reverse()
        bc.reverse()
        xs = bx + [x] + fx
        ys = by + [y] + fy
        zs = bz + [z] + fz
        pts = array("f", bytes(12 * k))
        pts[0::3] = array("f", xs)
        pts[1::3] = array("f", ys)
        pts[2::3] = array("f", zs)
        speed0 = math.sqrt(s[0] * s[0] + s[1] * s[1] + s[2] * s[2])
        out.append(
            Line(
                positions=frame.points_to_part(pts, 1.0),
                speed=array("f", bs + [speed0] + fs),
                cp=array("f", bc + [s[3]] + fc),
            )
        )
    return out
