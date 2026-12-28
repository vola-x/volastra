"""The showcase's recorded flight motion shown in a Flow tab's view, for
the app's tests and the harness only: the host
plays motion layers before Flow's own
screens for them are built (Play beside a mode, Disturb, the Speed
toggle), so this sends the tracks
``tests/test_flight_motion_recording.py`` keeps in
``recordings/flying-wing-motion`` (the phugoid, the short period, a side
gust with a second simulation beside it, the speed scrubber), made by
``flight.motion`` for the showcase's flying wing.

Only under ``EXTENSION_REPLAY=1`` (the harness and the UI tests
set it); otherwise Flow knows nothing of it.

- ``mode.action`` ``motion_preview`` ``{"track": name, "playback": {...}}``
  sends the track's layers (the part's bodies named as the elevons turn
  with them) and lists them in the tab's view; ``{"track": null}`` takes
  them away. ``playback`` goes over the track's own (a slower rate).
- ``mode.input`` ``motion`` is the host's word about the playhead:
  ``{"closed": true}`` (the bar closed) takes the layers away too;
  ``{"at", "done"}`` (a scrub let go) is kept, for the tests.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import json
import os
from typing import Any, Dict, List, Optional

import wire
from common import RECORDINGS
from flight import motion

HERE = os.path.join(RECORDINGS, "flying-wing-motion")
ACTION = "motion_preview"
INPUT = "motion"
# the showcase's air runs along the part's +Y (its nose at -Y)
DIRECTION = "+y"

# per tab (its session): the layers listed in its view, the last scrub
_shown: Dict[int, List[dict]] = {}
_scrubbed: Dict[int, Any] = {}


def enabled() -> bool:
    return os.environ.get("EXTENSION_REPLAY") == "1"


def install(tab_class: Any) -> None:
    """Every view a tab sends lists the motion it shows."""
    original = tab_class.view

    def view(self: Any) -> dict:
        v = original(self)
        extra = _shown.get(self.session)
        if extra:
            v["layers"] = list(v.get("layers", [])) + extra
        return v

    tab_class.view = view


def _clear(tab: Any) -> None:
    for meta in _shown.pop(tab.session, []):
        tab.layer({"id": meta["id"], "kind": "none"})


def _show(tab: Any, name: str, playback: Optional[dict]) -> None:
    path = os.path.join(HERE, "%s.json" % name)
    if not os.path.isfile(path):
        raise wire.RpcError("No recorded motion %s" % name)
    with open(path) as f:
        track = json.load(f)
    names = {s["name"] for s in track.get("surfaces", [])}
    for run in track.get("runs", []):
        names |= {s["name"] for s in run.get("surfaces", [])}
    bodies = {n: [b["id"] for b in (tab.part or {}).get("bodies", []) if b.get("name") == n] for n in names}
    _clear(tab)
    shown = []
    for layer, arrays in motion.to_layers(track, DIRECTION, INPUT, bodies=bodies, playback=playback):
        tab.layer(layer, arrays)
        shown.append({"id": layer["id"], "label": layer["motion"]["title"], "visible": True, "input": INPUT})
    _shown[tab.session] = shown


def handle(ext: Any, method: str, p: dict) -> Optional[dict]:
    """The preview's action and input, answered with the tab's view; None
    for anything else."""
    if method == "mode.action" and p.get("action") == ACTION:
        tab = ext.tab(p)
        args = p.get("args") or {}
        with tab.lock:
            if args.get("track"):
                _show(tab, str(args["track"]), args.get("playback"))
            else:
                _clear(tab)
        return tab.view()
    if (method == "mode.input" and p.get("id") == INPUT and isinstance(p.get("value"), dict)
            and _shown.get(p.get("session"))):
        # the preview's own motion; Flow's own (flight_motion) shares the id
        tab = ext.tab(p)
        value = p["value"]
        with tab.lock:
            if value.get("closed"):
                _clear(tab)
            else:
                _scrubbed[tab.session] = value
        return tab.view()
    if method == "mode.close":
        _shown.pop(p.get("session"), None)
    return None


def scrubbed(session: int) -> Any:
    """The last scrub the host told this tab of (tests)."""
    return _scrubbed.get(session)
