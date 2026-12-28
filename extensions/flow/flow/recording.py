"""Recording real studies and playing them back.

Responsibilities: ``record`` runs a real study and keeps, in a folder, its
progress events with their times from the start (``events.json``), its
results (``results/``, see ``store``), and what it was run on
(``meta.json``). ``replay`` plays a recording back: the same events in the
same order, quickly, then the same results. The UI's tests and the mock
kernel run on replays, with or without OpenFOAM.

The results carry the pressure as sample points and values, not as values
per vertex, so a recorded study colours any tessellation of the same part
(``results.map_to_vertices``).

``pause_at``: a replay can stop at an overall fraction (0..1) after the
events up to it, and wait there until ``cancel`` is set (``Cancelled``) or
``resume()`` is called, so a test can capture the "running" screen at a
known point.
"""

from __future__ import annotations

import json
import os
import threading
import time
from typing import Any, Callable, List, Optional

from . import store
from .case import Setup
from .foam import Cancelled, Foam
from .geometry import PartMesh
from .results import Results
from .run import Run

DEFAULT_DURATION = 1.5  # seconds a replay takes at the default speed

_paused_lock = threading.Lock()
_paused: List["Replay"] = []
# replays playing, paused or not: ``resume`` lets them all go, so one that
# has not reached its pause yet does not stop there later
_live: List["Replay"] = []


def record(
    recording_dir: str,
    foam: Foam,
    setup: Setup,
    mesh: PartMesh,
    case_dir: str,
    on_event: Optional[Callable[[dict], None]] = None,
    cancel: Optional[threading.Event] = None,
    note: str = "",
) -> Results:
    """Run a real study and record it into ``recording_dir``."""
    events: List[list] = []
    start = time.monotonic()

    def keep(event: dict) -> None:
        events.append([round(time.monotonic() - start, 3), event])
        if on_event is not None:
            on_event(event)

    results = Run(foam, setup, mesh, case_dir, keep, cancel or threading.Event()).run()
    os.makedirs(recording_dir, exist_ok=True)
    store.save(results, os.path.join(recording_dir, "results"))
    with open(os.path.join(recording_dir, "events.json"), "w") as f:
        json.dump(store.finite(events), f, separators=(",", ":"))
        f.write("\n")
    meta = {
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


def load_events(recording_dir: str) -> List[list]:
    with open(os.path.join(recording_dir, "events.json")) as f:
        return json.load(f)


class Replay:
    """One replay of a recording; ``run()`` blocks like ``Run.run``."""

    def __init__(
        self,
        recording_dir: str,
        on_event: Callable[[dict], None],
        cancel: threading.Event,
        pause_at: Optional[float] = None,
        speed: Optional[float] = None,
        load: Optional[Callable[[str], Any]] = None,
    ):
        self.recording_dir = recording_dir
        self.load = load or store.load
        self.on_event = on_event
        self.cancel = cancel
        self.pause_at = pause_at
        self.speed = speed
        self._resume = threading.Event()
        self.paused = threading.Event()  # set while waiting at pause_at

    def resume(self) -> None:
        self._resume.set()

    def _wait(self, seconds: float) -> None:
        if seconds > 0 and self.cancel.wait(seconds):
            raise Cancelled()
        if self.cancel.is_set():
            raise Cancelled()

    def _pause(self) -> None:
        self.paused.set()
        with _paused_lock:
            _paused.append(self)
        try:
            while not self._resume.wait(0.05):
                if self.cancel.is_set():
                    raise Cancelled()
        finally:
            with _paused_lock:
                if self in _paused:
                    _paused.remove(self)
            self.paused.clear()
        if self.cancel.is_set():
            raise Cancelled()

    def run(self) -> Any:
        with _paused_lock:
            _live.append(self)
        try:
            return self._play()
        finally:
            with _paused_lock:
                if self in _live:
                    _live.remove(self)

    def _play(self) -> Any:
        events = load_events(self.recording_dir)
        total = events[-1][0] if events else 0.0
        if self.speed is None:
            scale = DEFAULT_DURATION / total if total > 0 else 0.0
        elif self.speed <= 0:
            scale = 0.0  # no waiting at all
        else:
            scale = 1.0 / self.speed
        fraction = 0.0
        paused = self.pause_at is None
        last_t = 0.0
        for t, event in events:
            f = event.get("fraction")
            if isinstance(f, (int, float)):
                if not paused and f > self.pause_at:
                    paused = True
                    self._pause()
                fraction = max(fraction, float(f))
            self._wait((t - last_t) * scale)
            last_t = t
            self.on_event(event)
        if not paused:
            self._pause()  # pause_at >= the last fraction: pause at the end
        if self.cancel.is_set():
            raise Cancelled()
        return self.load(os.path.join(self.recording_dir, "results"))


def replay(
    recording_dir: str,
    on_event: Callable[[dict], None],
    cancel: threading.Event,
    pause_at: Optional[float] = None,
    speed: Optional[float] = None,
    load: Optional[Callable[[str], Any]] = None,
) -> Any:
    """Play a recording back and return its results (read by ``load``,
    ``store.load`` by default; a flight sweep's by
    ``flight.sweep_store.load``).

    speed: None (the default) plays the whole run in about 1.5 s; a
    positive number plays it that many times faster than it ran (1 is real
    time); 0 or less plays it with no waits at all. pause_at: see the
    module's notes.
    """
    return Replay(recording_dir, on_event, cancel, pause_at, speed, load).run()


def resume() -> None:
    """Resume every replay waiting at its ``pause_at``, and let those on
    their way to it go past it."""
    with _paused_lock:
        waiting = list(_paused) + [r for r in _live if r not in _paused]
    for r in waiting:
        r.resume()
