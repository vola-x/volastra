"""Shared by the tests: import the package from ``extensions/flow``, make
meshes, find fixtures, and say whether OpenFOAM is here."""

from __future__ import annotations

import math
import os
import sys
from array import array

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)  # extensions/flow
FIXTURES = os.path.join(HERE, "fixtures")
RECORDINGS = os.path.join(ROOT, "recordings")

if ROOT not in sys.path:
    sys.path.insert(0, ROOT)

from flow.foam import Foam  # noqa: E402
from flow.geometry import PartMesh  # noqa: E402


def foam_or_none():
    return Foam.locate()


FOAM_PROGRAMS = (
    "snappyHexMesh",
    "simpleFoam",
    "potentialFoam",
    "blockMesh",
    "surfaceFeatureExtract",
    "decomposePar",
    "mpirun",
    "prterun",
    "prted",
)


def foam_processes():
    """OpenFOAM programs running now, {pid: command line}."""
    import subprocess

    out = subprocess.run(["/bin/ps", "-A", "-o", "pid=,command="], stdout=subprocess.PIPE).stdout.decode()
    found = {}
    for line in out.splitlines():
        pid, _, cmd = line.strip().partition(" ")
        words = cmd.split()
        if words and os.path.basename(words[0]) in FOAM_PROGRAMS:
            found[int(pid)] = cmd
    return found


def busy_reason():
    """Why a test that runs OpenFOAM should not start now, or None: one
    case at a time on a machine someone is working on."""
    running = foam_processes()
    if running:
        return "another OpenFOAM case is running (%s); one at a time" % ", ".join(
            sorted({os.path.basename(c.split()[0]) for c in running.values()})
        )
    return None


NO_FOAM_REASON = (
    "OpenFOAM is not installed (brew install gerlero/openfoam/openfoam), "
    "or CAD_OPENFOAM does not point to its launcher"
)


def sphere_mesh(radius: float, segments: int = 64, rings: int = 32, centre=(0.0, 0.0, 0.0)) -> PartMesh:
    """A UV sphere, outward-facing, one body."""
    cx, cy, cz = centre
    pos = [cx, cy, cz + radius]
    for i in range(1, rings):
        theta = math.pi * i / rings
        st, ct = math.sin(theta), math.cos(theta)
        for j in range(segments):
            phi = 2.0 * math.pi * j / segments
            pos.extend((cx + radius * st * math.cos(phi), cy + radius * st * math.sin(phi), cz + radius * ct))
    pos.extend((cx, cy, cz - radius))
    south = len(pos) // 3 - 1
    tris = []
    for j in range(segments):
        tris.extend((0, 1 + j, 1 + (j + 1) % segments))
    for i in range(rings - 2):
        a = 1 + i * segments
        b = a + segments
        for j in range(segments):
            j1 = (j + 1) % segments
            tris.extend((a + j, b + j, b + j1, a + j, b + j1, a + j1))
    last = 1 + (rings - 2) * segments
    for j in range(segments):
        tris.extend((south, last + (j + 1) % segments, last + j))
    n = len(tris) // 3
    return PartMesh(array("f", pos), array("I", tris), [0] * n, ["Sphere"])


def subdivided_box(lo, hi, n: int, body: str = "Boss-Extrude1") -> PartMesh:
    """A box whose faces are n x n grids of quads (2 n^2 triangles each):
    another tessellation of the same part, as the app might make it."""
    pos = []
    tris = []
    index = {}

    def vid(p):
        key = tuple(round(c, 9) for c in p)
        if key not in index:
            index[key] = len(pos) // 3
            pos.extend(key)
        return index[key]

    for axis in range(3):
        u, v = [a for a in range(3) if a != axis]
        for side in (0, 1):
            for i in range(n):
                for j in range(n):
                    corners = []
                    for di, dj in ((0, 0), (1, 0), (1, 1), (0, 1)):
                        p = [0.0, 0.0, 0.0]
                        p[axis] = hi[axis] if side else lo[axis]
                        p[u] = lo[u] + (hi[u] - lo[u]) * (i + di) / n
                        p[v] = lo[v] + (hi[v] - lo[v]) * (j + dj) / n
                        corners.append(vid(p))
                    a, b, c, d = corners
                    tris.extend((a, b, c, a, c, d))
    nt = len(tris) // 3
    return PartMesh(array("f", pos), array("I", tris), [0] * nt, [body])
