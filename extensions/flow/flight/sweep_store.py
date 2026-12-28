"""Saving, loading, recording and replaying a wind tunnel sweep.

Responsibilities: ``save(sweep, dir)`` and ``load(dir)``, as
``flow.store`` does for a study: the polar, the setup and what each
angle took in ``sweep.json``; each angle's tunnel results (pressure on
the part, the flow round it, its coefficients and how they settled) in
a folder of its own, written by ``flow.store``:

    sweep.json
    angle-00/  angle-01/  ...   (``flow.store``'s layout)

One mesh serves every angle, so the pressure's sample points are the
same at each: kept with the first angle only (``shared_positions``).

``record`` runs a real sweep and keeps its events with their times, its
results and what it ran on, as ``flow.recording.record`` does (its
``meta.json`` says ``"kind": "flight-sweep"``); ``replay`` plays one back
through ``flow.recording.replay``, so the UI's tests need no OpenFOAM.

The showcase's flying wing at Coarse, nine angles: 4 MB, most of it
the flow kept at each angle for streamlines (0.33 MB each).

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import json
import os
import threading
import time
from typing import Callable, List, Optional

from flow import recording, store
from flow.foam import Foam
from flow.geometry import PartMesh
from flow.results import downsample

from .model import PolarPoint
from .sweep import SweepResults, SweepRun, SweepSetup

FORMAT = 1
KIND = "flight-sweep"
# a recording keeps at most this many of each angle's iteration events
# (the run sends ten a second: 2,500 for the showcase's sweep, 450 kB)
ITERATION_EVENTS = 40


POSITIONS = "surface.positions.f32"


def _angle_dir(k: int) -> str:
    return "angle-%02d" % k


def save(sweep: SweepResults, directory: str) -> None:
    """Write ``sweep`` into ``directory`` (created if need be)."""
    os.makedirs(directory, exist_ok=True)
    names = []
    shared = []
    first = None
    for k, res in enumerate(sweep.angles):
        folder = os.path.join(directory, _angle_dir(k))
        store.save(res, folder)
        names.append(_angle_dir(k))
        # one mesh for every angle: the pressure's sample points repeat;
        # kept once, with the first angle
        path = os.path.join(folder, POSITIONS)
        with open(path, "rb") as f:
            data = f.read()
        if first is None:
            first = data
        elif data == first and data:
            open(path, "wb").close()
            shared.append(k)
    summary = sweep.summary()
    summary["format"] = FORMAT
    summary["angles"] = names
    summary["shared_positions"] = shared
    tmp = os.path.join(directory, "sweep.json.tmp")
    with open(tmp, "w") as f:
        json.dump(store.finite(summary), f, indent=1, sort_keys=True, allow_nan=False)
        f.write("\n")
    os.replace(tmp, os.path.join(directory, "sweep.json"))


def load(directory: str) -> SweepResults:
    """Read a sweep written by ``save``."""
    with open(os.path.join(directory, "sweep.json")) as f:
        d = json.load(f)
    if d.get("format") != FORMAT:
        raise ValueError("unknown sweep format %r" % d.get("format"))
    angles = [store.load(os.path.join(directory, name)) for name in d.get("angles", [])]
    for k in d.get("shared_positions", []):
        angles[k].surface.positions = angles[0].surface.positions
    return SweepResults(
        setup=d.get("setup", {}),
        points=[PolarPoint.from_json(p) for p in d.get("points", [])],
        angles=angles,
        runs=list(d.get("runs", [])),
        cells=int(d.get("cells", 0)),
        elapsed=float(d.get("elapsed", 0.0)),
        engine=dict(d.get("engine", {})),
    )


def is_sweep(recording_dir: str) -> bool:
    """Whether a recording is a sweep's (else a Flow study's)."""
    try:
        with open(os.path.join(recording_dir, "meta.json")) as f:
            return json.load(f).get("kind") == KIND
    except (OSError, ValueError):
        return False


def thin_events(events: List[list], per_angle: int = ITERATION_EVENTS) -> List[list]:
    """``events`` ([time, event] pairs) with each angle's iteration events
    thinned to at most ``per_angle``, evenly, its last kept; every other
    event kept, in order."""
    by_angle: dict = {}
    for i, (_, e) in enumerate(events):
        if e.get("kind") == "iteration":
            by_angle.setdefault(e.get("angle"), []).append(i)
    keep = set()
    for idx in by_angle.values():
        keep.update(idx[j] for j in downsample(len(idx), per_angle))
    return [ev for i, ev in enumerate(events) if ev[1].get("kind") != "iteration" or i in keep]


def record(
    recording_dir: str,
    foam: Foam,
    setup: SweepSetup,
    mesh: PartMesh,
    case_dir: str,
    on_event: Optional[Callable[[dict], None]] = None,
    cancel: Optional[threading.Event] = None,
    note: str = "",
    processors: Optional[int] = None,
) -> SweepResults:
    """Run a real sweep and record it into ``recording_dir``."""
    events: List[list] = []
    start = time.monotonic()

    def keep(event: dict) -> None:
        events.append([round(time.monotonic() - start, 3), event])
        if on_event is not None:
            on_event(event)

    results = SweepRun(foam, setup, mesh, case_dir, keep, cancel or threading.Event(), processors).run()
    os.makedirs(recording_dir, exist_ok=True)
    save(results, os.path.join(recording_dir, "results"))
    with open(os.path.join(recording_dir, "events.json"), "w") as f:
        json.dump(store.finite(thin_events(events)), f, separators=(",", ":"))
        f.write("\n")
    meta = {
        "kind": KIND,
        "setup": setup.to_json(),
        "bodies": list(mesh.bodies),
        "vertices": mesh.vertex_count,
        "triangles": mesh.triangle_count,
        "openfoam": foam.version,
        "recorded": time.strftime("%Y-%m-%d"),
        "elapsed": round(results.elapsed, 1),
        "note": note,
    }
    with open(os.path.join(recording_dir, "meta.json"), "w") as f:
        json.dump(meta, f, indent=1, sort_keys=True)
        f.write("\n")
    return results


def replay(
    recording_dir: str,
    on_event: Callable[[dict], None],
    cancel: threading.Event,
    pause_at: Optional[float] = None,
    speed: Optional[float] = None,
) -> SweepResults:
    """Play a recorded sweep back (``flow.recording.replay``'s timing and
    pausing) and return its results."""
    return recording.replay(recording_dir, on_event, cancel, pause_at, speed, load=load)
