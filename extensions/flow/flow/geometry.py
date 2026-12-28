"""The part as the app hands it over, and the frames it is studied in.

Responsibilities:

- ``PartMesh``: the part's tessellation, in the PART's frame, millimetres,
  Z up, each triangle tagged with the body it belongs to.
- ``Frame``: the rotation, by a multiple of 90 degrees about Z, from the
  part's frame to the case's canonical frame (air along +X, Z up), and
  back. The case is always built in the canonical frame so that one set of
  dictionaries (inlet at -X, outlet at +X, drag along +X) serves every
  direction; every output is rotated back exactly (the matrices are made of
  0 and +-1, so the rotation itself loses nothing).
- ``frontal_area`` and ``length_along``: the default reference values.
- ``write_obj``: the part as an OBJ file in metres, one group per body, so
  that each body becomes its own surface region (forces by body).

Pure Python, no numpy: everything here has to run in /usr/bin/python3.
"""

from __future__ import annotations

import math
from array import array
from dataclasses import dataclass, field
from typing import List, Sequence, Tuple

import wire

DIRECTIONS = ("+x", "-x", "+y", "-y")

# Part frame -> canonical frame, as (a, b, c, d) with
#   X = a*x + b*y,  Y = c*x + d*y,  Z = z.
# The canonical frame has the air moving along +X.
_ROTATIONS = {
    "+x": (1, 0, 0, 1),
    "-x": (-1, 0, 0, -1),
    "+y": (0, 1, -1, 0),
    "-y": (0, -1, 1, 0),
}


def check_direction(direction: str) -> str:
    if direction not in _ROTATIONS:
        raise ValueError(
            "direction must be one of %s, not %r" % (", ".join(DIRECTIONS), direction)
        )
    return direction


@dataclass
class PartMesh:
    """The part as the app tessellates it.

    ``positions`` are flat ``[x0, y0, z0, x1, ...]`` in the PART's frame, in
    millimetres, Z up; ``triangles`` flat vertex indices; ``body_of_triangle``
    one index into ``bodies`` per triangle; ``bodies`` the bodies' labels.
    Lists or ``array`` objects both do.
    """

    positions: Sequence[float]
    triangles: Sequence[int]
    body_of_triangle: Sequence[int] = field(default_factory=list)
    bodies: List[str] = field(default_factory=list)

    @property
    def vertex_count(self) -> int:
        return len(self.positions) // 3

    @property
    def triangle_count(self) -> int:
        return len(self.triangles) // 3

    def body_index(self, triangle: int) -> int:
        if not self.body_of_triangle:
            return 0
        return int(self.body_of_triangle[triangle])

    def check(self) -> None:
        """Raise ValueError when the arrays do not fit together: a bad mesh
        is the caller's bug, better said here than as a meshing failure."""
        if len(self.positions) % 3 or len(self.triangles) % 3:
            raise ValueError("positions and triangles must be flat triples")
        n = self.vertex_count
        if self.triangles and (min(self.triangles) < 0 or max(self.triangles) >= n):
            raise ValueError("a triangle refers to a vertex that does not exist")
        if self.body_of_triangle:
            if len(self.body_of_triangle) != self.triangle_count:
                raise ValueError("body_of_triangle needs one entry per triangle")
            nb = max(len(self.bodies), 1)
            if min(self.body_of_triangle) < 0 or max(self.body_of_triangle) >= nb:
                raise ValueError("body_of_triangle refers to a body that does not exist")

    def bounds(self) -> Tuple[List[float], List[float]]:
        """(min, max) corners of the axis-aligned box, part frame, mm."""
        p = self.positions
        if not p:
            raise ValueError("the part has no vertices")
        lo = [min(p[i::3]) for i in range(3)]
        hi = [max(p[i::3]) for i in range(3)]
        return [float(v) for v in lo], [float(v) for v in hi]


class Frame:
    """The rotation between the part's frame and the canonical frame.

    The canonical frame has the free stream along +X and Z up; the case is
    written in it, in metres. ``direction`` names the axis of the PART's
    frame the air moves along. Drag is along the flow, lift along +Z, side
    along drag x up (to the right looking downstream).
    """

    def __init__(self, direction: str):
        self.direction = check_direction(direction)
        self._m = _ROTATIONS[direction]

    def vector_to_canonical(self, v: Sequence[float]) -> Tuple[float, float, float]:
        a, b, c, d = self._m
        return (a * v[0] + b * v[1], c * v[0] + d * v[1], v[2])

    def vector_to_part(self, v: Sequence[float]) -> Tuple[float, float, float]:
        # The inverse of a rotation is its transpose.
        a, b, c, d = self._m
        return (a * v[0] + c * v[1], b * v[0] + d * v[1], v[2])

    def points_to_canonical(self, flat: Sequence[float], scale: float = 1.0) -> array:
        """Flat part-frame points to flat canonical ones, times ``scale``."""
        a, b, c, d = self._m
        out = array("d", bytes(8 * len(flat)))
        xs, ys, zs = flat[0::3], flat[1::3], flat[2::3]
        out[0::3] = array("d", [(a * x + b * y) * scale for x, y in zip(xs, ys)])
        out[1::3] = array("d", [(c * x + d * y) * scale for x, y in zip(xs, ys)])
        out[2::3] = array("d", [z * scale for z in zs])
        return out

    def points_to_part(self, flat: Sequence[float], scale: float = 1.0) -> array:
        """Flat canonical points to flat part-frame float32 ones, times
        ``scale`` (1000 takes the case's metres to the part's millimetres)."""
        a, b, c, d = self._m
        n = len(flat)
        out = array("f", bytes(4 * n))
        xs, ys, zs = flat[0::3], flat[1::3], flat[2::3]
        out[0::3] = array("f", [(a * x + c * y) * scale for x, y in zip(xs, ys)])
        out[1::3] = array("f", [(b * x + d * y) * scale for x, y in zip(xs, ys)])
        out[2::3] = array("f", [z * scale for z in zs])
        return out

    @property
    def drag_axis(self) -> Tuple[float, float, float]:
        """The flow direction in the part's frame."""
        return self.vector_to_part((1.0, 0.0, 0.0))

    @property
    def side_axis(self) -> Tuple[float, float, float]:
        """drag x up in the part's frame: canonical -Y."""
        return self.vector_to_part((0.0, -1.0, 0.0))

    @property
    def lift_axis(self) -> Tuple[float, float, float]:
        return (0.0, 0.0, 1.0)


def _axis(direction: str) -> int:
    return 0 if check_direction(direction)[1] == "x" else 1


def length_along(mesh: PartMesh, direction: str) -> float:
    """The part's extent along the flow, mm: the default reference length."""
    i = _axis(direction)
    p = mesh.positions[i::3]
    if not p:
        return 0.0
    return float(max(p) - min(p))


def frontal_area(mesh: PartMesh, direction: str, resolution: int = 1024) -> float:
    """The area the part shows the oncoming air, mm2: the union of its
    triangles projected on a plane normal to the flow (not their sum, which
    would count the front and the back and every overlap).

    The projection is rasterised on a grid with ``resolution`` cells along
    the longer side of the projected box; a cell counts when its centre is
    inside a projected triangle. A boundary is off by at most half a cell on
    each side, so the error is below 2/resolution of the area for a convex
    shape filling its box (0.2% at the default 1024) and in practice much
    less, since the errors on opposite sides cancel; the tests check a cube
    (exact) and a sphere (pi r^2 within the tessellation's own error).
    Triangles seen edge-on add nothing and are skipped. About 1 s for 200k
    triangles in CPython.
    """
    j = _axis(direction)
    iu, iv = (1 - j), 2  # the lateral axis (y for x flow, x for y flow), and z
    pos = mesh.positions
    tris = mesh.triangles
    if not tris:
        return 0.0
    us = list(pos[iu::3])
    vs = list(pos[iv::3])
    umin, umax = min(us), max(us)
    vmin, vmax = min(vs), max(vs)
    span = max(umax - umin, vmax - vmin)
    if span <= 0.0:
        return 0.0
    h = span / float(resolution)
    nu = int(math.ceil((umax - umin) / h)) + 1
    nv = int(math.ceil((vmax - vmin) / h)) + 1
    grid = rasterise(us, vs, tris, umin, vmin, h, nu, nv)
    return grid.count(1) * h * h


def rasterise(
    us: Sequence[float],
    vs: Sequence[float],
    tris: Sequence[int],
    umin: float,
    vmin: float,
    h: float,
    nu: int,
    nv: int,
) -> bytearray:
    """Triangles (corner coordinates ``us``, ``vs``) on a grid of ``nu`` by
    ``nv`` cells of side ``h`` from (umin, vmin): a cell is 1 when its
    centre is inside a triangle. Rows run along v."""
    grid = bytearray(nu * nv)
    ones = memoryview(b"\x01" * nu)
    # Pixel coordinates in which cell k's centre sits at k.
    pu = [(u - umin) / h - 0.5 for u in us]
    pv = [(v - vmin) / h - 0.5 for v in vs]
    ceil, floor = math.ceil, math.floor
    for t in range(0, len(tris), 3):
        a, b, c = tris[t], tris[t + 1], tris[t + 2]
        ax, ay, bx, by, cx, cy = pu[a], pv[a], pu[b], pv[b], pu[c], pv[c]
        if abs((bx - ax) * (cy - ay) - (cx - ax) * (by - ay)) < 1e-12:
            continue
        # sort by v
        if ay > by:
            ax, ay, bx, by = bx, by, ax, ay
        if by > cy:
            bx, by, cx, cy = cx, cy, bx, by
            if ay > by:
                ax, ay, bx, by = bx, by, ax, ay
        r0 = max(int(ceil(ay)), 0)
        r1 = min(int(floor(cy)), nv - 1)
        if r1 < r0:
            continue
        long_dx = (cx - ax) / (cy - ay)
        for r in range(r0, r1 + 1):
            xl = ax + (r - ay) * long_dx
            if r < by:
                xr = ax + (r - ay) * (bx - ax) / (by - ay)
            elif cy > by:
                xr = bx + (r - by) * (cx - bx) / (cy - by)
            else:
                xr = bx
            if xl > xr:
                xl, xr = xr, xl
            c0 = max(int(ceil(xl)), 0)
            c1 = min(int(floor(xr)), nu - 1)
            if c1 >= c0:
                base = r * nu
                grid[base + c0 : base + c1 + 1] = ones[: c1 - c0 + 1]
    return grid


def region_name(body: int) -> str:
    """The surface region (and so the boundary) name of body ``body``:
    OpenFOAM names must be plain words, so the labels stay in Python."""
    return "body%d" % body


def write_obj(mesh: PartMesh, path: str, frame: Frame, scale: float = 0.001) -> List[int]:
    """Write the part to ``path`` as OBJ, in the canonical frame, times
    ``scale`` (mm to m), one group per body that has triangles. Returns the
    indices of the bodies written, in order.

    Vertices at the same place in the same body are welded into one: a CAD
    tessellation repeats each edge's points in the faces on both sides,
    and OpenFOAM takes every unshared edge for a sharp edge (and refines
    and snaps to it). Bodies are not welded to each other, so two bodies
    touching do not make edges with four faces. "The same place" is within
    a millionth of the part's size (float32 noise is ten times less).
    Unused vertices are not written (OpenFOAM keeps them in the surface).
    """
    tris = mesh.triangles
    nt = len(tris) // 3
    by_body = {}
    for t in range(nt):
        by_body.setdefault(mesh.body_index(t), []).append(t)
    canon = frame.points_to_canonical(mesh.positions, scale)
    if len(canon):
        size = max(max(canon[i::3]) - min(canon[i::3]) for i in range(3))
    else:
        size = 0.0
    inv = 1.0 / max(size * 1e-6, 1e-12)
    lines = ["# %s flow study: the part, canonical frame, metres\n" % wire.APP]
    faces = []
    welded = {}
    count = 0
    written = []
    for body in sorted(by_body):
        written.append(body)
        faces.append("g %s\n" % region_name(body))
        ids = {}
        for t in by_body[body]:
            f = []
            for k in range(3):
                v = tris[3 * t + k]
                n = ids.get(v)
                if n is None:
                    x, y, z = canon[3 * v], canon[3 * v + 1], canon[3 * v + 2]
                    key = (body, int(round(x * inv)), int(round(y * inv)), int(round(z * inv)))
                    n = welded.get(key)
                    if n is None:
                        count += 1
                        n = welded[key] = count  # OBJ is 1-based
                        lines.append("v %.9g %.9g %.9g\n" % (x, y, z))
                    ids[v] = n
                f.append(n)
            if f[0] != f[1] and f[1] != f[2] and f[0] != f[2]:
                faces.append("f %d %d %d\n" % (f[0], f[1], f[2]))
    with open(path, "w") as out:
        out.writelines(lines)
        out.writelines(faces)
    return written


def canonical_bounds(mesh: PartMesh, frame: Frame, scale: float = 0.001):
    """(min, max) of the part in the canonical frame, times ``scale``."""
    canon = frame.points_to_canonical(mesh.positions, scale)
    lo = [min(canon[i::3]) for i in range(3)]
    hi = [max(canon[i::3]) for i in range(3)]
    return lo, hi


def box_mesh(lo: Sequence[float], hi: Sequence[float], body: str = "Boss-Extrude1") -> PartMesh:
    """An axis-aligned box as 12 outward-facing triangles: the cube of the
    mock kernel, and the validation case."""
    x0, y0, z0 = lo
    x1, y1, z1 = hi
    positions = [
        x0, y0, z0, x1, y0, z0, x1, y1, z0, x0, y1, z0,
        x0, y0, z1, x1, y0, z1, x1, y1, z1, x0, y1, z1,
    ]
    triangles = [
        0, 2, 1, 0, 3, 2,  # bottom (-z)
        4, 5, 6, 4, 6, 7,  # top (+z)
        0, 1, 5, 0, 5, 4,  # front (-y)
        2, 3, 7, 2, 7, 6,  # back (+y)
        1, 2, 6, 1, 6, 5,  # right (+x)
        3, 0, 4, 3, 4, 7,  # left (-x)
    ]
    return PartMesh(
        positions=array("f", positions),
        triangles=array("I", triangles),
        body_of_triangle=[0] * 12,
        bodies=[body],
    )
