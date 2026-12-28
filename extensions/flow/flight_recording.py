"""Recording a Flight Analysis's run on the real engines and playing it
back, as ``flow.recording`` does for a wind tunnel:
the app's tests and the harness replay (``EXTENSION_REPLAY=1``)
so they need neither flow5 nor AVL.

A recording is a folder (``recordings/flying-wing-analysis``):

- ``meta.json``: ``"kind": "flight-analysis"``, the bodies it flew (the
  Wing and Control surface bodies' names: what a replay matches), the
  engines and their versions, when, how long, a note;
- ``aircraft.json`` and ``request.json``: what the engines were given
  (``Aircraft.to_json``, the bodies' meshes left out: the engines only
  name them), to compare with what the extension builds now;
- ``fin-sections.json``: the app's cut of the Fin bodies along their
  own span (bodies by name), which tests' stand-in host answers with;
- ``balance-mesh.bin.gz``: the part's mesh of the Wing, Control surface
  and Fin bodies as ``part.mesh`` gave it to the balance, which cuts it
  in Flow (``meshcut``), bodies by name: what tests'
  stand-in host answers ``part.mesh`` with for them (``record_mesh``,
  ``load_mesh``);
- ``events.json``: the progress events with their times from the
  engines' start, as ``flow.recording`` plays them (``pause_at`` too);
- ``results/flight.json``: ``FlightResults.to_json()``.

Only the engines are replayed: the wing is still cut by the app and the
aircraft built from the part, so a replay runs everything else.

Recorded from the app (``make flight-recording``: the harness on
the app's engine with the real flight programs, ``CAD_FLOW_RECORD`` set),
so a change to how the aircraft is built from the part (fins) or to the engines is one command away from a new
recording.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import gzip
import json
import os
import struct
import sys
import threading
import time
from array import array
from typing import Any, Callable, Dict, List, Optional, Sequence, Tuple

KIND = "flight-analysis"
# the balance's mesh in a recording (``record_mesh``)
MESH = "balance-mesh.bin.gz"


def load(results_dir: str) -> Any:
    """A recording's results (``FlightResults``)."""
    from flight.analysis import FlightResults

    with open(os.path.join(results_dir, "flight.json")) as f:
        return FlightResults.from_json(json.load(f))


def by_name(sections: Optional[dict], names: dict) -> Optional[dict]:
    """A ``part.sections`` answer with each outline's body by its name, as
    a recording keeps it (ids differ from part to part)."""
    if not sections:
        return None
    out = json.loads(json.dumps(sections))
    for st in out.get("stations") or []:
        for o in st.get("outlines") or []:
            o["body"] = names.get(o.get("body"), o.get("body"))
    return out


def record_mesh(folder: str, mesh: Any, ids: Sequence[str], names: Dict[str, str], bodies: Sequence[str]) -> None:
    """Writes the part's mesh of ``bodies`` (ids; ``mesh`` a
    ``flow.PartMesh``, ``ids`` its bodies' in its order) into a
    recording (``MESH``), its bodies by name: the balance's, which
    ``make flight-recording`` keeps as it keeps the fins' sections (any
    run recorded with a Flight simulation balanced gets it; tests read
    the Flight Analysis's).
    Little-endian: a header's length (u32), the header (JSON: the bodies'
    names, the counts), then the positions (f32, mm), the triangles (u32)
    and each triangle's body (u32, an index into the names)."""
    wanted = set(bodies)
    keep = [k for k, i in enumerate(ids) if i in wanted]
    index = {k: n for n, k in enumerate(keep)}
    owners = mesh.body_of_triangle or [0] * (len(mesh.triangles) // 3)
    pos, tri, own = array("f"), array("I"), array("I")
    new: Dict[int, int] = {}
    for t, b in enumerate(owners):
        if b not in index:
            continue
        for v in mesh.triangles[3 * t:3 * t + 3]:
            w = new.get(v)
            if w is None:
                w = new[v] = len(pos) // 3
                pos.extend(mesh.positions[3 * v:3 * v + 3])
            tri.append(w)
        own.append(index[b])
    head = json.dumps({"bodies": [names.get(ids[k], ids[k]) for k in keep], "vertices": len(pos) // 3,
                       "triangles": len(own)}).encode()
    if sys.byteorder == "big":
        for a in (pos, tri, own):
            a.byteswap()
    os.makedirs(folder, exist_ok=True)
    with gzip.open(os.path.join(folder, MESH), "wb") as f:
        f.write(struct.pack("<I", len(head)) + head + pos.tobytes() + tri.tobytes() + own.tobytes())


def load_mesh(folder: str) -> Optional[Tuple[List[str], array, array, array]]:
    """A recording's balance mesh (``record_mesh``): its bodies' names,
    the positions, the triangles and each triangle's body; None when the
    recording has none."""
    path = os.path.join(folder, MESH)
    if not os.path.isfile(path):
        return None
    with gzip.open(path, "rb") as f:
        data = f.read()
    n = struct.unpack("<I", data[:4])[0]
    head = json.loads(data[4:4 + n])
    at = 4 + n
    out = []
    for code, count in (("f", 3 * head["vertices"]), ("I", 3 * head["triangles"]), ("I", head["triangles"])):
        a = array(code)
        a.frombytes(data[at:at + 4 * count])
        at += 4 * count
        if sys.byteorder == "big":
            a.byteswap()
        out.append(a)
    return list(head["bodies"]), out[0], out[1], out[2]


def inputs(folder: str, aircraft: Any, request: Any) -> None:
    """Writes what the engines are given (``aircraft.json``,
    ``request.json``), before they run: a run that fails or never ends
    leaves them to run again outside the app."""
    os.makedirs(os.path.join(folder, "results"), exist_ok=True)
    ac = aircraft.to_json()
    for b in ac.get("bodies") or []:
        b["positions"], b["triangles"] = [], []
    with open(os.path.join(folder, "aircraft.json"), "w") as f:
        json.dump(ac, f, indent=1, sort_keys=True)
        f.write("\n")
    with open(os.path.join(folder, "request.json"), "w") as f:
        json.dump(request.to_json(), f, indent=1, sort_keys=True)
        f.write("\n")


def record(folder: str, aircraft: Any, request: Any, events: List[list], results: Any, engines: dict,
           bodies: List[str], note: str = "", fin_sections: Optional[dict] = None) -> None:
    """Writes a recording of a run that has finished; ``fin_sections``,
    the app's cut of the fins along their span (bodies by name), goes in
    too, as tests' stand-in host answers it (``fin-sections.json``)."""
    from flow.store import finite

    inputs(folder, aircraft, request)
    if fin_sections:
        with open(os.path.join(folder, "fin-sections.json"), "w") as f:
            json.dump(fin_sections, f, separators=(",", ":"))
            f.write("\n")
    with open(os.path.join(folder, "events.json"), "w") as f:
        json.dump(finite(events), f, separators=(",", ":"))
        f.write("\n")
    with open(os.path.join(folder, "results", "flight.json"), "w") as f:
        json.dump(finite(results.to_json()), f, indent=1, sort_keys=True)
        f.write("\n")
    meta = {
        "kind": KIND,
        "bodies": sorted(bodies),
        "engines": engines,
        "recorded": time.strftime("%Y-%m-%d"),
        "elapsed": round(float(results.seconds), 1),
        "note": note,
        "command": "make flight-recording",
    }
    with open(os.path.join(folder, "meta.json"), "w") as f:
        json.dump(meta, f, indent=1, sort_keys=True)
        f.write("\n")


def aircraft(folder: str) -> Any:
    """The aircraft a recording flew (``aircraft.json``): a replay's
    report is of its weight and balance, whatever the part weighs now."""
    from flight.model import Aircraft

    with open(os.path.join(folder, "aircraft.json")) as f:
        return Aircraft.from_json(json.load(f))


def replay(folder: str, on_event: Callable[[dict], None], cancel: threading.Event,
           pause_at: Optional[float] = None) -> Any:
    """Plays a recording back (about 1.5 s) and returns its results."""
    from flow import recording

    return recording.replay(folder, on_event, cancel, pause_at=pause_at, load=load)


class Recorder:
    """Keeps a live run's events with their times, for ``record``."""

    def __init__(self) -> None:
        self.start = time.monotonic()
        self.events: List[list] = []

    def keep(self, event: dict) -> None:
        self.events.append([round(time.monotonic() - self.start, 3), dict(event)])
