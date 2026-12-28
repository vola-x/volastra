"""Saving and loading results, compactly.

Responsibilities: ``save(results, dir)`` and ``load(dir)``. The small parts
(coefficients, forces, histories, the setup) go in ``results.json``; the
big arrays in little-endian binary files beside it, float32 for values and
positions, uint32 for triangle indices, with their counts in the JSON:

    results.json
    surface.positions.f32  surface.cp.f32
    slices.positions.f32   slices.triangles.u32   slices.speed.f32
    streamlines.positions.f32  streamlines.speed.f32
    field.bin   the flow round the part (``field.encode``: int16, LZMA)

A Coarse study of a cube is about 3 MB: 1.3 the flow, 1.2 the slices.
Format 1 had no flow but OpenFOAM's own
streamlines; it still loads.

``save_mesh`` and ``load_mesh`` keep the part a run ran on beside its
results, so its report draws on the part as it was
once the part has changed:

    part.json  part.positions.f32  part.triangles.u32  part.bodies.u32

A run before it kept none: ``load_mesh`` gives None.
"""

from __future__ import annotations

import json
import math
import os
import sys
from array import array
from typing import Dict, List, Optional

from . import field as flowfield
from .geometry import PartMesh
from .results import Results, Slice, Streamline, Surface

FORMAT = 2
READS = (1, 2)
MESH_FORMAT = 1
_BIG = sys.byteorder == "big"


def _write(path: str, data: array) -> None:
    if _BIG:
        data = array(data.typecode, data)
        data.byteswap()
    with open(path, "wb") as f:
        data.tofile(f)


def _read(path: str, typecode: str) -> array:
    out = array(typecode)
    with open(path, "rb") as f:
        out.frombytes(f.read())
    if _BIG:
        out.byteswap()
    return out


def _f32(values) -> array:
    return values if isinstance(values, array) and values.typecode == "f" else array("f", values)


def _u32(values) -> array:
    if isinstance(values, array) and values.typecode == "I" and values.itemsize == 4:
        return values
    out = array("I", values)
    if out.itemsize != 4:  # "I" is 4 bytes on every platform the app runs on
        out = array("L", values)
    return out


def finite(value):
    """``value`` with every NaN or infinity replaced by None: JSON has no
    such numbers (a residual can be NaN when a run diverges)."""
    if isinstance(value, float):
        return value if math.isfinite(value) else None
    if isinstance(value, dict):
        return {k: finite(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [finite(v) for v in value]
    return value


def save(results: Results, directory: str) -> None:
    """Write ``results`` into ``directory`` (created if need be)."""
    os.makedirs(directory, exist_ok=True)
    summary = results.summary()
    summary["format"] = FORMAT

    surf = results.surface
    _write(os.path.join(directory, "surface.positions.f32"), _f32(surf.positions))
    _write(os.path.join(directory, "surface.cp.f32"), _f32(surf.cp))
    summary["surface"] = {"count": surf.count}

    pos, tri, spd = array("f"), array("I"), array("f")
    slices: List[Dict] = []
    for s in results.slices:
        slices.append(
            {"offset": s.offset, "points": len(s.speed), "triangles": len(s.triangles) // 3}
        )
        pos.extend(_f32(s.positions))
        tri.extend(_u32(s.triangles))
        spd.extend(_f32(s.speed))
    _write(os.path.join(directory, "slices.positions.f32"), pos)
    _write(os.path.join(directory, "slices.triangles.u32"), tri)
    _write(os.path.join(directory, "slices.speed.f32"), spd)
    summary["slices"] = slices

    pos, spd = array("f"), array("f")
    lines: List[int] = []
    for line in results.streamlines:
        lines.append(len(line.speed))
        pos.extend(_f32(line.positions))
        spd.extend(_f32(line.speed))
    _write(os.path.join(directory, "streamlines.positions.f32"), pos)
    _write(os.path.join(directory, "streamlines.speed.f32"), spd)
    summary["streamlines"] = lines

    if results.flow is not None:
        meta, blob = flowfield.encode(results.flow)
        with open(os.path.join(directory, "field.bin"), "wb") as f:
            f.write(blob)
        summary["field"] = meta

    tmp = os.path.join(directory, "results.json.tmp")
    with open(tmp, "w") as f:
        json.dump(finite(summary), f, indent=1, sort_keys=True, allow_nan=False)
        f.write("\n")
    os.replace(tmp, os.path.join(directory, "results.json"))


def load(directory: str) -> Results:
    """Read results written by ``save``."""
    with open(os.path.join(directory, "results.json")) as f:
        d = json.load(f)
    if d.get("format") not in READS:
        raise ValueError("unknown results format %r" % d.get("format"))
    surface = Surface(
        positions=_read(os.path.join(directory, "surface.positions.f32"), "f"),
        cp=_read(os.path.join(directory, "surface.cp.f32"), "f"),
    )
    pos = _read(os.path.join(directory, "slices.positions.f32"), "f")
    tri = _read(os.path.join(directory, "slices.triangles.u32"), "I")
    spd = _read(os.path.join(directory, "slices.speed.f32"), "f")
    slices = []
    p = t = 0
    for s in d.get("slices", []):
        n, m = s["points"], s["triangles"]
        slices.append(
            Slice(
                offset=s["offset"],
                positions=pos[3 * p : 3 * (p + n)],
                triangles=tri[3 * t : 3 * (t + m)],
                speed=spd[p : p + n],
            )
        )
        p += n
        t += m
    pos = _read(os.path.join(directory, "streamlines.positions.f32"), "f")
    spd = _read(os.path.join(directory, "streamlines.speed.f32"), "f")
    streamlines = []
    p = 0
    for n in d.get("streamlines", []):
        streamlines.append(Streamline(positions=pos[3 * p : 3 * (p + n)], speed=spd[p : p + n]))
        p += n
    flow = None
    if d.get("field"):
        with open(os.path.join(directory, "field.bin"), "rb") as f:
            flow = flowfield.decode(d["field"], f.read())
    return Results(
        setup=d.get("setup", {}),
        coefficients=d.get("coefficients", {}),
        forces=d.get("forces", {}),
        reynolds=d.get("reynolds", 0.0),
        cells=d.get("cells", 0),
        iterations=d.get("iterations", 0),
        converged=d.get("converged", False),
        elapsed=d.get("elapsed", 0.0),
        window=d.get("window", 0),
        history=d.get("history", {}),
        residuals=d.get("residuals", {}),
        by_body=d.get("by_body", []),
        tunnel=d.get("tunnel", {}),
        flow_axis=d.get("flow_axis", []),
        lateral_axis=d.get("lateral_axis", []),
        surface=surface,
        slices=slices,
        streamlines=streamlines,
        engine=d.get("engine", {}),
        flow=flow,
    )


def save_mesh(mesh: PartMesh, directory: str) -> None:
    """Write the part a run ran on into ``directory`` (created if need
    be): its triangles, each one's body and the bodies' names."""
    os.makedirs(directory, exist_ok=True)
    _write(os.path.join(directory, "part.positions.f32"), _f32(mesh.positions))
    _write(os.path.join(directory, "part.triangles.u32"), _u32(mesh.triangles))
    _write(os.path.join(directory, "part.bodies.u32"), _u32(mesh.body_of_triangle))
    meta = {"format": MESH_FORMAT, "bodies": list(mesh.bodies),
            "vertices": len(mesh.positions) // 3, "triangles": len(mesh.triangles) // 3}
    tmp = os.path.join(directory, "part.json.tmp")
    with open(tmp, "w") as f:
        json.dump(meta, f, indent=1, sort_keys=True)
        f.write("\n")
    os.replace(tmp, os.path.join(directory, "part.json"))


def load_mesh(directory: str) -> Optional[PartMesh]:
    """The part a run ran on, as ``save_mesh`` wrote it; None where the
    run kept none (one from before it did) or what it kept does not fit
    together."""
    path = os.path.join(directory, "part.json")
    if not os.path.isfile(path):
        return None
    with open(path) as f:
        meta = json.load(f)
    if meta.get("format") != MESH_FORMAT:
        return None
    mesh = PartMesh(
        positions=_read(os.path.join(directory, "part.positions.f32"), "f"),
        triangles=_read(os.path.join(directory, "part.triangles.u32"), "I"),
        body_of_triangle=_read(os.path.join(directory, "part.bodies.u32"), "I"),
        bodies=list(meta.get("bodies") or []),
    )
    try:
        mesh.check()
    except ValueError:
        return None
    return mesh
