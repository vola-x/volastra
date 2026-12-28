"""Flow: the extension the app runs (protocol 2).

Speaks the extension protocol on stdio (``wire``). One Flow tab per part
(``tab.FlowTab``): its simulations (``sims``: General, Flight), their
analyses (``tunnel``: the Wind Tunnel on OpenFOAM) and their reports
(``report``), as a tree the app draws with its own controls; the user
never sees the engine's words.

Runs never overlap, across every tab: one runs, the others wait their
turn ("Waiting" in their rows). With ``EXTENSION_REPLAY=1`` (the
harness, UI tests) a run plays the recording of the same part instead
(``recordings/``), so tests need no OpenFOAM, flow5 or AVL.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import json
import os
import sys
from typing import Any, Dict, List, Optional, Tuple

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import flow  # noqa: E402
import wire  # noqa: E402
from common import RECORDINGS  # noqa: E402
from flow import recording  # noqa: E402
from tab import FlowTab  # noqa: E402

import motion_preview  # noqa: E402

# tests and the harness: the showcase's recorded flight motion
# (motion_preview)
if motion_preview.enabled():
    motion_preview.install(FlowTab)


class Extension:
    """The extension's tabs, its run queue and its answers to the app."""

    def __init__(self, peer: wire.Peer):
        self.peer = peer
        self.tabs: Dict[int, FlowTab] = {}
        self.pause_at: Optional[float] = None
        self.recordings = self._recordings()
        # runs waiting their turn: (tab, analysis, solver)
        self.queue: List[Tuple[FlowTab, Any, Any]] = []
        self.current: Optional[Tuple[FlowTab, Any]] = None

    @staticmethod
    def _recordings() -> List[Tuple[str, dict]]:
        out = []
        if os.path.isdir(RECORDINGS):
            for name in sorted(os.listdir(RECORDINGS)):
                meta_path = os.path.join(RECORDINGS, name, "meta.json")
                if os.path.isfile(meta_path):
                    with open(meta_path) as f:
                        out.append((os.path.join(RECORDINGS, name), json.load(f)))
        return out

    def recording_for(self, mesh: flow.PartMesh, inside: List[str] = ()) -> Optional[str]:
        """The recording of this part: the same bodies, give or take those
        inside another (the air never reaches them: the showcase's battery
        in its pod), the nearest size."""
        drop = set(inside)
        names = sorted(set(mesh.bodies) - drop)
        best = None
        for path, meta in self.recordings:
            # a flight sweep's or analysis's recording is not a study's
            if (meta.get("kind") in ("flight-sweep", "flight-analysis")
                    or sorted(set(meta.get("bodies", [])) - drop) != names):
                continue
            gap = abs(meta.get("triangles", 0) - len(mesh.triangles) // 3)
            if best is None or gap < best[0]:
                best = (gap, path)
        return best[1] if best else None

    def sweep_recording_for(self, mesh: flow.PartMesh, inside: List[str] = ()) -> Optional[str]:
        """The recorded sweep of this part (``flight.sweep_store``): the
        same bodies, give or take those inside another (the air never
        reaches them), the nearest size."""
        drop = set(inside)
        names = sorted(set(mesh.bodies) - drop)
        best = None
        for path, meta in self.recordings:
            if meta.get("kind") != "flight-sweep" or sorted(set(meta.get("bodies", [])) - drop) != names:
                continue
            gap = abs(meta.get("triangles", 0) - len(mesh.triangles) // 3)
            if best is None or gap < best[0]:
                best = (gap, path)
        return best[1] if best else None

    def flight_recording_for(self, names: List[str]) -> Optional[str]:
        """The recorded Flight Analysis of this aircraft
        (``flight_recording``): the same Wing and Control surface bodies,
        by name."""
        want = sorted(names)
        for path, meta in self.recordings:
            if meta.get("kind") == "flight-analysis" and sorted(meta.get("bodies", [])) == want:
                return path
        return None

    # -- runs, one at a time ------------------------------------------------

    def request_run(self, tab: FlowTab, a: Any, foam: Any) -> None:
        if a.status in ("running", "waiting"):
            return
        if self.current is None:
            self.current = (tab, a)
            a.start(foam)
        else:
            a.status = "waiting"
            self.queue.append((tab, a, foam))

    def cancel_run(self, a: Any) -> None:
        """Stops a run, or takes it out of the queue."""
        if a.status == "waiting":
            self.queue = [q for q in self.queue if q[1] is not a]
            a.status = "idle"
        elif a.status == "running":
            a.stop()

    def run_done(self, a: Any) -> None:
        """A run ended: the next waiting one starts."""
        if self.current is not None and self.current[1] is a:
            self.current = None
        while self.queue and self.current is None:
            tab, nxt, foam = self.queue.pop(0)
            if nxt.status != "waiting" or tab.session not in self.tabs:
                continue
            self.current = (tab, nxt)
            nxt.start(foam)
            tab.send_view()

    # -- the host's requests --------------------------------------------------

    def tab(self, params: dict) -> FlowTab:
        t = self.tabs.get(params.get("session"))
        if t is None:
            raise wire.RpcError("That Flow tab is not open")
        return t

    def handle(self, method: str, p: dict) -> Any:
        if method == "extension.hello":
            wire.APP = p.get("app") or wire.APP
            return {"name": "Flow", "version": "0.2.0"}
        if motion_preview.enabled():
            answer = motion_preview.handle(self, method, p)
            if answer is not None:
                return answer
        if method == "mode.open":
            t = FlowTab(self, p["session"], p.get("part") or {}, p.get("saved"))
            self.tabs[t.session] = t
            sim = t.selection()[0]
            if sim is not None:
                sim.measure()
                t.flight_ready(sim)
            t.send_layers()
            return t.view()
        if method == "extension.replay":
            self.pause_at = p.get("pause_at")
            if self.pause_at is None:
                recording.resume()
            return {}
        if method == "extension.shutdown":
            self.stop_all()
            return {}
        if method == "mode.close":
            t = self.tabs.pop(p.get("session"), None)
            if t is not None:
                for s in t.sims:
                    for a in s.analyses:
                        self.cancel_run(a)
            return {}
        verbs = {
            "mode.part": lambda t: t.part_changed(p.get("part") or {}),
            "mode.input": lambda t: t.input(p.get("node"), p.get("id", ""), p.get("value")),
            "mode.action": lambda t: t.action(p.get("node"), p.get("action", ""), p.get("args")),
            "mode.pick": lambda t: t.pick(p.get("body", "")),
            "mode.select": lambda t: t.select(p.get("node", "")),
            "mode.run": lambda t: t.run(p.get("node")),
            "mode.stop": lambda t: t.stop(p.get("node")),
            "mode.new": lambda t: t.new(p.get("kind", "")),
            "mode.add": lambda t: t.add(p.get("kind", ""), p.get("node")),
            "mode.rename": lambda t: t.rename(p.get("node", ""), p.get("label", "")),
            "mode.delete": lambda t: t.delete(p.get("node", "")),
        }
        if method in verbs:
            t = self.tab(p)
            refused = None
            with t.lock:
                try:
                    verbs[method](t)
                except wire.Refusal as r:
                    # said by the control that asked, with what changed
                    # before it was refused
                    refused = r.to_json(wire.asked(method, p))
            t.send_layers()
            v = t.view()
            if refused is not None:
                v["refusal"] = refused
            return v
        raise wire.RpcError("Flow does not recognise %s" % method, -32601)

    def stop_all(self) -> None:
        self.queue = []
        for t in self.tabs.values():
            for s in t.sims:
                for a in s.analyses:
                    if a.status == "waiting":
                        a.status = "idle"
                    a.stop()
        for t in self.tabs.values():
            for s in t.sims:
                for a in s.analyses:
                    if a.thread is not None:
                        a.thread.join(timeout=5)


# How often a thread holding the GIL lets another run (s; Python's is
# 5 ms). The tab answers on the main thread while threads weigh, measure
# and balance the part; on a real aircraft its answers took up to 0.7 s
# for the 5 s the balance's lattices work, and 0.2 s at most switching
# every millisecond, the balance as quick.
SWITCH_INTERVAL = 0.001


def main() -> None:
    sys.setswitchinterval(SWITCH_INTERVAL)
    peer = wire.Peer.claim_stdio()
    peer.ready()
    peer.start_reader()
    ext = Extension(peer)
    try:
        peer.serve(ext.handle, name="Flow")
    finally:
        # the app quit or crashed: stop every run before going
        ext.stop_all()


if __name__ == "__main__":
    main()
