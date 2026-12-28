"""The Wind Tunnel analysis: the part in a virtual wind tunnel on
OpenFOAM (``flow``), as the first Flow Study ran it, now one analysis of
a simulation.

What it owns: its own settings (speed, mesh, the reference area and
length, how long to solve and on how many cores), its run (progress,
Stop, one run at a time across the extension), its reports, newest
first, and how their streamlines show: where they start (a seed box near
the part or a seed line across the flow, both with handles in the view),
how many, what colours them. What it
takes from its simulation: where the air comes from, the fluid, the
ground, the bodies in the air.

Streamlines are traced here from the flow a run keeps (``flow.field``),
wherever the seeds are, so moving a handle needs no new run. Their
settings are the report's display, not the run's.

A report shows its results as plots (``plots.py``):
Flow (the pressure on the part, the streamlines, a slice of the air's
speed and the wind tunnel, each a switch in its tool pane, the
streamlines' settings beneath theirs), Forces (drag and lift as arrows
at the part) and Drag by Body (each body coloured by its drag), each
selected in the tree under the report, its settings kept with the
report (``plot_panel``, ``plot_input``). A report starts its lines as
the analysis's last did (``lines_of``), so every report of it starts
its lines the same way.

A run keeps the part it ran on beside its results:
once the part has changed, its report draws on that part as it was,
today's hidden (``draws_kept``), so a run can be looked at again after
the part is changed. A run from before runs kept it waits for a new
run.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import copy
import json
import os
import shutil
import sys
import threading
import time
from array import array
from typing import Any, Dict, List, Optional, Tuple

import flow
import plots
import wire
from flow import recording, seeds, store
from flow.case import MESH_LEVELS, default_processors
from flow.field import trace

from common import (
    AXES, BOX_FACES, COLOURS, CP_RANGE, LEVEL_TIME, LEVELS, LINE_COUNTS, LINE_CP_RANGE,
    RECORD_TO, REPLAY, SEED_OFFSET, SEEDING, big, box_of, creased, decimals_for, direction_of, fmt,
    minutes, new_id, now, same_shape, shape_of, smooth, solids, stamp, thin, when_long,
)
from report import Report


# A run that stopped on a fault of Flow's own, in plain words: what
# Python said goes to a log, one click away.
FAULT = ("The run stopped because of a problem in Flow, not in the part. Click Show Log "
         "to see the details.")


def fault_log() -> Optional[str]:
    """What Python said of the exception being handled, in a log file of
    its own (and on stderr, for the app's log); its path."""
    import tempfile
    import traceback

    traceback.print_exc()
    try:
        with tempfile.NamedTemporaryFile("w", prefix="flow-fault-", suffix=".log",
                                         delete=False) as f:
            f.write(traceback.format_exc())
            return f.name
    except OSError:
        return None


def show_log(path: Optional[str]) -> None:
    """Opens a run's log in the system's viewer for it (Console on a Mac),
    or refuses saying where it was."""
    import subprocess

    if not path or not os.path.exists(path):
        raise wire.Refusal("Unable to show the log", "This run's log is no longer on this computer.")
    opener = "/usr/bin/open" if sys.platform == "darwin" else "xdg-open"
    try:
        subprocess.Popen([opener, path], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL)
    except OSError:
        raise wire.Refusal("Unable to show the log", ("There is no program on this computer "
                                                  "that can open it."),
                           "The log is at %s." % path)

KIND = "wind_tunnel"
TITLE = "Wind Tunnel"
RHO = {"air": 1.225, "water": 998.0}
NU = {"air": 1.5e-5, "water": 1.0e-6}


class WindTunnel:
    kind = KIND

    def __init__(self, sim: Any, saved: Optional[dict] = None):
        saved = saved or {}
        self.sim = sim
        self.id: str = saved.get("id") or new_id("a")
        self.name: str = saved.get("name") or TITLE
        s = saved.get("settings") or {}
        self.speed = float(s.get("speed", 20.0))
        self.level = s.get("mesh", "coarse")
        self.area: Optional[float] = s.get("area")  # m², None: the frontal area
        self.length: Optional[float] = s.get("length")  # m, None: along the flow
        self.processors: Optional[int] = s.get("processors")  # None: the engine's default
        self.max_iterations: Optional[int] = s.get("max_iterations")  # None: the level's
        self.keep_case = bool(s.get("keep_case", False))
        st = saved.get("streamlines") or {}
        self.seeding = st.get("seeding") if st.get("seeding") in [k for k, _, _ in SEEDING] else "part"
        # part frame, mm; None: the default (``seeds.default_box``, ``default_rake``)
        self.seed_box: Optional[List[List[float]]] = st.get("box")
        self.rake: Optional[List[List[float]]] = st.get("line")
        self.line_count = int(st.get("count", LINE_COUNTS[2]))
        self.colour_by = st.get("colour") if st.get("colour") in [k for k, _, _ in COLOURS] else "pressure"
        self.reports: List[Report] = [Report.from_state(r) for r in saved.get("reports") or []]
        # a run
        self.status = "idle"  # idle, waiting, running
        self.thread: Optional[threading.Thread] = None
        self.cancel = threading.Event()
        self.progress: Dict[str, Any] = {}
        self.live: Dict[str, list] = {"iteration": [], "Cd": [], "Cl": []}
        self.live_res: Dict[str, list] = {"iteration": []}
        self.error: Optional[str] = None
        self.log: Optional[str] = None  # where a failed run says why
        self.stopped = False
        self.cells: Optional[int] = None
        self.started = 0.0
        self.started_at: Optional[str] = None
        self.stage_times: Dict[str, float] = {}
        self.run_processors: Optional[int] = None
        # streamlines last traced, by what they were traced from
        self.traced: Optional[Tuple[Any, list]] = None
        # the part's triangles measured for seeding, by the mesh's key
        self.seed_surface: Optional[Tuple[Any, Any]] = None

    @property
    def tab(self) -> Any:
        return self.sim.tab

    def state(self) -> dict:
        return {
            "id": self.id, "kind": KIND, "name": self.name,
            "settings": {"speed": self.speed, "mesh": self.level, "area": self.area,
                         "length": self.length, "processors": self.processors,
                         "max_iterations": self.max_iterations, "keep_case": self.keep_case},
            "streamlines": {"seeding": self.seeding, "box": self.seed_box, "line": self.rake,
                            "count": self.line_count, "colour": self.colour_by},
            "reports": [r.state() for r in self.reports],
        }

    # -- what it is ---------------------------------------------------------

    def ref_area(self) -> Optional[float]:
        return self.area if self.area else self.sim.computed.get("area")

    def ref_length(self) -> Optional[float]:
        return self.length if self.length else self.sim.computed.get("length")

    def level_label(self) -> str:
        return dict((k, l) for k, l, _ in LEVELS).get(self.level, "Coarse")

    def why_not_run(self) -> Optional[Tuple[str, str, Optional[str]]]:
        """Why it cannot run now: the Run button's tip, the reason and
        what to do (a refusal's); None when it can."""
        if not solids(self.sim.tab.part):
            return ("Put at least one solid body in the air first",
                    ("The part does not have any solid bodies, and a flow simulation "
                     "needs at least one."),
                    None)
        if not self.sim.chosen_bodies():
            return ("Put at least one solid body in the air first",
                    "Every solid body is left out of %s." % self.sim.name,
                    "Select %s and click a body in the view to put it back in the air." % self.sim.name)
        # no solver: Run greyed, saying so, before a click
        if not REPLAY and flow.Foam.located() is None:
            return ("Install OpenFOAM first. The wind tunnel needs it.",
                    flow.MISSING_MESSAGE, flow.INSTALL_STEPS)
        return None

    def can_run(self) -> Optional[str]:
        """Why it cannot run now, in a few words (its Run's tip), or None."""
        w = self.why_not_run()
        return w[0] if w else None

    def refusal(self, reason: str, todo: Optional[str] = None) -> wire.Refusal:
        return wire.Refusal("Unable to run the %s" % self.name, reason, todo)

    def node(self) -> dict:
        run: Dict[str, Any] = {"state": "idle"}
        if self.status == "running":
            run = {"state": "running", "fraction": self.progress.get("fraction"),
                   "step": self.progress.get("message") or "Running"}
        elif self.status == "waiting":
            run = {"state": "waiting", "step": "Waiting for the run before it"}
        else:
            why = self.can_run()
            run["disabled"] = why is not None
            run["tip"] = why or "Run %s" % self.name
        return {"id": self.id, "kind": "analysis", "label": self.name, "icon": "flow",
                "summary": self.level_label(), "run": run, "rename": True, "delete": True,
                "children": [self.report_node(r) for r in self.reports]}

    def report_node(self, r: Report) -> dict:
        f = r.summary.get("forces") or {}
        return {"id": r.id, "kind": "report", "label": r.label(), "icon": "report",
                "headline": {"text": "drag %s N" % fmt(f.get("drag", 0.0)), "tone": "info"},
                "rename": True, "delete": True, "folded": r is not self.reports[0],
                "children": plots.nodes(r.id, self.plot_defs(r))}

    def plot_defs(self, r: Report) -> List[tuple]:
        """The report's plots: Flow, Forces, and Drag by Body when it ran
        on more than one body."""
        return [d for d in plots.TUNNEL if d[0] != "by_body" or len(r.summary.get("by_body") or []) > 1]

    # -- settings (floating in the view) --------------------------------------

    def panel(self) -> dict:
        running = self.status in ("running", "waiting")
        speed = {"type": "number", "id": "speed", "label": "Speed", "value": self.speed,
                 "unit": "m/s", "decimals": 1, "disabled": running,
                 "tip": "%s km/h" % fmt(self.speed * 3.6)}
        mesh = {"type": "choice", "id": "mesh", "label": "", "value": self.level,
                "disabled": running,
                "options": [{"value": k, "label": l, "tip": t} for k, l, t in LEVELS]}
        mesh_note = {"type": "note", "tone": "muted",
                     "text": "A run takes %s" % LEVEL_TIME.get(self.level, "")}
        simple = [
            {"title": "Flow", "controls": [speed]},
            {"title": "Mesh", "controls": [mesh, mesh_note]},
        ]
        area, length = self.sim.computed.get("area"), self.sim.computed.get("length")
        reference: List[dict] = [
            {"type": "number", "id": "area", "label": "Area", "value": self.area,
             "placeholder": area, "unit": "m²", "decimals": decimals_for(self.ref_area()),
             "disabled": running,
             "tip": ("The frontal area of the part, seen from where the air comes. Type "
                     "another area to compare with published figures, or clear it to go "
                     "back.")},
            {"type": "number", "id": "length", "label": "Length", "value": self.length,
             "placeholder": length, "unit": "m", "decimals": decimals_for(self.ref_length()),
             "disabled": running,
             "tip": "The length of the part along the flow, used for the Reynolds number"},
        ]
        if self.sim.computing:
            reference.append({"type": "note", "tone": "muted", "text": "Measuring the part…"})
        rows = []
        bbox = self.tab.part.get("bbox")
        if bbox:
            size = [bbox[1][i] - bbox[0][i] for i in range(3)]
            # in metres, as the reference length above it: one length unit
            # a panel
            rows.append({"label": "Part size", "value": " × ".join(fmt(s / 1000.0, 3) for s in size),
                         "unit": "m"})
        if self.ref_length():
            re_ = self.speed * self.ref_length() / NU.get(self.sim.fluid(), 1.5e-5)
            rows.append({"label": "Reynolds number", "value": big(re_),
                         "tip": ("The speed times the length, divided by the viscosity "
                                 "of the fluid")})
        if rows:
            reference.append({"type": "values", "rows": rows})
        advanced = [
            {"title": "Flow", "controls": [speed]},
            {"title": "Mesh", "controls": [mesh, mesh_note]},
            {"title": "Reference", "controls": reference},
            {"title": "Solving", "controls": [
                {"type": "number", "id": "max_iterations", "label": "Stop after",
                 "value": self.max_iterations, "unit": "steps", "decimals": 0,
                 "placeholder": MESH_LEVELS[self.level].max_iterations, "disabled": running,
                 "tip": ("The maximum number of steps. The run stops sooner if drag and "
                         "lift have settled.")},
                {"type": "number", "id": "processors", "label": "Cores", "value": self.processors,
                 "decimals": 0, "placeholder": default_processors(4), "disabled": running,
                 "tip": ("Uses half of the computer's cores by default, so that you can "
                         "keep working")},
                {"type": "switch", "id": "keep_case", "label": "Keep the run's files",
                 "value": self.keep_case, "disabled": running,
                 "tip": ("Keeps the solver's files after the run, which can be hundreds "
                         "of megabytes. When off, only the results are kept.")},
            ]},
        ]
        if self.status == "running":
            foot = [{"type": "button", "action": "stop", "label": "Stop", "icon": "stop"}]
        elif self.status == "waiting":
            foot = [{"type": "note", "tone": "muted", "text": "Waiting for the run before it"},
                    {"type": "button", "action": "stop", "label": "Don't Run", "icon": "x"}]
        else:
            why = self.can_run()
            foot = [{"type": "button", "action": "run", "label": "Run %s" % self.name,
                     "icon": "play", "primary": True, "disabled": why is not None,
                     "tip": why}]
            if not REPLAY and flow.Foam.located() is None:
                # how to get the solver, in plain words
                foot.insert(0, {"type": "note", "tone": "warning",
                                "title": "Install OpenFOAM to run the wind tunnel",
                                "text": "%s %s" % (flow.MISSING_MESSAGE, flow.INSTALL_STEPS)})
            elif self.error:
                # what went wrong in plain words; what the solver said one
                # click away
                if self.log:
                    foot.insert(0, {"type": "button", "action": "show_log", "label": "Show Log",
                                    "icon": "report", "tip": "The messages from the solver"})
                foot.insert(0, {"type": "note", "tone": "error", "text": self.error})
            elif self.stopped:
                foot.insert(0, {"type": "note", "tone": "muted",
                                "text": "Stopped before the end. Run it again to get a report."})
        return {"node": self.id, "title": self.name, "subtitle": "in %s" % self.sim.name,
                "icon": "flow", "sections": simple, "advanced": advanced, "foot": foot}

    # -- a report's plots' tool panes -------------------------

    def plot_panel(self, r: Report, key: str) -> Optional[dict]:
        """The tool pane of one of the report's plots, at the view's bottom
        left while it shows: what it shows and how. None for a plot it
        does not have."""
        p: Dict[str, Any] = {"node": plots.plot_id(r.id, key), "title": plots.LABELS.get(key, key),
                             "subtitle": plots.subtitle(r, self)}
        if key == "flow":
            p["icon"] = "flow-plot"
            p["sections"], foot = self.flow_controls(r)
            if foot:
                p["foot"] = foot
            return p
        if key == "forces":
            f = r.summary.get("forces") or {}
            p["icon"] = "forces"
            p["sections"] = [{"controls": [
                {"type": "values", "rows": [
                    {"label": "Drag", "value": fmt(f.get("drag", 0.0)), "unit": "N", "strong": True},
                    {"label": "Lift", "value": fmt(f.get("lift", 0.0)), "unit": "N", "strong": True}]},
                {"type": "note", "tone": "muted",
                 "text": ("Shows drag and lift as arrows at the middle of the part. "
                          "Longer arrows are stronger.")}]}]
            return p
        if key == "by_body":
            p["icon"] = "by-body"
            p["sections"] = [{"controls": [{"type": "note", "tone": "muted",
                                            "text": "Colours each body by its share of the drag"}]}]
            return p
        return None

    def flow_controls(self, r: Report) -> Tuple[List[dict], List[dict]]:
        """The Flow plot's sections: Pressure,
        Streamlines, Slice and Tunnel, each headed by its switch, its
        settings beneath while it is on; Reset Seeds at the foot while the
        streamlines show."""
        s = plots.settings(r, "flow")
        sections: List[dict] = []
        lo, hi = self.cp_range(r)
        pressure: Dict[str, Any] = {"switch": {"id": "pressure", "label": "Pressure", "value": bool(s["pressure"]),
                                               "tip": ("Colours the part by pressure: red where "
                                                       "it is high, blue where it is low")}}
        if s["pressure"]:
            pressure["controls"] = [{
                "type": "range", "label": "Range",
                "from": {"id": "cp_min", "label": "From", "value": lo, "decimals": 2, "max": 0.0,
                         "tip": ("Pressure coefficients at or below this value are the "
                                 "darkest blue. Clear to use %s.") % fmt(CP_RANGE[0], 2)},
                "to": {"id": "cp_max", "label": "To", "value": hi, "decimals": 2, "min": 0.0,
                       "tip": ("Pressure coefficients at or above this value are the "
                               "darkest red. Clear to use %s.") % fmt(CP_RANGE[1], 2)}}]
        sections.append(pressure)
        foot: List[dict] = []
        lines: Dict[str, Any] = {"switch": {"id": "streamlines", "label": "Streamlines",
                                            "value": bool(s["streamlines"]), "tip": ("Shows the path of the air")}}
        if s["streamlines"]:
            why = self.why_no_seeds(r)
            if why:
                lines["controls"] = [{"type": "note", "tone": "muted", "text": why}]
            else:
                st = self.lines_of(r)
                lmin, lmax, _ = LINE_COUNTS
                lines["controls"] = [
                    {"type": "choice", "id": "seeding", "label": "Start", "value": st["seeding"],
                     "options": [{"value": k, "label": l, "tip": t} for k, l, t in SEEDING]},
                    {"type": "slider", "id": "count", "label": "Lines", "value": float(st["count"]),
                     "min": float(lmin), "max": float(lmax), "step": 10.0, "text": str(st["count"])},
                    {"type": "choice", "id": "colour", "label": "Colour by", "value": st["colour"],
                     "options": [{"value": k, "label": l, "tip": t} for k, l, t in COLOURS]},
                    {"type": "note", "tone": "muted",
                     "text": ("Drag the seed box's handles in the view" if st["seeding"] == "part" else
                              "Drag the seed line's ends or its middle in the view")},
                ]
                sub = self.streamline_subtitle(r)
                if sub:
                    lines["controls"].insert(0, {"type": "note", "tone": "muted", "text": "Traced %s" % sub})
                foot.append({"type": "button", "action": "reset_seeds", "label": "Reset Seeds", "icon": "undo",
                             "tip": "Put the box back around the part" if st["seeding"] == "part" else
                                    "Put the line back across the part"})
        sections.append(lines)
        res = r.results
        n = len(res.slices) if res is not None else 0
        sl: Dict[str, Any] = {"switch": {"id": "slice", "label": "Slice", "value": bool(s["slice"]),
                                         "disabled": n == 0,
                                         "tip": ("Shows the speed of the air on a plane "
                                                 "through the part") if n else
                                                "This run did not save any slices"}}
        if s["slice"] and n:
            i = min(int(s.get("slice_index") or 0), n - 1)
            off = res.slices[i].offset
            sl["controls"] = [{"type": "slider", "id": "slice_index", "label": "Position", "value": float(i),
                               "min": 0.0, "max": float(max(1, n - 1)), "step": 1.0,
                               "text": "%s mm" % fmt(off, 3) if abs(off) >= 0.05 else "Middle"}]
        sections.append(sl)
        sections.append({"switch": {"id": "tunnel", "label": "Tunnel", "value": bool(s["tunnel"]),
                                    "tip": "Shows the wind tunnel around the part"}})
        return sections, foot

    def cp_range(self, r: Report) -> Tuple[float, float]:
        """The pressure's colours' range: the Flow plot's, else the
        convention's."""
        s = plots.settings(r, "flow")
        lo = s.get("cp_min")
        hi = s.get("cp_max")
        return (float(lo) if lo is not None else CP_RANGE[0], float(hi) if hi is not None else CP_RANGE[1])

    def plot_input(self, r: Report, key: str, id: str, value: Any) -> None:
        """A setting of one of the report's plots."""
        if key != "flow":
            raise wire.RpcError("There is no setting called %s here" % id)
        s = plots.settings(r, "flow")
        if id in ("pressure", "streamlines", "slice", "tunnel"):
            s[id] = bool(value)
        elif id in ("cp_min", "cp_max"):
            if value is None:
                s[id] = None
                return
            v = float(value)
            lo, hi = self.cp_range(r)
            if (id == "cp_min" and v >= hi) or (id == "cp_max" and v <= lo):
                raise wire.RpcError("The lowest value must be less than the highest")
            s[id] = v
        elif id == "slice_index":
            s["slice_index"] = max(0, int(round(float(value))))
        elif id in ("seeding", "count", "colour", "seeds"):
            st = self.lines_of(r)
            if id == "seeding" and value in [k for k, _, _ in SEEDING]:
                st["seeding"] = value
            elif id == "count":
                lo, hi, _ = LINE_COUNTS
                st["count"] = max(lo, min(hi, int(round(float(value)))))
            elif id == "colour" and value in [k for k, _, _ in COLOURS]:
                st["colour"] = value
            elif id == "seeds":
                self.drag_seed(r, value)
            else:
                raise wire.RpcError("Unknown setting %s" % id)
            self.remember_lines(r)
        else:
            raise wire.RpcError("Unknown setting %s" % id)

    def plot_action(self, r: Report, key: str, name: str) -> None:
        if name == "reset_seeds":
            st = self.lines_of(r)
            st["box" if st["seeding"] == "part" else "line"] = None
            self.remember_lines(r)
        else:
            raise wire.RpcError("Unknown action %s" % name)

    def lines_of(self, r: Report) -> dict:
        """How the report's streamlines start, how many, what colours
        them: its Flow plot's, kept with the report; a report starts with
        the analysis's last (``remember_lines``)."""
        s = plots.settings(r, "flow")
        for k, v in (("seeding", self.seeding), ("box", self.seed_box), ("line", self.rake),
                     ("count", self.line_count), ("colour", self.colour_by)):
            if k not in s:
                s[k] = copy.deepcopy(v)
        return s

    def remember_lines(self, r: Report) -> None:
        """The report's lines as the analysis's: its next report starts
        them so (and a part saved before plots kept them here)."""
        st = self.lines_of(r)
        self.seeding, self.seed_box, self.rake = st["seeding"], copy.deepcopy(st["box"]), copy.deepcopy(st["line"])
        self.line_count, self.colour_by = st["count"], st["colour"]

    def streamline_subtitle(self, r: Report) -> Optional[str]:
        """Under the pane's title: which flow the lines are traced in (a
        sweep's picked angle, ``flight_tunnel``); nothing for one run."""
        return None

    def why_no_seeds(self, r: Report) -> Optional[str]:
        """Why this report's streamlines cannot be placed, in words, or
        None when they can (``can_seed``)."""
        if r.results is None:
            return ("The flow of this run is not on this computer. Run it again to place "
                    "the lines.")
        if not self.drawable(r):
            return "The part has changed since this run. Run it again to place the lines."
        if r.results.flow is None:
            return ("This run only saved its lines. Run it again to place them somewhere else.")
        return None

    def input(self, id: str, value: Any) -> None:
        if self.status in ("running", "waiting"):
            raise wire.RpcError("Stop the run to change its settings")
        if id == "speed":
            v = float(value) if value is not None else 20.0
            if v <= 0:
                raise wire.RpcError("The speed must be more than 0")
            self.speed = v
        elif id == "mesh" and value in [k for k, _, _ in LEVELS]:
            self.level = value
        elif id == "area":
            if value is not None and float(value) <= 0:
                raise wire.RpcError("The reference area must be more than 0")
            self.area = float(value) if value is not None else None
        elif id == "length":
            if value is not None and float(value) <= 0:
                raise wire.RpcError("The reference length must be more than 0")
            self.length = float(value) if value is not None else None
        elif id == "max_iterations":
            if value is not None and int(round(float(value))) < 10:
                raise wire.RpcError("Type 10 or more steps")
            self.max_iterations = int(round(float(value))) if value is not None else None
        elif id == "processors":
            if value is not None and int(round(float(value))) < 1:
                raise wire.RpcError("Type at least 1 core")
            self.processors = int(round(float(value))) if value is not None else None
        elif id == "keep_case":
            self.keep_case = bool(value)
        else:
            raise wire.RpcError("Unknown setting %s" % id)

    def action(self, name: str) -> None:
        if name == "show_log":
            show_log(self.log)
            return
        raise wire.RpcError("Unknown action %s" % name)

    # -- running ------------------------------------------------------------

    def check_runnable(self) -> Optional[flow.Foam]:
        """The solver to run on (None under replay); refuses, saying why
        and what to do."""
        w = self.why_not_run()
        if w:
            raise self.refusal(w[1], w[2])
        if REPLAY:
            return None
        foam = flow.Foam.locate()
        if foam is None:
            raise self.refusal(flow.MISSING_MESSAGE, flow.INSTALL_STEPS)
        return foam

    def start(self, foam: Optional[flow.Foam]) -> None:
        """Starts the run on a thread (the extension's queue says when)."""
        self.status = "running"
        self.error = None
        self.log = None
        self.stopped = False
        self.cancel = threading.Event()
        self.progress = {"message": "Getting ready", "fraction": 0.0, "stage": "mesh"}
        self.live = {"iteration": [], "Cd": [], "Cl": []}
        self.live_res = {"iteration": []}
        self.cells = None
        self.started = time.monotonic()
        self.started_at = stamp(now()) if not REPLAY else None
        self.stage_times = {}
        self.run_processors = None
        self.thread = threading.Thread(target=self._run, args=(foam,), name="flow-run", daemon=True)
        self.thread.start()

    def stop(self) -> None:
        if self.status == "running":
            self.cancel.set()
            self.progress["message"] = "Stopping"

    def _event(self, e: dict) -> None:
        with self.tab.lock:
            kind = e.get("kind")
            if kind == "stage":
                stage = e.get("stage")
                if stage != self.progress.get("stage"):
                    self.stage_times[self.progress.get("stage") or "mesh"] = (
                        time.monotonic() - self.started)
                self.progress["message"] = e.get("message", "")
                self.progress["fraction"] = e.get("fraction", self.progress.get("fraction", 0.0))
                self.progress["stage"] = stage
            elif kind == "mesh":
                self.cells = e.get("cells")
                if e.get("processors"):
                    self.run_processors = e.get("processors")
            elif kind == "iteration":
                it = e.get("iteration", 0)
                self.progress["fraction"] = e.get("fraction", self.progress.get("fraction", 0.0))
                self.progress["iteration"] = it
                coef = e.get("coefficients") or {}
                if "Cd" in coef:
                    self.live["iteration"].append(it)
                    self.live["Cd"].append(coef.get("Cd"))
                    self.live["Cl"].append(coef.get("Cl"))
                res = e.get("residuals") or {}
                if res:
                    self.live_res["iteration"].append(it)
                    for k, v in res.items():
                        self.live_res.setdefault(k, []).append(v)
        self.tab.send_view_soon()

    def setup(self) -> flow.Setup:
        return flow.Setup(
            speed=self.speed,
            direction=self.sim.direction(),
            fluid=self.sim.fluid(),
            ground=self.sim.ground(),
            mesh=self.level,
            ref_area=self.ref_area() or 1.0,
            ref_length=self.ref_length() or 1.0,
        )

    def _run(self, foam: Optional[flow.Foam]) -> None:
        report: Optional[Report] = None
        try:
            bodies = self.sim.chosen_bodies()
            mesh = self.tab.mesh_for(bodies)
            if mesh is None:
                raise flow.RunFailed("The simulation does not have any bodies in the air")
            if not self.sim.computed:
                d = self.sim.direction()
                self.sim.computed = {
                    "area": flow.frontal_area(mesh, d) * 1e-6,
                    "length": flow.length_along(mesh, d) * 1e-3,
                }
            setup = self.setup()
            rid = new_id("r")
            folder = os.path.join("reports", rid)
            # the case where OpenFOAM can work: not the data folder when its
            # path has a space, as in Application Support
            from common import DATA

            case_dir = flow.case_folder(os.path.join(DATA, folder, "case"), rid)
            if REPLAY:
                rec = self.tab.ext.recording_for(mesh, self.inside_of_others())
                if rec is None:
                    raise flow.RunFailed(
                        "There is no recorded run of this part to play (replay mode)")
                results = recording.replay(rec, self._event, self.cancel,
                                           pause_at=self.tab.ext.pause_at)
            elif RECORD_TO:
                results = recording.record(
                    RECORD_TO, foam, setup, mesh, case_dir, self._event, self.cancel,
                    note=self.tab.part.get("label", ""),
                )
            else:
                results = flow.Run(foam, setup, mesh, case_dir, self._event, self.cancel,
                                   processors=self.processors,
                                   max_iterations=self.max_iterations).run()
            report = Report(rid, stamp(now()), folder,
                            self.summary_of(results, mesh, bodies))
            os.makedirs(report.path(), exist_ok=True)
            store.save(results, report.path())
            report.keep(results)
            store.save_mesh(mesh, report.path())
            report.keep_mesh(mesh)
            # the case is hundreds of megabytes split across the cores; the
            # results are what is kept (or the user's Keep, or
            # CAD_FLOW_KEEP_CASE=1)
            if not self.keep_case and os.environ.get("CAD_FLOW_KEEP_CASE") != "1":
                shutil.rmtree(case_dir, ignore_errors=True)
            with self.tab.lock:
                self.reports.insert(0, report)
                self.status = "idle"
        except flow.Cancelled:
            with self.tab.lock:
                self.status = "idle"
                self.error = None
                self.stopped = True
                self.progress = {}
        except flow.RunFailed as e:
            with self.tab.lock:
                self.status = "idle"
                self.error = e.message
                self.log = e.log_path
        except Exception:  # a bug: say so, keep the extension alive
            log = fault_log()
            with self.tab.lock:
                self.status = "idle"
                self.error = FAULT
                self.log = log
        self.tab.run_finished(self, report)

    def summary_of(self, r: flow.Results, mesh: Any, bodies: List[str]) -> dict:
        hist = r.history or {}
        res = r.residuals or {}
        return {
            "coefficients": dict(r.coefficients),
            "forces": dict(r.forces),
            "reynolds": r.reynolds,
            "cells": r.cells,
            "iterations": r.iterations,
            "converged": r.converged,
            "elapsed": r.elapsed,
            "processors": (getattr(r, "engine", None) or {}).get("processors")
            or self.run_processors,
            # the shape of the part that ran, not today's: the part can
            # change while it runs
            "shape": shape_of(mesh),
            "setup": {"side": getattr(self.sim, "side", None) or getattr(self.sim, "nose", None),
                      "direction": self.sim.direction(), "speed": self.speed,
                      "fluid": self.sim.fluid(), "ground": self.sim.ground(), "mesh": self.level,
                      "bodies": bodies},
            "ref_area": self.ref_area(),
            "ref_length": self.ref_length(),
            "history": {k: thin(list(v)) for k, v in hist.items()},
            "residuals": {k: thin(list(v)) for k, v in res.items()},
            "by_body": list(r.by_body or []),
        }

    # -- the right pane while it runs -----------------------------------------

    def running_panel(self) -> dict:
        p = self.progress
        stage = p.get("stage") or "mesh"
        order = ["mesh", "solve", "sample"]
        here = order.index(stage) if stage in order else 0
        elapsed = time.monotonic() - self.started

        def state(i: int) -> str:
            return "done" if i < here else ("running" if i == here else "waiting")

        def took(st: str) -> Optional[str]:
            t = self.stage_times.get(st)
            return None if (t is None or REPLAY) else minutes(t)

        mesh_detail = []
        if self.cells:
            mesh_detail.append("%s cells" % format(self.cells, ","))
        if took("mesh"):
            mesh_detail.append(took("mesh"))
        solve_detail = None
        if here == 1 and p.get("iteration"):
            solve_detail = "step %d" % p["iteration"]
        elif here > 1 and self.live["iteration"]:
            solve_detail = "%d steps" % self.live["iteration"][-1]
        steps = [
            {"label": "Mesh around the part", "detail": " · ".join(mesh_detail) or None,
             "state": state(0)},
            {"label": "Solve the flow", "detail": solve_detail, "state": state(1)},
            {"label": "Read the results", "state": state(2)},
        ]
        detail = []
        if p.get("iteration"):
            detail.append("Step %d" % p["iteration"])
        if not REPLAY:
            detail.append(minutes(elapsed))
        cores = self.processors or default_processors(4)
        sub = ["%s" % self.level_label(), "%d cores" % cores]
        if self.started_at:
            sub.insert(0, "Started %s" % self.started_at[-5:])
        left = self.time_left()
        if left:
            sub.append(left)
        sections: List[dict] = [
            {"controls": [
                {"type": "progress", "label": p.get("message") or "Running",
                 "fraction": p.get("fraction"), "detail": " · ".join(detail) or None},
                {"type": "steps", "steps": steps},
            ]},
        ]
        sections.extend(self.charts(self.live, self.live_res, running=True))
        return {"node": self.id, "title": "%s · running" % self.name,
                "subtitle": "%s · %s" % (self.sim.name, " · ".join(sub)), "icon": "flow",
                "actions": [{"action": "stop", "label": "Stop", "icon": "stop"}],
                "sections": sections}

    def time_left(self) -> Optional[str]:
        f = self.progress.get("fraction") or 0.0
        if REPLAY or f < 0.05 or self.status != "running":
            return None
        elapsed = time.monotonic() - self.started
        return "%s left" % minutes(elapsed * (1.0 - f) / f)

    # -- a report (the right pane) ---------------------------------------------

    def report_panel(self, r: Report, shown: Optional[str] = None) -> dict:
        """The report in the right pane; ``shown``: the plot showing (its
        sections say "In the view")."""
        s = r.summary
        c = s.get("coefficients") or {}
        f = s.get("forces") or {}
        setup = s.get("setup") or {}
        area = s.get("ref_area") or 0.0
        flow_on = plots.settings(r, "flow")
        sections: List[dict] = [
            plots.section(self.pressure_section(r), r.id, "flow", shown, bool(flow_on["pressure"])),
            plots.section(self.streamlines_section(r), r.id, "flow", shown, bool(flow_on["streamlines"])),
        ]
        cards = [
            {"label": "Drag", "value": fmt(f.get("drag", 0.0)), "unit": "N"},
            {"label": "Lift", "value": fmt(f.get("lift", 0.0)), "unit": "N"},
        ]
        if f.get("drag"):
            cards.append({"label": "Lift / drag", "value": fmt(f.get("lift", 0.0) / f["drag"], 2)})
        rows = [
            {"label": "Drag coefficient", "value": fmt(c.get("Cd", 0.0)), "strong": True,
             "tip": "Cd: the drag divided by the dynamic pressure and the reference area"},
            {"label": "Lift coefficient", "value": fmt(c.get("Cl", 0.0), 2), "strong": True,
             "tip": "Cl: up is positive"},
            {"label": "Side force coefficient", "value": fmt(c.get("Cs", 0.0), 2),
             "tip": "Cs: to the right, looking downstream"},
        ]
        if area:
            rows.append({"label": "Drag area", "value": fmt(c.get("Cd", 0.0) * area), "unit": "m²",
                         "tip": "CdA: the drag coefficient times the reference area"})
        side = {"+y": "front", "-y": "back", "+x": "left", "-x": "right"}.get(
            direction_in(r), "front")
        on = "On the frontal area, %s m²" % fmt(area, 3) if area else "On the reference area"
        on += " · %g m/s %s from the %s" % (round(float(setup.get("speed") or 0.0), 1),
                                              setup.get("fluid") or "air", side)
        sections.append(plots.section({"title": "Forces", "controls": [
            {"type": "cards", "cards": cards}, {"type": "values", "rows": rows},
            {"type": "note", "tone": "muted", "text": on}]}, r.id, "forces", shown))
        by_body = s.get("by_body") or []
        if len(by_body) > 1:
            ranked = sorted(by_body, key=lambda b: -abs(b.get("drag", 0.0)))
            sections.append(plots.section({"title": "Drag by Body", "controls": [{"type": "bars", "rows": [
                {"label": b.get("body", ""), "value": abs(b.get("drag", 0.0)),
                 "text": "%s N" % fmt(b.get("drag", 0.0))} for b in ranked]}]}, r.id, "by_body", shown))
        hist = s.get("history") or {}
        sections.extend(self.charts(hist, s.get("residuals") or {}, running=False))
        cores = s.get("processors")
        run_rows = [
            {"label": "Cells", "value": format(int(s.get("cells", 0)), ",")},
            {"label": "Reynolds number", "value": big(s.get("reynolds", 0.0), 2)},
            {"label": "Steps", "value": str(s.get("iterations", 0))},
            {"label": "Time", "value": minutes(s.get("elapsed", 0)) +
             (" on %d cores" % cores if cores else "")},
        ]
        run = [{"type": "values", "rows": run_rows}]
        if not s.get("converged", True):
            run.append({"type": "note", "tone": "warning",
                        "text": ("Drag and lift had not settled when the run stopped, so "
                                 "they are rough. Try a finer mesh.")})
        sections.append({"title": "The run", "controls": run})
        sections.append(self.curves(s))
        return {"node": r.id, "title": "Report · %s" % when_long(r.when) if not r.name else r.name,
                "subtitle": "%s · %s" % (self.sim.name, self.name), "icon": "report",
                "actions": [
                    {"action": "compare", "label": "Compare…", "disabled": True,
                     "tip": "Not supported yet"},
                    {"action": "export", "label": "Export", "icon": "export", "size": "small",
                     "disabled": True, "tip": "Not supported yet"},
                ],
                "sections": sections}

    def pressure_section(self, r: Report) -> dict:
        """Where the part is pushed and pulled hardest (the Flow plot's,
        PlotsTunnelOne), once its pressure has been put on it."""
        lo, hi = self.cp_range(r)
        controls: List[dict] = []
        ends = getattr(r, "pressure_ends", None)
        if r.results is None:
            controls.append({"type": "note", "tone": "muted",
                             "text": ("The pressure from this run is not on this "
                                      "computer. Run it again to see it.")})
            return {"title": "Pressure", "controls": controls}
        if ends:
            controls.append({"type": "values", "rows": [
                {"label": "Pushed hardest: %s" % ends["push"][1], "value": fmt(ends["push"][0], 2),
                 "tip": ("The highest pressure coefficient on the part. It is 1 where "
                         "the air stops against the part.")},
                {"label": "Pulled hardest: %s" % ends["pull"][1], "value": fmt(ends["pull"][0], 2),
                 "tip": "The lowest pressure coefficient on the part, where the air is fastest"}]})
        controls.append({"type": "note", "tone": "muted",
                         "text": "Pressure coefficient on the part, %s to %s" % (fmt(lo, 2), fmt(hi, 2))})
        return {"title": "Pressure", "controls": controls}

    def streamlines_section(self, r: Report) -> dict:
        """How the report's streamlines are drawn and where the air runs
        fastest along them (the Flow plot's, PlotsTunnelOne)."""
        why = self.why_no_seeds(r)
        if why:
            return {"title": "Streamlines", "controls": [{"type": "note", "tone": "muted", "text": why}]}
        st = self.lines_of(r)
        rows = [
            {"label": "Lines", "value": str(st["count"])},
            {"label": "Starting", "value": "near the part" if st["seeding"] == "part" else "on a line"},
            {"label": "Coloured by", "value": "pressure" if st["colour"] == "pressure" else "speed"},
        ]
        fast = self.fastest_air(r)
        if fast is not None:
            rows.append({"label": "Fastest air: %s" % fast[1], "value": fmt(fast[0], 3), "unit": "m/s",
                         "tip": "The highest speed of the air along the lines"})
        return {"title": "Streamlines", "controls": [
            {"type": "values", "rows": rows},
            {"type": "note", "tone": "muted",
             "text": ("The lines use the saved flow, so you can move their start points "
                      "without running it again")}]}

    def note_pressure(self, r: Report, mesh: Any, cp: Any) -> None:
        """Keeps where the part is pushed and pulled hardest, in words
        (``pressure_section``): each end's coefficient and the body it is
        on, and where on it."""
        if not len(cp):
            return
        hi = max(range(len(cp)), key=cp.__getitem__)
        lo = min(range(len(cp)), key=cp.__getitem__)
        r.pressure_ends = {"push": (float(cp[hi]), self.where_on(r, mesh, hi)),
                           "pull": (float(cp[lo]), self.where_on(r, mesh, lo))}

    def where_on(self, r: Report, mesh: Any, vertex: int) -> str:
        """Where a point of the part's mesh is, in words: its body, and
        the front or back of it along the air, or over or under it."""
        owner = getattr(mesh, "_vertex_body", None)
        if owner is None or len(owner) != len(mesh.positions) // 3:
            owner = [0] * (len(mesh.positions) // 3)
            tri = mesh.triangles
            for t, b in enumerate(mesh.body_of_triangle):
                for k in range(3):
                    owner[tri[3 * t + k]] = b
            mesh._vertex_body = owner
        b = owner[vertex]
        name = mesh.bodies[b] if b < len(mesh.bodies) else "the part"
        pos = mesh.positions
        along = self.flow_axis(r)
        idx = [i for i in range(len(owner)) if owner[i] == b]
        proj = [sum(pos[3 * i + k] * along[k] for k in range(3)) for i in idx]
        lo, hi = min(proj), max(proj)
        here = sum(pos[3 * vertex + k] * along[k] for k in range(3))
        f = (here - lo) / (hi - lo) if hi > lo else 0.5
        if f < 0.25:
            return "the front of %s" % name
        if f > 0.75:
            return "the back of %s" % name
        zs = [pos[3 * i + 2] for i in idx]
        mid = 0.5 * (min(zs) + max(zs))
        return "%s %s" % ("over" if pos[3 * vertex + 2] >= mid else "under", name)

    def fastest_air(self, r: Report) -> Optional[Tuple[float, str]]:
        """The fastest the air runs along the lines last traced for the
        report, and near which body; None before they are traced."""
        traced = self.traced
        if traced is None or traced[0][0] != r.id or not traced[1]:
            return None
        best, at = -1.0, None
        for line in traced[1]:
            for i, v in enumerate(line.speed):
                if v > best:
                    best, at = float(v), line.positions[3 * i:3 * i + 3]
        if at is None:
            return None
        if self.stale(r):
            mesh = r.mesh
        else:
            mesh = self.tab.meshes.get((self.tab.revision(), tuple(sorted(self.report_bodies(r)))))
        if mesh is None:
            return best, "near the part"
        pos = mesh.positions
        n = len(pos) // 3
        step = max(1, n // 20000)
        near = min(range(0, n, step),
                   key=lambda i: (pos[3 * i] - at[0]) ** 2 + (pos[3 * i + 1] - at[1]) ** 2 + (pos[3 * i + 2] - at[2]) ** 2)
        words = self.where_on(r, mesh, near)
        if words.startswith("the "):
            words = "by " + words
        return best, words

    def charts(self, hist: dict, res: dict, running: bool) -> List[dict]:
        out = []
        its = hist.get("iteration") or []
        if its:
            series = []
            for k, label in (("Cd", "Drag coefficient"), ("Cl", "Lift coefficient")):
                ys = hist.get(k) or []
                pts = [[float(x), float(y)] for x, y in zip(its, ys) if y is not None]
                if pts:
                    series.append({"label": label, "points": thin(pts, 300)})
            out.append({"title": "Drag and lift as they settled" if not running
                        else "Drag and lift so far", "controls": [{
                            "type": "chart", "id": "coefficients", "x_label": "Step",
                            "series": series}]})
        rits = res.get("iteration") or []
        if rits:
            series = []
            for k, label in (("p", "Pressure"), ("Ux", "Air speed"), ("k", "Turbulence"),
                             ("omega", "Dissipation")):
                ys = res.get(k) or []
                pts = [[float(x), float(y)] for x, y in zip(rits, ys) if y]
                if pts:
                    series.append({"label": label, "points": thin(pts, 300)})
            out.append({"title": "Settling", "controls": [{
                "type": "chart", "id": "residuals", "log_y": True, "x_label": "Step",
                "y_label": "change per step", "series": series}]})
        return out

    def curves(self, s: dict) -> dict:
        """Drag and the power to overcome it at other speeds, from the drag
        area: aerodynamic curves (the coefficient taken as the
        same at every speed, which holds while the flow does not change its
        nature)."""
        c = s.get("coefficients", {})
        area = s.get("ref_area") or 0.0
        setup = s.get("setup") or {}
        speed = float(setup.get("speed") or self.speed)
        rho = RHO.get(setup.get("fluid") or "air", 1.225)
        cda = c.get("Cd", 0.0) * area
        top = 2.0 * speed
        pts = [[top * i / 40.0, 0.5 * rho * (top * i / 40.0) ** 2 * cda] for i in range(41)]
        drag = 0.5 * rho * speed * speed * cda
        return {"title": "Drag at other speeds", "controls": [
            {"type": "chart", "id": "drag-speed", "x_label": "Speed, 0 to %s m/s" % fmt(top, 2),
             "y_label": "N", "series": [{"label": "Drag", "points": pts}]},
            {"type": "values", "rows": [
                {"label": "Power against drag", "value": fmt(drag * speed), "unit": "W",
                 "tip": "Drag times speed, at %s m/s" % fmt(speed, 3)},
            ]},
        ]}

    def inside_of_others(self) -> List[str]:
        """The names of the solids inside another: a recording with or
        without them is the same run (replays only)."""
        try:
            self.tab.find_inside()
        except Exception as e:  # a replay still tries the bodies as they are
            print("flow: inside: %s" % e, file=sys.stderr)
        part = self.tab.part
        return [b.get("name") or b["id"] for b in part.get("bodies", []) if b["id"] in self.tab.inside]

    # -- a report's freshness -------------------------------------------------

    def report_bodies(self, r: Report) -> List[str]:
        bodies = (r.summary.get("setup") or {}).get("bodies")
        if bodies is None:  # a first Flow Study's: every solid
            return [b["id"] for b in solids(self.tab.part)]
        return list(bodies)

    def stale(self, r: Report) -> bool:
        """The part changed since this report's run (the bodies it ran
        on). Where today's bodies cannot be had (gone), a run that kept
        its part counts it changed: it draws on its own."""
        shape = r.summary.get("shape")
        if not shape:
            return False
        now_shape = self.tab.shape_for(self.report_bodies(r))
        if now_shape is None:
            return r.mesh is not None
        return not same_shape(shape, now_shape)

    def draws_kept(self, r: Report) -> bool:
        """The report draws on the part its run kept, today's hidden: the
        part has changed since, and the run kept it as it was."""
        return self.stale(r) and r.mesh is not None

    def drawable(self, r: Report) -> bool:
        """The report's layers have a part to go on: today's, still the
        run's, or the one the run kept."""
        return not self.stale(r) or r.mesh is not None

    def mesh_of(self, r: Report) -> Optional[flow.PartMesh]:
        """The part the report's layers are drawn on: today's while it is
        the run's, else the one the run kept (None for a run from before
        runs kept it)."""
        if self.stale(r):
            return r.mesh
        return self.tab.mesh_or_none(self.report_bodies(r))

    def kept_part_shows(self, r: Report, key: Optional[str]) -> bool:
        """The run's own part is drawn, plain: the report draws on it and
        the plot showing does not cover it in colours of its own (Drag by
        Body, the pressure)."""
        if not self.draws_kept(r) or key == "by_body":
            return False
        res = r.results
        covered = (key == "flow" and res is not None and len(res.surface.cp)
                   and plots.settings(r, "flow")["pressure"])
        return not covered

    # -- streamlines ------------------------------------------------------------

    def flow_axis(self, r: Report) -> Tuple[float, float, float]:
        res = r.results
        d = (res.setup or {}).get("direction") if res is not None else None
        return AXES.get(d or direction_in(r), AXES[self.sim.direction()])

    def can_seed(self, r: Report) -> bool:
        """Streamlines can be placed: the run kept its flow."""
        return r.results is not None and r.results.flow is not None and self.drawable(r)

    def box(self, r: Report) -> Optional[List[List[float]]]:
        """The seed box (part frame, mm): the user's, or round the part."""
        if self.lines_of(r)["box"]:
            return self.lines_of(r)["box"]
        mesh = self.mesh_of(r)
        if mesh is None:
            return None
        lo, hi = seeds.default_box(mesh)
        return [lo, hi]

    def line(self, r: Report) -> Optional[List[List[float]]]:
        """The seed line (part frame, mm): the user's, or across the part."""
        if self.lines_of(r)["line"]:
            return self.lines_of(r)["line"]
        mesh = self.mesh_of(r)
        if mesh is None:
            return None
        a, b = seeds.default_rake(mesh, self.flow_axis(r))
        return [a, b]

    def drag_seed(self, r: Report, value: Any) -> None:
        """A handle of the report's seeds dragged (``{handle, at, done}``,
        part frame, mm): a face of the box, an end of the line, or its
        middle."""
        st = self.lines_of(r)
        if not isinstance(value, dict) or not self.can_seed(r):
            raise wire.RpcError("There is nothing that can be moved here")
        h = value.get("handle")
        at = value.get("at")
        if not (isinstance(at, list) and len(at) == 3):
            raise wire.RpcError("A handle needs a place")
        at = [float(v) for v in at]
        if st["seeding"] == "part":
            box = self.box(r)
            if box is None:
                return
            lo, hi = list(box[0]), list(box[1])
            faces = dict((k, (axis, end)) for k, axis, end, _ in BOX_FACES)
            if h not in faces:
                raise wire.RpcError("The box does not have a handle called %s" % h)
            axis, end = faces[h]
            size = max(hi[i] - lo[i] for i in range(3))
            least = 0.02 * size
            if end == 0:
                lo[axis] = min(at[axis], hi[axis] - least)
            else:
                hi[axis] = max(at[axis], lo[axis] + least)
            st["box"] = [lo, hi]
        else:
            line = self.line(r)
            if line is None:
                return
            a, b = list(line[0]), list(line[1])
            # the line stays across the flow, where it was along it
            k = 0 if abs(self.flow_axis(r)[0]) > 0.5 else 1
            station = a[k]
            if h == "a":
                a = at
            elif h == "b":
                b = at
            elif h == "mid":
                m = [0.5 * (a[i] + b[i]) for i in range(3)]
                a = [a[i] + at[i] - m[i] for i in range(3)]
                b = [b[i] + at[i] - m[i] for i in range(3)]
            else:
                raise wire.RpcError("The line does not have a handle called %s" % h)
            a[k] = b[k] = station
            st["line"] = [a, b]

    def seed_points(self, r: Report, mesh: Any) -> List[Tuple[float, float, float]]:
        f = r.results.flow if r.results else None
        if f is None:
            return []
        st = self.lines_of(r)
        if st["seeding"] == "line":
            line = self.line(r)
            return seeds.on_rake(line[0], line[1], st["count"]) if line else []
        box = self.box(r)
        if mesh is None or box is None:
            return []
        frame = f.frame
        h = f.lattices[0].spacing if f.lattices else 1.0

        def in_air(p) -> bool:
            c = frame.points_to_canonical(list(p), 1.0)
            s = f.sample(c[0], c[1], c[2])
            return s is not None and s[4] < 0.3

        key = (r.id, len(mesh.triangles))
        if self.seed_surface is None or self.seed_surface[0] != key:
            self.seed_surface = (key, seeds.Surface(mesh))
        return seeds.near_part(self.seed_surface[1], st["count"],
                               (SEED_OFFSET[0] * h, SEED_OFFSET[1] * h), (box[0], box[1]), in_air)

    def streamlines(self, r: Report) -> Tuple[Any, list]:
        """The lines from the seeds as they are now (cached), and what
        they were traced from."""
        mesh = self.mesh_of(r)
        st = self.lines_of(r)
        key = (r.id, st["seeding"],
               json.dumps(self.box(r) if st["seeding"] == "part" else self.line(r)),
               st["count"])
        if self.traced is not None and self.traced[0] == key:
            return self.traced
        region = seeds.region(mesh, self.flow_axis(r)) if mesh is not None else None
        lines = trace(r.results.flow, self.seed_points(r, mesh),
                      upstream=st["seeding"] == "part", region=region)
        self.traced = (key, lines)
        return self.traced

    def speed_range(self, r: Report) -> Tuple[float, float]:
        speed = float((r.summary.get("setup") or {}).get("speed") or self.speed)
        top = speed * 1.4
        if r.results is not None:
            peak = 0.0
            for sl in r.results.slices:
                if len(sl.speed):
                    peak = max(peak, max(sl.speed))
            if peak > 0:
                top = peak
        return (0.0, float(fmt(top, 2)))

    def stream_range(self, r: Report) -> Tuple[float, float]:
        """The first format's streamlines' speeds, the 2nd to 98th
        percentile: most of the air near the part moves at about the free
        stream, so a range from zero would paint them all one colour."""
        speed = float((r.summary.get("setup") or {}).get("speed") or self.speed)
        res = r.results
        speeds: List[float] = []
        if res is not None:
            for line in res.streamlines:
                speeds.extend(line.speed[::4])
        if len(speeds) < 10:
            return (0.5 * speed, 1.3 * speed)
        speeds.sort()
        lo = speeds[int(0.02 * (len(speeds) - 1))]
        hi = speeds[int(0.98 * (len(speeds) - 1))]
        if hi - lo < 0.05 * speed:
            lo, hi = lo - 0.05 * speed, hi + 0.05 * speed
        return (float(fmt(lo, 2)), float(fmt(hi, 2)))

    # -- layers ---------------------------------------------------------------

    # every layer a tunnel's report draws, one plot's or another's
    LAYERS = ("kept_part", "pressure", "slice", "streamlines", "tunnel", "seeds", "force_drag",
              "force_lift", "force_marks", "by_body")

    def layer_meta(self, r: Report, key: Optional[str]) -> List[dict]:
        """The layers of the plot showing (``key``), as the view lists
        them, over the part the run kept where the report draws on it
        (``kept_part_shows``)."""
        kept = [{"id": "kept_part", "label": "The part as it ran", "visible": True}] \
            if self.kept_part_shows(r, key) else []
        return kept + self.plot_layers(r, key)

    def plot_layers(self, r: Report, key: Optional[str]) -> List[dict]:
        """The plot's own layers: the Flow plot's pressure, slice,
        streamlines (with the seeds' handles) and tunnel, as its switches
        say; Forces' arrows; Drag by Body's colours."""
        if key == "forces":
            return self.forces_meta(r)
        if key == "by_body":
            hi = max([abs(b.get("drag", 0.0)) for b in r.summary.get("by_body") or []] or [1.0])
            return [{"id": "by_body", "label": "Drag by body", "visible": True,
                     "legend": {"title": "Drag by body", "unit": "N", "min": 0.0, "max": float(fmt(hi, 3)),
                                "palette": "sequential"}}]
        if key != "flow":
            return []
        show = plots.settings(r, "flow")
        lo, hi = self.speed_range(r)
        speed_legend = {"title": "Speed", "unit": "m/s", "min": lo, "max": hi, "palette": "sequential"}
        cp_lo, cp_hi = self.cp_range(r)
        cp_legend = {"title": "Pressure coefficient", "unit": "", "min": cp_lo, "max": cp_hi,
                     "palette": "diverging"}
        seedable = self.can_seed(r)
        colour = self.lines_of(r)["colour"]
        if seedable and colour == "pressure":
            # off the part the pressure is a fraction of what it is on it:
            # on the part's range the lines would all be the free stream's
            # grey; half of it shows where the air is pushed and pulled
            stream_legend = dict(cp_legend, title="Pressure along the streamlines",
                                 min=LINE_CP_RANGE[0], max=LINE_CP_RANGE[1])
        elif seedable:
            # about the free stream, half as fast to half as fast again
            u = float((r.summary.get("setup") or {}).get("speed") or self.speed)
            stream_legend = dict(speed_legend, title="Speed along the streamlines",
                                 min=float(fmt(0.5 * u, 2)), max=float(fmt(1.5 * u, 2)))
        else:
            slo, shi = self.stream_range(r)
            stream_legend = {"title": "Speed along the streamlines", "unit": "m/s", "min": slo,
                             "max": shi, "palette": "sequential"}
        # the legends stack from the corner in this order: the lines'
        # first, the pressure on the part over them (PlotsTunnelOne)
        layers = [
            {"id": "tunnel", "label": "Wind tunnel", "visible": bool(show["tunnel"])},
            {"id": "streamlines", "label": "Streamlines", "visible": bool(show["streamlines"]),
             "legend": stream_legend},
            {"id": "slice", "label": "Slice", "visible": bool(show["slice"]), "legend": speed_legend},
            {"id": "pressure", "label": "Pressure", "visible": bool(show["pressure"]),
             "legend": cp_legend},
        ]
        if show["streamlines"] and seedable:
            layers.append(self.seeds_meta(r))
        return layers

    def seeds_meta(self, r: Report) -> dict:
        """The seeds' outline and the handles that move them."""
        handles = []
        if self.lines_of(r)["seeding"] == "part":
            box = self.box(r)
            if box:
                lo, hi = box
                c = [0.5 * (lo[i] + hi[i]) for i in range(3)]
                for k, axis, end, name in BOX_FACES:
                    at = list(c)
                    at[axis] = (lo, hi)[end][axis]
                    along = [0.0, 0.0, 0.0]
                    along[axis] = 1.0
                    handles.append({"id": k, "at": at, "along": along,
                                    "tip": ("Drag the %s of the box. The lines start "
                                            "near the part, inside the box.") % name})
        else:
            line = self.line(r)
            if line:
                a, b = line
                normal = list(self.flow_axis(r))
                m = [0.5 * (a[i] + b[i]) for i in range(3)]
                handles = [
                    {"id": "a", "at": a, "plane": normal, "tip": "Drag the seed line's end"},
                    {"id": "b", "at": b, "plane": normal, "tip": "Drag the seed line's end"},
                    {"id": "mid", "at": m, "plane": normal, "tip": "Drag the seed line"},
                ]
        return {"id": "seeds", "label": "Seeds", "visible": True, "handles": handles,
                "input": "seeds"}

    # -- Forces and Drag by Body -------------------------------

    def forces_at(self, r: Report) -> Optional[dict]:
        """Where Forces draws: the middle of the part, drag along the air
        and lift up from it, the larger a third of the part's size (part
        frame, mm); None without the part's box."""
        bbox = box_of(r.mesh) if self.draws_kept(r) else self.tab.part.get("bbox")
        if not bbox:
            return None
        f = r.summary.get("forces") or {}
        drag, lift = float(f.get("drag", 0.0)), float(f.get("lift", 0.0))
        most = max(abs(drag), abs(lift), 1e-9)
        size = max(bbox[1][i] - bbox[0][i] for i in range(3)) or 1.0
        c = [(bbox[0][i] + bbox[1][i]) / 2 for i in range(3)]
        along = self.flow_axis(r)
        reach = 0.33 * size
        tip_d = [c[i] + along[i] * reach * abs(drag) / most for i in range(3)]
        tip_l = [c[0], c[1], c[2] + reach * (lift / most)]
        return {"centre": c, "drag": (drag, tip_d), "lift": (lift, tip_l)}

    def forces_meta(self, r: Report) -> List[dict]:
        at = self.forces_at(r)
        if at is None:
            return []
        drag, tip_d = at["drag"]
        lift, tip_l = at["lift"]
        return [
            {"id": "force_drag", "label": "Drag", "visible": True, "tone": "warning", "over": True},
            {"id": "force_lift", "label": "Lift", "visible": True, "tone": "good", "over": True},
            {"id": "force_marks", "label": "Forces", "visible": True, "marks": [
                {"id": "drag", "at": tip_d, "symbol": "dot", "tone": "warning", "label": "Drag %s N" % fmt(drag)},
                {"id": "lift", "at": tip_l, "symbol": "dot", "tone": "good", "label": "Lift %s N" % fmt(lift)}]},
        ]

    def send_forces(self, r: Report, sent: Dict[str, Any]) -> None:
        at = self.forces_at(r)
        if at is None:
            return
        for lid, (_, tip) in (("force_drag", at["drag"]), ("force_lift", at["lift"])):
            key = (r.id, tuple(at["centre"]), tuple(tip))
            if sent.get(lid) != key:
                self.tab.layer({"id": lid, "kind": "arrow", "from": at["centre"], "to": tip})
                sent[lid] = key

    def send_by_body(self, r: Report, sent: Dict[str, Any]) -> None:
        """The report's bodies, each coloured by its drag."""
        tab = self.tab
        bodies = self.report_bodies(r)
        key = (r.id, tuple(bodies), "kept" if self.stale(r) else tab.revision())
        if sent.get("by_body") == key:
            return
        mesh = self.mesh_of(r)
        if mesh is None:
            return
        drag = {b.get("body"): abs(float(b.get("drag", 0.0))) for b in r.summary.get("by_body") or []}
        per_body = [drag.get(name, 0.0) for name in mesh.bodies]
        values = array("f", [0.0] * (len(mesh.positions) // 3))
        tri = mesh.triangles
        for t, owner in enumerate(mesh.body_of_triangle):
            v = per_body[owner] if owner < len(per_body) else 0.0
            for k in range(3):
                values[tri[3 * t + k]] = v
        tab.layer({"id": "by_body", "kind": "surface"}, [
            ("positions", "f32", 3, array("f", mesh.positions)),
            ("triangles", "u32", 3, array("I", mesh.triangles)),
            ("values", "f32", 1, values),
        ])
        sent["by_body"] = key

    # -- sending ----------------------------------------------------------------

    def send_layers(self, r: Report, key: Optional[str], sent: Dict[str, Any]) -> None:
        """Sends the layers of the plot showing that changed (`sent`: what
        each layer was last sent from); clears the others."""
        tab = self.tab
        keep = set()
        res = r.results
        if key == "forces":
            self.send_forces(r, sent)
            keep = {"force_drag", "force_lift"}
        elif key == "by_body" and self.drawable(r):
            self.send_by_body(r, sent)
            keep = {"by_body"}
        elif key == "flow" and res is not None and self.drawable(r):
            keep = self.send_flow(r, sent)
        if self.kept_part_shows(r, key):
            self.send_kept_part(r, sent)
            keep.add("kept_part")
        for lid in self.LAYERS:
            if lid not in keep:
                tab.clear_layer(lid)

    def send_kept_part(self, r: Report, sent: Dict[str, Any]) -> None:
        """The part the run kept, in the part's own colour, its edges
        kept sharp (``common.creased``)."""
        if sent.get("kept_part") == r.id:
            return
        pos, tri = creased(r.mesh)
        self.tab.layer({"id": "kept_part", "kind": "surface"}, [
            ("positions", "f32", 3, pos),
            ("triangles", "u32", 3, tri),
        ])
        sent["kept_part"] = r.id

    def send_flow(self, r: Report, sent: Dict[str, Any]) -> set:
        """The Flow plot's layers: the pressure on the part, a slice, the
        streamlines and their seeds, the tunnel, as its switches say."""
        tab = self.tab
        show = plots.settings(r, "flow")
        res = r.results
        keep = set()
        if res.tunnel:
            if sent.get("tunnel") != r.id:
                tab.layer({"id": "tunnel", "kind": "box", "min": res.tunnel["min"],
                           "max": res.tunnel["max"]})
                sent["tunnel"] = r.id
            keep.add("tunnel")
        bodies = self.report_bodies(r)
        if show["pressure"]:
            pkey = (r.id, tuple(bodies), "kept" if self.stale(r) else tab.revision())
            if sent.get("pressure") != pkey:
                mesh = self.mesh_of(r)
                if mesh is not None and len(res.surface.cp):
                    cp = smooth(flow.map_to_vertices(res.surface, mesh), mesh.triangles)
                    tab.layer({"id": "pressure", "kind": "surface"}, [
                        ("positions", "f32", 3, array("f", mesh.positions)),
                        ("triangles", "u32", 3, array("I", mesh.triangles)),
                        ("values", "f32", 1, array("f", cp)),
                    ])
                    sent["pressure"] = pkey
                    self.note_pressure(r, mesh, cp)
            keep.add("pressure")
        n = len(res.slices)
        if show["slice"] and n:
            i = min(int(show.get("slice_index") or 0), n - 1)
            if sent.get("slice") != (r.id, i):
                sl = res.slices[i]
                tab.layer({"id": "slice", "kind": "surface"}, [
                    ("positions", "f32", 3, array("f", sl.positions)),
                    ("triangles", "u32", 3, array("I", sl.triangles)),
                    ("values", "f32", 1, array("f", sl.speed)),
                ])
                sent["slice"] = (r.id, i)
            keep.add("slice")
        if not show["streamlines"]:
            return keep
        keep.add("streamlines")
        colour = self.lines_of(r)["colour"]
        if self.can_seed(r):
            # the lines first, then the seeds: the box or the line never
            # shows ahead of its lines
            key, lines = self.streamlines(r)
            self.send_seeds(r, sent)
            keep.add("seeds")
            lkey = (key, colour)
            if sent.get("streamlines") != lkey:
                pos = array("f")
                counts = array("I")
                values = array("f")
                for line in lines:
                    k = line.count
                    if k < 2:
                        continue
                    pos.extend(line.positions)
                    values.extend(line.cp if colour == "pressure" else line.speed)
                    counts.append(k)
                if counts:
                    tab.layer({"id": "streamlines", "kind": "lines"}, [
                        ("positions", "f32", 3, pos),
                        ("counts", "u32", 1, counts),
                        ("values", "f32", 1, values),
                    ])
                else:
                    tab.layer({"id": "streamlines", "kind": "none"})
                sent["streamlines"] = lkey
        elif res.streamlines and sent.get("streamlines") != r.id:
            # a run of the first format: OpenFOAM's own lines, as they were
            pos = array("f")
            counts = array("I")
            speed = array("f")
            for line in res.streamlines:
                k = len(line.positions) // 3
                if k < 2:
                    continue
                pos.extend(array("f", line.positions))
                speed.extend(array("f", line.speed[:k]))
                counts.append(k)
            if counts:
                tab.layer({"id": "streamlines", "kind": "lines"}, [
                    ("positions", "f32", 3, pos),
                    ("counts", "u32", 1, counts),
                    ("values", "f32", 1, speed),
                ])
                sent["streamlines"] = r.id
        return keep

    def send_seeds(self, r: Report, sent: Dict[str, Any]) -> None:
        """The seed box's outline, or the seed line."""
        tab = self.tab
        if self.lines_of(r)["seeding"] == "part":
            box = self.box(r)
            if box is None:
                return
            key = ("box", json.dumps(box))
            if sent.get("seeds") != key:
                tab.layer({"id": "seeds", "kind": "box", "min": box[0], "max": box[1]})
                sent["seeds"] = key
        else:
            line = self.line(r)
            if line is None:
                return
            key = ("line", json.dumps(line))
            if sent.get("seeds") != key:
                tab.layer({"id": "seeds", "kind": "lines"}, [
                    ("positions", "f32", 3, array("f", line[0] + line[1])),
                    ("counts", "u32", 1, array("I", [2])),
                ])
                sent["seeds"] = key


def direction_in(r: Report) -> str:
    """The axis a report's air flowed along (a first Flow Study's says
    the side it came from)."""
    setup = r.summary.get("setup") or {}
    return setup.get("direction") or direction_of(setup.get("side") or "front")


def from_study(sim: Any, saved: dict) -> WindTunnel:
    """A first Flow Study's tab (protocol 1, mode `study`) as a Wind
    Tunnel: its setup, its streamlines, and its last run as one report
    whose fields are where the study kept them (``studies/<id>``)."""
    s = saved.get("setup") or {}
    st = saved.get("streamlines") or {}
    t = WindTunnel(sim, {
        "settings": {"speed": s.get("speed", 20.0), "mesh": s.get("mesh", "coarse"),
                     "area": s.get("area"), "length": s.get("length")},
        "streamlines": st,
    })
    summary = saved.get("summary")
    if summary:
        r = Report(saved.get("id") or new_id("r"), summary.get("when"),
                   os.path.join("studies", saved.get("id") or ""), summary)
        t.reports.append(r)
    return t
