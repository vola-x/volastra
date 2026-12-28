"""One Flow tab: a part's simulations as a tree (extension protocol 2).

The tree: simulations, their analyses (each with a Run button, its
progress while it runs), under each analysis its reports, newest first,
and under each report its plots (``plots.py``: one plot at a time). The selection decides the rest of the
view: a simulation's or an analysis's settings float in the view; a
report fills the right pane, and a plot of it (the report's row: its
first) draws in the view, its settings floating at the view's bottom
left, the report scrolled to its section; anything else selected hides
it. A running analysis shows its run in the right pane. The command bar
has a tab per kind of simulation with actions only: New Simulation, the
analyses that can be added to the selected one, Run and Stop.

Saved with the part (``View.state``): the simulations, their settings and
their reports' summaries with their plots' settings, the selection. A
part saved before plots kept what showed as the bar's toggles: its
reports start their plots so (``plots.from_bar``). A part saved with
first Flow Studies (protocol 1, a tab each) opens with each as a General
simulation with its Wind Tunnel and its last run as a report.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import sys
import threading
import time
from array import array
from typing import Any, Dict, List, Optional, Tuple

import flight_analysis
import flight_motion
import flight_tunnel
import flow
import inside
import mass
import plots
import sims
import tunnel
import wire
from common import AXES, REPLAY, fmt, le_bytes, shape_of, solids
from report import Report

# what the view draws of a Flight simulation's balance (``aircraft.view_layers``)
BALANCE_LAYERS = ("mean_chord", "cg_band", "cg_range", "cg_target", "neutral_tick", "balance")
# the palette's and the manifest's actions that were the bar's toggles
# before plots: each now selects its plot of the report showing, the Flow
# plot's switching its layer too
FLOW_LAYERS = ("pressure", "streamlines", "slice", "tunnel")
PLOT_ACTIONS = {"span": "span", "elevons": "trim", "balance": "balance", "geometry": "geometry"}
# the palette's Show commands in a refusal's title ("Unable to show the pressure")
SHOW_WORDS = {"pressure": "the pressure", "streamlines": "the streamlines", "slice": "a speed slice",
              "tunnel": "the wind tunnel", "span": "the lift along the span", "elevons": "the trim",
              "balance": "the balance", "geometry": "the wing's geometry"}
STATE_VERSION = 3
# How long a thread waits for another's ``part.mesh`` of the same bodies
# (s): as long as ``wire.Peer.call`` waits for an answer.
MESH_WAIT = 120.0


def revision_of(part: dict) -> int:
    return int((part or {}).get("revision", 0))


def body_names(part: dict) -> List[Tuple[Any, Any, Any]]:
    """Each body's id, name and kind: what a mesh and a role go by."""
    return [(b.get("id"), b.get("name"), b.get("kind")) for b in (part or {}).get("bodies", [])]


class FlowTab:
    def __init__(self, ext: Any, session: int, part: dict, saved: Any):
        self.ext = ext
        self.session = session
        self.part = part or {}
        self.lock = threading.RLock()
        self.sims: List[sims.Simulation] = []
        self.selected: Optional[str] = None
        self.counters: Dict[str, int] = {}
        # the part's mesh per set of bodies: (revision, bodies) -> mesh
        self.meshes: Dict[Tuple[int, Tuple[str, ...]], flow.PartMesh] = {}
        self.mesh_ids: Dict[Tuple[int, Tuple[str, ...]], List[str]] = {}
        # the meshes being asked for, so that threads wanting the same one
        # wait for its answer rather than ask again (``mesh_for``)
        self.mesh_lock = threading.Lock()
        self.fetching: Dict[Tuple[int, Tuple[str, ...]], threading.Event] = {}
        # each mesh's shape (``common.shape_of``: its area walks every
        # triangle, a third of a second on the flying wing), made once
        self.shapes: Dict[Tuple[int, Tuple[str, ...]], dict] = {}
        # the part's weight, as part.mass last said (flight simulations)
        self.mass: Optional[mass.PartMass] = None
        self.mass_error: Optional[str] = None
        self.weighing = False
        # how many times the part has changed (``mode.part``), and how many
        # it had when last weighed: it is weighed again only once it has
        # changed since
        self.changes = 0
        self.weighed_for: Optional[int] = None
        # solids inside another (a pod's camera): weight only in a flight
        self.inside: Dict[str, str] = {}  # body id -> the id of the body it is in
        self.inside_for: Optional[int] = None
        # geometry sent per layer id: what it was made from
        self.sent: Dict[str, Any] = {}
        self.last_sent = 0.0
        self.trailing: Optional[threading.Timer] = None
        # seeing how it flies
        self.motions = flight_motion.Motions(self, saved.get("motion") if isinstance(saved, dict) else None)
        self.load(saved)

    # -- saving ---------------------------------------------------------------

    def load(self, saved: Any) -> None:
        saved = saved if isinstance(saved, dict) else {}
        if saved.get("replaced"):
            # first Flow Studies, a tab each: a General simulation each
            for old in saved["replaced"]:
                state = old.get("state") if isinstance(old, dict) else None
                if isinstance(state, dict):
                    self.sims.append(self.from_study(state))
            if self.sims:
                self.selected = self.sims[0].id
            return
        if saved.get("setup") and not saved.get("simulations"):
            # a first Flow Study's state handed back as this tab's own
            self.sims.append(self.from_study(saved))
            self.selected = self.sims[0].id
            return
        # what showed before plots (the bar's toggles): the reports' plots
        # and the Flight simulations' CG and neutral point start so
        shown = dict(saved.get("show") or {})
        if "slice" in saved:
            shown["slice_index"] = saved["slice"]
        for d in saved.get("simulations") or []:
            if "balance" in shown and d.get("kind") == "flight":
                d = dict(d, settings=dict({"show_balance": bool(shown["balance"])}, **(d.get("settings") or {})))
            sim = sims.make(d.get("kind", "general"), self, d)
            for a in d.get("analyses") or []:
                kind = a.get("kind", tunnel.KIND)
                if kind == tunnel.KIND:
                    sim.analyses.append(self.make_tunnel(sim, a))
                elif kind == flight_analysis.KIND and sim.kind == "flight":
                    sim.analyses.append(flight_analysis.FlightAnalysis(sim, a))
            self.sims.append(sim)
        if shown:
            self.adopt_bar(shown)
        self.counters = {k: int(v) for k, v in (saved.get("counters") or {}).items()}
        self.selected = saved.get("selected")
        if not saved:
            # a new Flow tab starts with a General simulation and its tunnel
            self.new("general")
        if self.find(self.selected or "")[0] is None:
            self.selected = self.sims[0].id if self.sims else None

    def adopt_bar(self, shown: dict) -> None:
        """A tab saved before plots: each report's plots start as its bar's
        toggles showed it (``plots.from_bar``)."""
        for s in self.sims:
            for a in s.analyses:
                for r in a.reports:
                    if not r.plots:
                        r.plots = plots.from_bar(shown)

    @staticmethod
    def make_tunnel(sim: sims.Simulation, saved: Optional[dict] = None) -> tunnel.WindTunnel:
        """A Wind Tunnel for ``sim``: a Flight simulation's sweeps angles
        (``flight_tunnel``)."""
        if sim.kind == "flight":
            return flight_tunnel.SweepTunnel(sim, saved)
        return tunnel.WindTunnel(sim, saved)

    def flight_ready(self, sim: sims.Simulation) -> None:
        """A Flight simulation shown: the part weighed (once after each
        change, ``weigh``) and its wing cut and balanced (once per shape,
        nose and roles), each on a thread."""
        if sim.kind == "flight":
            self.weigh()
            sim.find_balance()

    def from_study(self, state: dict) -> sims.Simulation:
        s = state.get("setup") or {}
        sim = sims.GeneralSimulation(self, {"settings": {
            "side": s.get("side", "front"), "fluid": s.get("fluid", "air"),
            "ground": bool(s.get("ground", False)), "bodies": s.get("bodies")}})
        sim.name = self.next_name("general")
        sim.analyses.append(tunnel.from_study(sim, state))
        shown = state.get("shown") or {}
        for a in sim.analyses:
            for r in a.reports:
                r.plots = plots.from_bar(shown)
        return sim

    def state(self) -> dict:
        return {"version": STATE_VERSION, "simulations": [s.state() for s in self.sims],
                "selected": self.selected, "counters": dict(self.counters), "motion": self.motions.state()}

    def next_name(self, kind: str) -> str:
        n = self.counters.get(kind, 0) + 1
        taken = {s.name for s in self.sims}
        while "%s Simulation %03d" % (sims.TITLES[kind], n) in taken:
            n += 1
        self.counters[kind] = n
        return "%s Simulation %03d" % (sims.TITLES[kind], n)

    # -- the tree -------------------------------------------------------------

    def find(self, node: str) -> Tuple[Optional[sims.Simulation], Any, Optional[Report]]:
        """The simulation, analysis and report a node is or is in (a plot:
        its report's, ``find_plot``)."""
        rid, key = plots.split(node)
        if key is not None:
            sim, a, r = self.find(rid or "")
            if r is None or key not in [d[0] for d in a.plot_defs(r)]:
                return None, None, None
            return sim, a, r
        for s in self.sims:
            if s.id == node:
                return s, None, None
            for a in s.analyses:
                if a.id == node:
                    return s, a, None
                for r in a.reports:
                    if r.id == node:
                        return s, a, r
        return None, None, None

    def selection(self) -> Tuple[Optional[sims.Simulation], Any, Optional[Report]]:
        return self.find(self.selected or "")

    def shown_plot(self) -> Tuple[Any, Optional[Report], Optional[str]]:
        """The plot the view shows: the one selected, or a report's first
        when the report's row is; (analysis,
        report, its key). Anything else selected shows none."""
        sim, a, r = self.selection()
        if r is None:
            return None, None, None
        key = plots.split(self.selected)[1]
        if key is None:
            defs = a.plot_defs(r)
            key = defs[0][0] if defs else None
        return a, r, key

    def running(self) -> Optional[tunnel.WindTunnel]:
        for s in self.sims:
            for a in s.analyses:
                if a.status == "running":
                    return a
        return None

    # -- the verbs -------------------------------

    def select(self, node: str) -> None:
        sim, a, r = self.find(node)
        if sim is None:
            raise wire.RpcError("That item is no longer in the tree")
        self.selected = node
        sim.measure()
        self.flight_ready(sim)

    def new(self, kind: str) -> sims.Simulation:
        if kind not in sims.KINDS:
            raise wire.RpcError("Flow does not have %s simulations" % kind)
        sim = sims.make(kind, self)
        sim.name = self.next_name(kind)
        # its wind tunnel: what every kind of simulation can run today
        sim.analyses.append(self.make_tunnel(sim))
        self.sims.append(sim)
        self.selected = sim.id
        sim.measure()
        self.flight_ready(sim)
        return sim

    def add(self, kind: str, node: Optional[str]) -> None:
        sim = self.find(node or self.selected or "")[0]
        label = {flight_analysis.KIND: flight_analysis.TITLE, tunnel.KIND: tunnel.TITLE}.get(kind, "analysis")
        if sim is None:
            raise wire.Refusal("Unable to add a %s" % label, "Select a simulation to add it to.",
                               "Select a simulation in the tree, or make one with New Simulation.")
        if kind == flight_analysis.KIND and sim.kind != "flight":
            raise wire.Refusal("Unable to add a %s" % label,
                               ("A Flight Analysis can only be added to a Flight "
                                "simulation, and %s is a %s simulation.") % (sim.name, sims.TITLES.get(sim.kind, sim.kind)),
                               "Make a Flight simulation with New Simulation in the Flight tab, then add it there.")
        if kind == flight_analysis.KIND and sims.flight_analysis_addable():
            a: Any = flight_analysis.FlightAnalysis(sim)
            title = flight_analysis.TITLE
        elif kind == tunnel.KIND:
            a = self.make_tunnel(sim)
            title = tunnel.TITLE
        else:
            raise wire.Refusal("Unable to add a %s" % label, "That analysis is not supported yet.")
        names = {x.name for x in sim.analyses}
        n = 2
        while a.name in names:
            a.name = "%s %d" % (title, n)
            n += 1
        sim.analyses.append(a)
        self.selected = a.id

    def rename(self, node: str, label: str) -> None:
        label = " ".join((label or "").split())
        if not label:
            raise wire.RpcError("A name cannot be empty")
        if plots.split(node)[1] is not None:
            raise wire.RpcError("The name of a plot cannot be changed")
        sim, a, r = self.find(node)
        if r is not None:
            r.name = label
        elif a is not None:
            a.name = label
        elif sim is not None:
            sim.name = label
        else:
            raise wire.RpcError("That item is no longer in the tree")

    def delete(self, node: str) -> None:
        if plots.split(node)[1] is not None:
            raise wire.RpcError("A plot cannot be deleted by itself. Delete its report.")
        sim, a, r = self.find(node)
        if sim is None:
            raise wire.RpcError("That item is no longer in the tree")
        if r is not None:
            i = a.reports.index(r)
            a.reports.remove(r)
            after = a.reports[min(i, len(a.reports) - 1)].id if a.reports else a.id
        elif a is not None:
            self.ext.cancel_run(a)
            i = sim.analyses.index(a)
            sim.analyses.remove(a)
            after = sim.analyses[min(i, len(sim.analyses) - 1)].id if sim.analyses else sim.id
        else:
            for x in sim.analyses:
                self.ext.cancel_run(x)
            i = self.sims.index(sim)
            self.sims.remove(sim)
            after = self.sims[min(i, len(self.sims) - 1)].id if self.sims else None
        if self.find(self.selected or "")[0] is None or self.selected == node:
            self.selected = after

    def asking(self, nodes: List[dict]) -> List[dict]:
        """The tree's rows, each that deletes with what Delete asks first
        (``delete_ask``), its rows' too."""
        for n in nodes:
            if n.get("delete"):
                ask = self.delete_ask(n["id"])
                if ask is not None:
                    n["delete_ask"] = ask
            self.asking(n.get("children") or [])
        return nodes

    def delete_ask(self, node: str) -> Optional[dict]:
        """What Delete asks before it takes a row away (``Node.delete_ask``): what goes with it (an analysis's
        settings, its reports) and a run it stops. Nothing deleted comes
        back: Flow has no undo yet."""
        if plots.split(node)[1] is not None:
            return None
        sim, a, r = self.find(node)
        if sim is None:
            return None
        never = "This cannot be undone."
        if r is not None:
            return {"title": "Delete %s?" % r.label(),
                    "text": ("The report's results and plots will also be deleted. Run %s again to "
                             "make new ones. %s")
                            % (a.name, never)}
        analyses = [a] if a is not None else list(sim.analyses)
        name = a.name if a is not None else sim.name
        reports = sum(len(x.reports) for x in analyses)
        title = "Delete %s%s?" % (name, "" if reports == 0 else " and its report" if reports == 1
                                  else " and its %d reports" % reports)
        goes = ("The analysis's settings will also be deleted." if a is not None
                else "The simulation's analyses and their settings will also be deleted.")
        ask = {"title": title, "text": "%s %s" % (goes, never)}
        running = [x for x in analyses if x.status == "running"]
        waiting = [x for x in analyses if x.status == "waiting"]
        if running:
            ask["warning"] = ("This is running, and will be stopped." if a is not None
                              else "%s is running, and will be stopped." % running[0].name)
        elif waiting:
            ask["warning"] = ("This is waiting to run, and will be taken out of the queue." if a is not None
                              else ("%s is waiting to run, and will be taken out of "
                                    "the queue.")
                              % waiting[0].name)
        return ask

    def analysis_for(self, node: Optional[str], verb: str = "run") -> Any:
        """The analysis a run or a stop is about: the node, the analysis a
        report is of, or a simulation's first."""
        sim, a, r = self.find(node or self.selected or "")
        if a is None and sim is not None and sim.analyses:
            a = sim.analyses[0]
        if a is None:
            raise wire.Refusal("Unable to %s anything" % verb, "Select something that can be run.",
                               "Select an analysis in the tree, or a simulation with one.")
        return a

    def run(self, node: Optional[str]) -> None:
        """Runs the analysis, or says by what asked why it cannot
        (``check_runnable`` refuses)."""
        a = self.analysis_for(node)
        foam = a.check_runnable()
        self.ext.request_run(self, a, foam)

    def stop(self, node: Optional[str]) -> None:
        a = self.analysis_for(node, "stop")
        self.ext.cancel_run(a)

    def input(self, node: Optional[str], id: str, value: Any) -> None:
        """A control's new value in the panel of ``node`` (the selection's
        when none): a plot's setting (its report's), a report pane's own
        (a sweep's angle), an analysis's or a simulation's; or the host's
        word about a motion's playhead."""
        node = node or self.selected or ""
        sim, a, r = self.find(node)
        key = plots.split(node)[1]
        if id in (flight_motion.INPUT, flight_motion.SPEED_INPUT) and isinstance(value, dict):
            # the host's word about a motion's playhead
            if r is None:
                _, a, r = self.find_shown()
            self.motions.input(id, value, a, r)
            return
        if r is not None:
            if self.motions.input(id, value, a, r):
                return
            # a report pane's own controls are its first plot's (a
            # sweep's angle, the streamlines of a report saved before plots)
            a.plot_input(r, key if key is not None else a.plot_defs(r)[0][0], id, value)
            return
        if a is not None:
            a.input(id, value)
            return
        if sim is not None:
            sim.input(id, value)
            if id in ("side", "nose") or id.startswith("body:") or id.startswith("role:"):
                sim.forget_measures()
                sim.measure()
                self.flight_ready(sim)
            return
        raise wire.RpcError("There is no setting called %s here" % id)

    def action(self, node: Optional[str], name: str, args: Any) -> None:
        """A button: Run and Stop (the bar's, a panel's), a plot's (Reset
        Seeds, Fly Again), a report's (Play beside a mode), and the
        palette's that were the bar's toggles before plots: each selects
        its plot of the report showing (the Flow plot's switching its
        layer)."""
        if name == "run":
            self.run(node)
            return
        if name == "stop":
            self.stop(node)
            return
        if name in ("compare", "export"):
            raise wire.Refusal("Comparing reports is not supported yet" if name == "compare" else ("Exporting a report is not supported yet"),
                               "Not supported yet.")
        if name in flight_motion.ACTIONS:
            _, a, r = self.find(node) if node else (None, None, None)
            if r is None:
                _, a, r = self.find_shown()
            self.motions.action(name, args, a, r)
            return
        if name in FLOW_LAYERS or name in PLOT_ACTIONS:
            self.show_plot_of(name)
            return
        sim, a, r = self.find(node or self.selected or "")
        if r is not None:
            a.plot_action(r, plots.split(node or self.selected)[1], name)
            return
        if a is not None:
            a.action(name)
            return
        raise wire.RpcError("Unknown action %s" % name)

    def find_shown(self) -> Tuple[Any, Any, Optional[Report]]:
        """The simulation, analysis and report of the plot showing."""
        a, r, _ = self.shown_plot()
        return (a.sim if a is not None else None), a, r

    def show_plot_of(self, name: str) -> None:
        """A toggle of the bar before plots, as a command (the palette's
        Show Pressure): its plot of the report showing selected; a Flow
        layer switched (on, when its plot was not showing)."""
        a, r, key = self.shown_plot()
        title = "Unable to show %s" % SHOW_WORDS.get(name, "it")
        if r is None:
            raise wire.Refusal(title, "No report is open.",
                               "Select a report in the tree, or one of its plots.")
        if name in FLOW_LAYERS:
            if "flow" not in [d[0] for d in a.plot_defs(r)]:
                raise wire.Refusal(title, ("This report does not have a flow to show, "
                                           "because a %s does not calculate the flow "
                                           "around the part.") % a.name)
            s = plots.settings(r, "flow")
            s[name] = not s[name] if key == "flow" else True
            self.selected = plots.plot_id(r.id, "flow")
            return
        want = PLOT_ACTIONS[name]
        if want not in [d[0] for d in a.plot_defs(r)]:
            raise wire.Refusal(title, "This report does not have %s." % plots.LABELS.get(want, want))
        self.selected = plots.plot_id(r.id, want)

    def pick(self, body: str) -> None:
        sim, a, r = self.selection()
        if sim is None or a is not None:
            raise wire.RpcError("Select a simulation to add or remove bodies")
        sim.pick(body)
        sim.forget_measures()
        sim.measure()
        self.flight_ready(sim)

    def part_changed(self, part: dict) -> None:
        """The part changed (``mode.part``): its shape when
        the revision rose, else a body renamed, hidden or given another
        material or mass. What is kept of the shape (the meshes, their
        shapes, the measures) goes when the shape or a body's name does (a
        mesh names its bodies); the selection measures again what its keys
        say changed. Every change counts for the weight, whatever is
        selected (a material is not in ``part``): a flight weighs the part
        again now, or once one is selected (``weigh``)."""
        old, self.part = self.part, part or self.part
        with self.lock:
            self.changes += 1
        if revision_of(old) != self.revision() or body_names(old) != body_names(self.part):
            self.meshes.clear()
            self.mesh_ids.clear()
            self.shapes.clear()
            self.sent.pop("pressure", None)
            for s in self.sims:
                s.forget_measures()
        sim = self.selection()[0]
        if sim is not None:
            sim.measure()
            self.flight_ready(sim)

    # -- the part -------------------------------------------------------------

    def revision(self) -> int:
        return revision_of(self.part)

    def mesh_for(self, bodies: List[str]) -> Optional[flow.PartMesh]:
        """These bodies' mesh from the app (kept per revision)."""
        return self.mesh_and_ids(bodies)[0]

    def mesh_and_ids(self, bodies: List[str]) -> Tuple[Optional[flow.PartMesh], List[str]]:
        """These bodies' mesh from the app (kept per revision) and its
        bodies' ids in its order. Asked by several threads at once (the
        weight's and the balance's want every solid's), it is asked of
        the app once, the others waiting for its answer: the app makes
        it on its UI thread."""
        bodies = sorted(bodies)
        if not bodies:
            return None, []
        key = (self.revision(), tuple(bodies))
        while True:
            with self.mesh_lock:
                mesh = self.meshes.get(key)
                if mesh is not None:
                    return mesh, list(self.mesh_ids.get(key) or [])
                asked = self.fetching.get(key)
                if asked is None:
                    asked = self.fetching[key] = threading.Event()
                    break
            # another thread asked for it: its answer (as long as a call
            # waits), else ask again
            asked.wait(MESH_WAIT)
        try:
            result, blobs, _ = self.ext.peer.call("part.mesh", {"session": self.session, "bodies": bodies})
            positions = array("f")
            positions.frombytes(blobs.get("positions", b""))
            triangles = array("I")
            triangles.frombytes(blobs.get("triangles", b""))
            owners = array("I")
            owners.frombytes(blobs.get("bodies", b""))
            if sys.byteorder == "big":
                for x in (positions, triangles, owners):
                    x.byteswap()
            names = [b.get("name") or b.get("id") for b in result.get("bodies", [])]
            ids = [b.get("id") for b in result.get("bodies", [])]
            mesh = flow.PartMesh(positions=positions, triangles=triangles,
                                 body_of_triangle=list(owners), bodies=names)
            with self.mesh_lock:
                if len(self.meshes) > 6:
                    self.meshes.clear()
                    self.mesh_ids.clear()
                    self.shapes.clear()
                self.mesh_ids[key] = ids
                self.meshes[key] = mesh
            return mesh, list(ids)
        finally:
            with self.mesh_lock:
                self.fetching.pop(key, None)
            asked.set()

    def solid_mesh(self) -> Tuple[Optional[flow.PartMesh], List[str]]:
        """Every solid's mesh and its bodies' ids in its order: what
        ``find_inside`` and a flight's balance
        (``sims.FlightSimulation.find_balance``) read, one ``part.mesh`` a
        revision for both."""
        return self.mesh_and_ids([b["id"] for b in solids(self.part)])

    def shape_for(self, bodies: List[str]) -> Optional[dict]:
        """The shape of these bodies' mesh (kept with it)."""
        mesh = self.mesh_or_none(bodies)
        if mesh is None:
            return None
        key = (self.revision(), tuple(sorted(bodies)))
        shape = self.shapes.get(key)
        if shape is None:
            shape = self.shapes[key] = shape_of(mesh)
        return shape

    def mesh_or_none(self, bodies: List[str]) -> Optional[flow.PartMesh]:
        try:
            return self.mesh_for(bodies)
        except wire.RpcError as e:
            print("flow: mesh: %s" % e, file=sys.stderr)
            return None

    def weigh(self) -> None:
        """The part's weight from the app (``part.mass``), on a thread,
        once after each change of the part (``changes``: a material can
        change without the shape's revision rising, so every ``mode.part``
        counts, whatever is selected then); selecting a flight simulation
        again asks nothing. The engine weighs the part (4 s on a real
        aircraft) and does one thing at a time: weighed at every click in
        the tree, a pick in the part's tab waited behind it. A change while it weighs is weighed once more when
        done: the last change is never lost to the answer before it; a weight the app could not give is asked again
        the next time."""
        with self.lock:
            if self.weighing or self.weighed_for == self.changes:
                return
            self.weighing = True
        threading.Thread(target=self._weigh, name="flow-mass", daemon=True).start()

    def _weigh(self) -> None:
        while True:
            with self.lock:
                at = self.changes
            try:
                self.find_inside()
                sim = self.selection()[0]
                if sim is not None:
                    sim.measure()  # the bodies in the air may have changed
                    if sim.kind == "flight":
                        sim.find_balance()  # and the wing's: one inside another is not
            except Exception as e:
                print("flow: inside: %s" % e, file=sys.stderr)
            weighed = False
            try:
                self.mass = mass.fetch(self.ext.peer, self.session)
                self.mass_error = None
                weighed = True
            except wire.RpcError as e:
                self.mass = None
                self.mass_error = "The part's mass could not be calculated: %s" % e
            except Exception as e:
                print("flow: mass: %s" % e, file=sys.stderr)
                self.mass_error = "The part's mass could not be calculated"
            with self.lock:
                if weighed:
                    self.weighed_for = at
                if self.changes == at:
                    self.weighing = False
                    break
        self.send_view()

    def find_inside(self) -> None:
        """Which solids are inside another (once per shape): a flight
        counts them as weight only."""
        if self.inside_for == self.revision():
            return
        rev = self.revision()
        mesh, order = self.solid_mesh() if len(solids(self.part)) > 1 else (None, [])
        found: Dict[str, str] = {}
        if mesh is not None:
            for a, b in inside.inside_bodies(mesh.positions, mesh.triangles,
                                             mesh.body_of_triangle, len(order)).items():
                found[order[a]] = order[b]
        self.inside = found
        self.inside_for = rev

    # -- runs ---------------------------------------------------------------

    def run_finished(self, a: tunnel.WindTunnel, report: Optional[Report]) -> None:
        """A run ended: its report goes under its analysis and, when the
        analysis is what shows, it is selected (its data in the view)."""
        with self.lock:
            if report is not None and self.selected in (a.id, a.sim.id):
                self.selected = report.id
        # the layers first: once the view says the run is over, what it
        # shows is there (the harness captures then)
        self.send_layers()
        self.send_view()
        self.ext.run_done(a)

    # -- sending --------------------------------------------------------------

    def send_view(self) -> None:
        self.last_sent = time.monotonic()
        self.ext.peer.notify("mode.view", {"session": self.session, "view": self.view()})

    def send_view_soon(self) -> None:
        """At most a few views a second while a run goes, and the last one
        always (a run that pauses or goes quiet shows where it is)."""
        now = time.monotonic()
        if now - self.last_sent > 0.2:
            self.send_view()
        elif self.trailing is None:
            self.trailing = threading.Timer(0.25, self._trail)
            self.trailing.daemon = True
            self.trailing.start()

    def _trail(self) -> None:
        self.trailing = None
        self.send_view()

    def layer(self, layer: dict, arrays: List[Tuple[str, str, int, array]] = ()) -> None:
        atts = []
        for name, dtype, width, a in arrays:
            n = len(a) // width if width else len(a)
            shape = [n, width] if width > 1 else [n]
            atts.append(wire.attachment(name, dtype, shape, le_bytes(a)))
        self.ext.peer.notify("mode.layer", {"session": self.session, "layer": layer}, atts)

    def clear_layer(self, lid: str) -> None:
        if self.sent.pop(lid, None) is not None:
            self.layer({"id": lid, "kind": "none"})

    def send_layers(self) -> None:
        """Sends the geometry of the layers that changed for what shows."""
        with self.lock:
            self.send_gizmos()
            sim = self.selection()[0]
            bbox = self.part.get("bbox")
            if bbox and sim is not None:
                # the flow arrow: upstream of the part, pointing along the flow
                d = AXES[sim.direction()]
                c = [(bbox[0][i] + bbox[1][i]) / 2 for i in range(3)]
                size = max(bbox[1][i] - bbox[0][i] for i in range(3)) or 1.0
                half = [abs(d[i]) * (bbox[1][i] - bbox[0][i]) / 2 for i in range(3)]
                reach = sum(half) + 0.12 * size
                tip = [c[i] - d[i] * reach for i in range(3)]
                tail = [tip[i] - d[i] * 0.35 * size for i in range(3)]
                key = (tuple(tail), tuple(tip))
                if self.sent.get("arrow") != key:
                    self.layer({"id": "arrow", "kind": "arrow", "from": tail, "to": tip})
                    self.sent["arrow"] = key
            self.send_balance(sim)
            a, r, key = self.shown_plot()
            self.motions.sync(a, r, key)
            if a is None or a.kind != flight_analysis.KIND:
                for lid in flight_analysis.REPORT_LAYERS:
                    self.clear_layer(lid)
            if r is None:
                for lid in tunnel.WindTunnel.LAYERS:
                    self.clear_layer(lid)
                return
            if a.kind == flight_analysis.KIND:
                for lid in tunnel.WindTunnel.LAYERS:
                    self.clear_layer(lid)
            a.send_layers(r, key, self.sent)

    # -- the view -------------------------------------------------------------

    def view(self) -> dict:
        with self.lock:
            sim, a, r = self.selection()
            running = self.running()
            shown_a, shown_r, key = self.shown_plot()
            have = shown_r is not None and shown_a.drawable(shown_r) and (
                shown_r.results is not None or shown_a.kind == flight_analysis.KIND)
            # the report draws on the part its run kept: today's is hidden,
            # its bodies left out too
            kept = have and shown_a.draws_kept(shown_r)
            v: Dict[str, Any] = {
                "title": "",
                "busy": running is not None or any(
                    x.status == "waiting" for s in self.sims for x in s.analyses),
                "status": self.status_text(sim, a, r, running),
                "state": self.state(),
                "tree": {"title": "Simulations", "nodes": self.asking([s.node() for s in self.sims]),
                         "empty": ("No simulations yet. Click New Simulation in the bar "
                                   "to make one.")},
                "selected": self.selected,
                "bar": self.bar(sim),
                "part": self.part_look(shown_a, shown_r, key, have),
                "bodies": {} if kept else self.body_looks(sim, shown_a, shown_r, key),
                "pick": sim.picks() if (sim is not None and a is None and running is None) else {},
                "layers": self.layer_meta(sim, shown_a, shown_r, key, have),
            }
            if r is not None:
                v["pane"] = a.report_panel(r, key)
                settings = a.plot_panel(r, key) if key is not None else None
                if settings is not None:
                    v["settings"] = settings
            elif a is not None:
                v["settings"] = a.panel()
                if a.status == "running":
                    v["pane"] = a.running_panel()
            elif sim is not None:
                v["settings"] = sim.panel()
            if running is not None:
                v["progress"] = {"node": running.id, "label": running.name,
                                 "step": running.progress.get("message") or "Running",
                                 "fraction": running.progress.get("fraction"),
                                 "left": running.time_left()}
            banner = self.banner(shown_a, shown_r)
            if banner:
                v["banner"] = banner
            if sim is not None and sim.kind == "flight":
                # from above, the nose up the screen
                v["forward"] = sim.forward()
            return v

    def body_looks(self, sim: Any, a: Any, r: Optional[Report], key: Optional[str]) -> Dict[str, str]:
        """The simulation's bodies' looks, and a flight report's elevons
        ghosted while Trim shows them turned to their trim."""
        looks = sim.body_looks() if sim is not None else {}
        if r is not None and a is not None and a.kind == flight_analysis.KIND:
            looks.update(a.body_looks(r, key))
        return looks

    def layer_meta(self, sim, a, r, key: Optional[str], have: bool) -> List[dict]:
        flow_lines = (have and key == "flow" and r is not None
                      and bool(plots.settings(r, "flow")["streamlines"]))
        layers = [{"id": "arrow", "label": "Flow", "visible": sim is not None and not flow_lines}]
        if have:
            layers += a.layer_meta(r, key)
        layers += self.gizmo_meta()
        layers += self.balance_layers()[0]
        layers += self.motions.layer_meta(a, r, key)
        return layers

    # -- the selection's gizmos ----------------------------

    def gizmo_meta(self) -> List[dict]:
        """The selected analysis's own layers (a Flight Analysis's hinges)."""
        sim, a, r = self.selection()
        if a is not None and r is None and hasattr(a, "gizmo_meta"):
            return a.gizmo_meta()
        return []

    def send_gizmos(self) -> None:
        """Sends the selected analysis's own layers; clears them when it
        is not selected."""
        sim, a, r = self.selection()
        shown = set()
        if a is not None and r is None and hasattr(a, "send_gizmos"):
            shown = a.send_gizmos(self.sent)
        for lid in flight_analysis.GIZMOS:
            if lid not in shown:
                self.clear_layer(lid)

    # -- a Flight simulation's balance in the view ----------

    def balance_layers(self) -> Tuple[List[dict], Dict[str, list]]:
        """The CG with its handle, the neutral point, the mean chord with
        the CG range, while a Flight simulation itself is selected and
        CG and Neutral Point is on."""
        sim, a, r = self.selection()
        if sim is None or sim.kind != "flight" or a is not None or not sim.show_balance:
            return [], {}
        return sim.balance_layers()

    def send_balance(self, sim: Any) -> None:
        """The balance's lines (the marks and the handle are in the view)."""
        _, lines = self.balance_layers()
        for lid in BALANCE_LAYERS:
            polylines = lines.get(lid)
            if not polylines:
                self.clear_layer(lid)
                continue
            key = repr(polylines)
            if self.sent.get(lid) == key:
                continue
            pos = array("f")
            counts = array("I")
            for line in polylines:
                for p in line:
                    pos.extend(float(v) for v in p)
                counts.append(len(line))
            self.layer({"id": lid, "kind": "lines"}, [("positions", "f32", 3, pos), ("counts", "u32", 1, counts)])
            self.sent[lid] = key

    def part_look(self, a: Any, r: Optional[Report], key: Optional[str], have: bool) -> str:
        """The pressure map covers the part, as Drag by Body's colours do;
        a slice shows through it. Wing Geometry's sections show through
        the part. A report drawing on the part its run
        kept hides today's."""
        if key == "geometry" and r is not None:
            return "faded"
        if not have or r is None or r.results is None:
            return "shown"
        if a.draws_kept(r):
            return "hidden"
        if key == "by_body":
            return "hidden"
        if key != "flow":
            return "shown"
        s = plots.settings(r, "flow")
        if s["pressure"]:
            return "hidden"
        if s["slice"]:
            return "faded"
        return "shown"

    def status_text(self, sim, a, r, running) -> str:
        if running is not None:
            p = running.progress
            frac = p.get("fraction")
            text = "%s: %s" % (running.name, p.get("message") or "Running")
            if frac is not None:
                text += " (%d%%)" % int(round(100 * frac))
            return text
        if a is not None and a.error and r is None:
            return a.error
        if r is not None and hasattr(a, "status_of") and a.status_of(r):
            return a.status_of(r)
        if r is not None:
            c = r.summary.get("coefficients", {})
            return "Drag coefficient %s · lift coefficient %s" % (
                fmt(c.get("Cd", 0.0)), fmt(c.get("Cl", 0.0), 2))
        if not solids(self.part):
            return ("This part does not have any solid bodies yet, and a flow simulation "
                    "needs one")
        if sim is None:
            return "Click New Simulation in the bar to make one"
        if a is not None:
            return "Run %s, or change its settings" % a.name
        return "Set up the simulation, then run one of its analyses"

    def banner(self, a, r: Optional[Report]) -> Optional[dict]:
        if self.running() is not None:
            return None
        # no solver: the analysis's panel says how to get it, and its Run is
        # greyed saying why, not a banner of commands
        if r is None:
            return None
        if r.results is None and a.kind == tunnel.KIND:
            return {"text": ("The flow of this run is not on this computer. Run it again "
                             "to see it."),
                    "tone": "info"}
        if a.stale(r):
            if a.drawable(r):
                # the run kept its part: the report shows it as it was
                return {"text": "Shown on the part as it was when this ran", "tone": "info"}
            # a run from before runs kept their part
            return {"text": "The part has changed. Run it again to see its flow.", "tone": "warning"}
        return None

    def bar(self, sim: Optional[sims.Simulation]) -> dict:
        """The command bar: actions only: New Simulation,
        the analyses that add to the selected simulation, Run and Stop.
        What shows is chosen in the tree (the reports' plots) and the
        settings."""
        sel = self.find(self.selected or "")[1]
        if sel is None:
            s0 = self.find(self.selected or "")[0]
            sel = s0.analyses[0] if s0 is not None and s0.analyses else None

        def adds(kind: str, item: dict) -> dict:
            ok = sim is not None and sim.kind == kind
            item = dict(item)
            if not item.get("disabled"):
                item["disabled"] = not ok
                item["tip"] = ("Adds a %s to %s" % (item["label"], sim.name) if ok else
                               "Select a %s simulation to add to it" % sims.TITLES[kind])
            return item

        def run_stop(kind: str) -> List[dict]:
            mine = sel is not None and sim is not None and sim.kind == kind
            why = sel.can_run() if mine and sel.status == "idle" else None
            can_run = mine and sel.status == "idle" and why is None
            can_stop = mine and sel.status in ("running", "waiting")
            return [
                {"action": "run", "label": "Run", "icon": "play", "disabled": not can_run,
                 "tip": ("Run %s" % sel.name) if can_run else
                        (why or ("%s is running" % sel.name if can_stop else "Select an analysis to run"))},
                {"action": "stop", "label": "Stop", "icon": "stop", "disabled": not can_stop,
                 "tip": ("Stop %s" % sel.name) if can_stop else ("Nothing that can be run is selected")},
            ]

        tunnel_item = {"kind": tunnel.KIND, "label": tunnel.TITLE, "icon": "flow"}
        general = {
            "id": "general", "label": "General",
            "new": {"kind": "general", "label": "New Simulation", "icon": "new-simulation",
                    "tip": "A General simulation: the part in a wind tunnel"},
            "add": [adds("general", tunnel_item)],
            "adds_to": sim.name if sim is not None and sim.kind == "general" else None,
            "items": run_stop("general"),
        }
        built = sims.FLIGHT_ANALYSIS_BUILT
        flight = {
            "id": "flight", "label": "Flight",
            "new": {"kind": "flight", "label": "New Simulation", "icon": "new-flight",
                    "tip": "A Flight simulation: an aircraft's balance and flight"},
            "add": [
                adds("flight", tunnel_item),
                adds("flight", {"kind": "flight_analysis", "label": "Flight Analysis",
                                "icon": "flight-analysis", "disabled": not built,
                                "tip": None if built else "Not supported yet"}),
                {"kind": "propulsion", "label": "Propulsion", "icon": "propeller", "disabled": True,
                 "tip": "Not supported yet"},
            ],
            "adds_to": sim.name if sim is not None and sim.kind == "flight" else None,
            "items": run_stop("flight"),
        }
        water = {"id": "water", "label": "Water", "disabled": True, "tip": "Not supported yet"}
        return {"tabs": [general, flight, water],
                "tab": sim.kind if sim is not None else None}
