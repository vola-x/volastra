"""Where streamlines start: seeds near the part, or on a rake.

Responsibilities, all in the PART's frame, millimetres:

- ``near_part``: points just off the part's surface, spread evenly over
  its area inside a box, each a little way out into the air. A
  streamline traced both ways through such a point comes from upstream,
  passes the part where the air is turned, and goes on into the wake:
  every line shows something. (The first cut seeded a lattice upstream
  over the part's outline: on a thin part most of those lines pass a
  hand's width away and stay straight.)
- ``on_rake``: points evenly along a segment (a smoke rake in a wind
  tunnel, a seed line): a sheet of lines at one height or
  one side position.
- ``default_box`` and ``default_rake``: where they start before the user
  moves them; ``region``: where lines are drawn, round the part and its
  wake.

Deterministic (no randomness): the same part and box give the same seeds,
so a recorded run replays to the same picture.
"""

from __future__ import annotations

import math
from array import array
from bisect import bisect_left
from typing import Callable, List, Optional, Sequence, Tuple

from .geometry import PartMesh

Point = Tuple[float, float, float]


def _halton(i: int, base: int) -> float:
    f, r = 1.0, 0.0
    while i > 0:
        f /= base
        r += f * (i % base)
        i //= base
    return r


def bounds(mesh: PartMesh) -> Tuple[List[float], List[float]]:
    lo, hi = mesh.bounds()
    return list(lo), list(hi)


def default_box(mesh: PartMesh) -> Tuple[List[float], List[float]]:
    """The part's box, a twentieth of its size bigger all round: every
    face of the part is in it."""
    lo, hi = bounds(mesh)
    pad = 0.05 * max(hi[i] - lo[i] for i in range(3))
    return [lo[i] - pad for i in range(3)], [hi[i] + pad for i in range(3)]


def default_rake(mesh: PartMesh, flow: Sequence[float]) -> Tuple[List[float], List[float]]:
    """Across the flow at the part's middle height, as wide as the part
    and a tenth more each side, a fifth of its length upstream of its
    front: a horizontal seed line."""
    lo, hi = bounds(mesh)
    axis = 0 if abs(flow[0]) > 0.5 else 1
    side = 1 - axis
    sign = 1.0 if flow[axis] > 0 else -1.0
    length = hi[axis] - lo[axis]
    front = lo[axis] if sign > 0 else hi[axis]
    width = hi[side] - lo[side]
    a = [0.0, 0.0, 0.5 * (lo[2] + hi[2])]
    b = list(a)
    a[axis] = b[axis] = front - sign * 0.2 * max(length, 1e-6)
    a[side] = lo[side] - 0.1 * width
    b[side] = hi[side] + 0.1 * width
    return a, b


def region(mesh: PartMesh, flow: Sequence[float]) -> Tuple[List[float], List[float]]:
    """Where streamlines are drawn: round the part, as far again as half
    its middle size M on every side, and downstream as far as its length
    or one and a half M (the wake). Past that a line only shows the free
    stream, straight, and hides what is near the part."""
    lo, hi = bounds(mesh)
    ext = [hi[i] - lo[i] for i in range(3)]
    m = sorted(ext)[1] or max(ext)
    axis = 0 if abs(flow[0]) > 0.5 else 1
    down = max(ext[axis], 1.5 * m)
    a = [lo[i] - 0.5 * m for i in range(3)]
    b = [hi[i] + 0.5 * m for i in range(3)]
    if flow[axis] > 0:
        b[axis] = hi[axis] + down
    else:
        a[axis] = lo[axis] - down
    return a, b


def on_rake(a: Sequence[float], b: Sequence[float], count: int) -> List[Point]:
    """``count`` points evenly along a to b, ends included."""
    n = max(1, int(count))
    if n == 1:
        return [tuple(0.5 * (a[i] + b[i]) for i in range(3))]  # type: ignore[misc]
    return [
        (a[0] + (b[0] - a[0]) * k / (n - 1), a[1] + (b[1] - a[1]) * k / (n - 1),
         a[2] + (b[2] - a[2]) * k / (n - 1))
        for k in range(n)
    ]


class Surface:
    """The part's triangles' centres and areas, measured once (a part of
    200k triangles takes a quarter of a second in CPython), so moving a
    seed box only filters them (about 40 ms)."""

    def __init__(self, mesh: PartMesh):
        self.mesh = mesh
        pos, tri = mesh.positions, mesh.triangles
        n = len(tri) // 3
        self.cx = array("d", bytes(8 * n))
        self.cy = array("d", bytes(8 * n))
        self.cz = array("d", bytes(8 * n))
        self.area = array("d", bytes(8 * n))
        sqrt = math.sqrt
        for t in range(n):
            a, b, c = 3 * tri[3 * t], 3 * tri[3 * t + 1], 3 * tri[3 * t + 2]
            ax, ay, az = pos[a], pos[a + 1], pos[a + 2]
            ux, uy, uz = pos[b] - ax, pos[b + 1] - ay, pos[b + 2] - az
            vx, vy, vz = pos[c] - ax, pos[c + 1] - ay, pos[c + 2] - az
            nx, ny, nz = uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx
            self.area[t] = 0.5 * sqrt(nx * nx + ny * ny + nz * nz)
            self.cx[t] = ax + (ux + vx) / 3.0
            self.cy[t] = ay + (uy + vy) / 3.0
            self.cz[t] = az + (uz + vz) / 3.0


def near_part(
    mesh,
    count: int,
    offset: Tuple[float, float],
    box: Optional[Tuple[Sequence[float], Sequence[float]]] = None,
    in_air: Optional[Callable[[Point], bool]] = None,
) -> List[Point]:
    """About ``count`` points off the part's surface (a ``PartMesh`` or its
    ``Surface``) inside ``box`` (lo, hi; None: everywhere), spread evenly
    by area: candidates drawn in proportion to the triangles' areas along a
    Halton sequence, kept when no kept one is nearer than the spacing the
    area and count give. Each goes out along its triangle's normal by a
    distance between ``offset[0]`` and ``offset[1]`` (mm, varied so the
    lines pass at several distances); ``in_air`` (when given) says whether
    a point is in the air, and a point that is not goes the other way (a
    mesh may be wound either way) or is dropped."""
    surface = mesh if isinstance(mesh, Surface) else Surface(mesh)
    mesh = surface.mesh
    pos, tri = mesh.positions, mesh.triangles
    if not len(surface.area) or count <= 0:
        return []
    cx, cy, cz, areas = surface.cx, surface.cy, surface.cz, surface.area
    if box is not None:
        (x0, y0, z0), (x1, y1, z1) = box
        ids = [t for t in range(len(areas))
               if x0 <= cx[t] <= x1 and y0 <= cy[t] <= y1 and z0 <= cz[t] <= z1 and areas[t] > 0.0]
    else:
        ids = [t for t in range(len(areas)) if areas[t] > 0.0]
    cum: List[float] = []
    total = 0.0
    for t in ids:
        total += areas[t]
        cum.append(total)
    if total <= 0.0:
        return []
    # the spacing that fits `count` discs in the area, a little under
    radius = 0.8 * math.sqrt(total / (math.pi * count))
    cells = {}
    out: List[Point] = []
    inv = 1.0 / radius
    lo_off, hi_off = offset
    for k in range(1, 12 * count + 1):
        if len(out) >= count:
            break
        u = _halton(k, 2) * total
        i = min(bisect_left(cum, u), len(ids) - 1)
        t = ids[i]
        a, b, c = 3 * tri[3 * t], 3 * tri[3 * t + 1], 3 * tri[3 * t + 2]
        r1, r2 = _halton(k, 3), _halton(k, 5)
        if r1 + r2 > 1.0:
            r1, r2 = 1.0 - r1, 1.0 - r2
        px = pos[a] + r1 * (pos[b] - pos[a]) + r2 * (pos[c] - pos[a])
        py = pos[a + 1] + r1 * (pos[b + 1] - pos[a + 1]) + r2 * (pos[c + 1] - pos[a + 1])
        pz = pos[a + 2] + r1 * (pos[b + 2] - pos[a + 2]) + r2 * (pos[c + 2] - pos[a + 2])
        key = (int(math.floor(px * inv)), int(math.floor(py * inv)), int(math.floor(pz * inv)))
        near = False
        for dx in (-1, 0, 1):
            for dy in (-1, 0, 1):
                for dz in (-1, 0, 1):
                    for q in cells.get((key[0] + dx, key[1] + dy, key[2] + dz), ()):
                        if (q[0] - px) ** 2 + (q[1] - py) ** 2 + (q[2] - pz) ** 2 < radius * radius:
                            near = True
                            break
                    if near:
                        break
                if near:
                    break
            if near:
                break
        if near:
            continue
        cells.setdefault(key, []).append((px, py, pz))
        ux, uy, uz = pos[b] - pos[a], pos[b + 1] - pos[a + 1], pos[b + 2] - pos[a + 2]
        vx, vy, vz = pos[c] - pos[a], pos[c + 1] - pos[a + 1], pos[c + 2] - pos[a + 2]
        nx, ny, nz = uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx
        m = math.sqrt(nx * nx + ny * ny + nz * nz)
        nx, ny, nz = nx / m, ny / m, nz / m
        d = lo_off + (hi_off - lo_off) * _halton(k, 7)
        p = (px + d * nx, py + d * ny, pz + d * nz)
        if in_air is not None and not in_air(p):
            p = (px - d * nx, py - d * ny, pz - d * nz)
            if not in_air(p):
                continue
        out.append(p)
    return out
