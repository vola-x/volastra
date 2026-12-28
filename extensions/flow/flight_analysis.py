"""The Flight Analysis: an analysis of a Flight simulation, on the quick flight engines (``flight``:
flow5 for the polars and AVL for the stability when they are installed,
else the app's built-in lattice; seconds rather than the wind tunnel's
minutes).

Its settings are the design's: the elevons' hinges, how far they move,
the speeds to look up to, and Quick or Careful. Its reports keep the
engines' results whole (``FlightResults.to_json``, about 10 KB) and show
as ``flight_report`` lays them out.

The hinges (always picked, an edge or an
axis): a row per control surface (the simulation's "Control surface"
bodies), each picked in the view (an ``axis`` control), the first still to pick waiting for the click. Each
keeps what the app sent: two points in the part's frame (mm) and the
edge or axis they came from, saved with the part; ``ControlSurface.hinge``
takes the two points. In the view, while the analysis is selected, the
picked hinges are lines and those still to pick dashed, along the
surface's front edge as its mesh has it (a guess to show where, never a hinge). A hinge runs along its own surface: one off it (another
surface's edge, an axis well ahead) is refused in words (``hinge_off``
against the surface's box; the run checks it against the surface's cut,
``aircraft.hinge_off``). Until every control surface
has its hinge it cannot run: its Run button says which to pick.

The run, on a thread, one at a time across the
extension (``main.Extension``'s queue): the wing cut by the app
(``part.sections``) and read as stations, each control surface turned
about its picked hinge, the bodies in the air named, the mass from
``part.mass`` or typed (``aircraft.build``, ``aircraft.mass_for``), the
Fin bodies cut along their own span and joined to the wing's tips
(``aircraft.fins``), then
``flight.analysis.analyse`` on ``default_engines()``, the simulation's
cruise its speed. Progress in the tree's row, the pill and the right pane
(the steps ticked); Stop cancels the engines. Replays play
``recordings/flying-wing-analysis`` for the engines' part
(``flight_recording``); ``CAD_FLOW_RECORD`` records a live run.

Its report shows in the view what only it has, as plots under it in the
tree (``plots.py``), one at a time: Balance (the CG and
the neutral point), Lift Along the Span (at the trim over the wing,
rising from its quarter-chord line, with where the wing stalls first:
the highest local lift; the sections' own maximum lift is not worked out
yet, so rough), Trim (the elevons turned to their trim, a surface each,
the bodies themselves ghosted), and Speed Range, Disturb and Flight
Modes (motions, ``flight_motion``). Each plot's settings float in its
tool pane (``plot_panel``); the report's sections each name their plot.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import math
import sys
import tempfile
import threading
import time
from array import array
from typing import Any, Dict, List, Optional, Sequence, Tuple

import flight_geometry
import flight_report
import plots
import wire
from common import fmt, minutes, new_id, now, solids, stamp, when_long
from report import Report

KIND = "flight_analysis"
TITLE = "Flight Analysis"
DETAILS = [("quick", "Quick", "Large panels. Takes seconds."),
           ("careful", "Careful", "Smaller panels, for final results. Slower.")]
# the layers of a Flight Analysis selected: its hinges, picked and to pick
GIZMOS = ("hinges", "hinges_to_pick")
HINGE_KEYS = ("from", "to", "edge", "body", "axis", "label")
# the geometry a report sends: lift along the span, its baseline, the
# elevons turned to their trim, the wing as flown (Wing Geometry)
GEOMETRY_LAYERS = ("geometry_edges", "geometry_sections", "geometry_changed")
REPORT_LAYERS = ("span_lift", "span_base", "elevons_trim") + GEOMETRY_LAYERS
# the motions' layers a plot's playback is bound to (``flight_motion``)
SPEEDS_LAYER = "speeds"
MOTION_LAYER = "motion"
# the run's steps and the share of the bar the wing's cut takes
STEPS = [("sections", "Cut the wing across its span"),
         ("polars", "Lift, drag and pitch at each angle"),
         ("stability", "Stability and the flight modes")]
STEP_WORDS = {"sections": "Cutting the wing", "polars": "Lift and drag at each angle",
              "stability": "Stability and flight modes"}
SECTIONS_SHARE = 0.05
# the longest a run's engines may take (seconds, by Detail): the
# showcase takes 20 s on Quick
LIMITS = {"quick": 240.0, "careful": 900.0}
# lift along the span in the view: its tallest this share of the root
# chord, rising forward from the quarter-chord line
SPAN_HEIGHT = 0.4


def front_edge(points: Sequence[float], axis: Sequence[float]) -> Optional[Tuple[list, list]]:
    """Where a control surface's front edge runs, from its mesh's points
    (``x y z`` flat, mm) and the way the air goes (``axis``, unit): at
    each end of its span (across the air, level), the middle of what is
    furthest forward there. A guess to draw a hinge still to pick by."""
    n = len(points) // 3
    if n < 2:
        return None
    a = list(axis)
    s = [a[1], -a[0], 0.0]  # across the air, level: axis x up
    norm = math.hypot(s[0], s[1])
    if norm < 1e-9:
        s, norm = [1.0, 0.0, 0.0], 1.0
    s = [v / norm for v in s]
    pts = [(points[3 * i], points[3 * i + 1], points[3 * i + 2]) for i in range(n)]
    span = [p[0] * s[0] + p[1] * s[1] + p[2] * s[2] for p in pts]
    lo, hi = min(span), max(span)
    if hi - lo < 1e-6:
        return None
    band = 0.03 * (hi - lo)
    ends = []
    for target in (lo, hi):
        near = [p for p, q in zip(pts, span) if abs(q - target) <= band]
        fwd = [p[0] * a[0] + p[1] * a[1] + p[2] * a[2] for p in near]
        front = min(fwd)
        tol = max(0.5, 0.01 * (hi - lo))
        lead = [p for p, f in zip(near, fwd) if f <= front + tol]
        ends.append([sum(p[i] for p in lead) / len(lead) for i in range(3)])
    return ends[0], ends[1]


# How far the line through a picked hinge may run from its control
# surface's box and still be its hinge: a share of
# the box's second side (its chord, swept or not), at least HINGE_NEAR_MM.
# A hinge on the bay's edge ahead of a hinge gap, or through the surface,
# is; one on the other wing, or an axis well ahead of it, is not (the run
# checks it closer, station by station: ``aircraft.control_surfaces``).
HINGE_NEAR = 0.25
HINGE_NEAR_MM = 5.0


def body_box(points: Sequence[float]) -> Optional[List[List[float]]]:
    """The box round a mesh's points (``x y z`` flat, mm)."""
    if len(points) < 3:
        return None
    return [[min(points[i::3]) for i in range(3)], [max(points[i::3]) for i in range(3)]]


def hinge_off(hinge: dict, box: Sequence[Sequence[float]]) -> Tuple[float, float]:
    """How far the line through a hinge's two points (mm) runs from a
    box (0 through it), and how far it may: ``HINGE_NEAR`` of the box's
    second side, at least ``HINGE_NEAR_MM``. The line, not its stretch:
    an axis is drawn short."""
    a, b = hinge["from"], hinge["to"]
    run = math.dist(a, b) or 1.0
    u = [(b[i] - a[i]) / run for i in range(3)]
    lo, hi = box[0], box[1]
    corners = [[(lo, hi)[(k >> i) & 1][i] for i in range(3)] for k in range(8)]
    along = [sum((c[i] - a[i]) * u[i] for i in range(3)) for c in corners]
    t0, t1 = min(along), max(along)
    best = math.inf
    for k in range(65):
        t = t0 + (t1 - t0) * k / 64.0
        p = [a[i] + u[i] * t for i in range(3)]
        d = [max(lo[i] - p[i], 0.0, p[i] - hi[i]) for i in range(3)]
        best = min(best, math.sqrt(sum(v * v for v in d)))
    sides = sorted(hi[i] - lo[i] for i in range(3))
    return best, max(HINGE_NEAR_MM, HINGE_NEAR * sides[1])


def clean_hinge(value: Any) -> dict:
    """A hinge as the app sent it (``AxisPick``), or why it is none."""
    if not isinstance(value, dict):
        raise wire.RpcError("Select an edge or an axis in the view for the hinge")
    try:
        a = [float(v) for v in value["from"]]
        b = [float(v) for v in value["to"]]
    except (KeyError, TypeError, ValueError):
        raise wire.RpcError("A hinge is two points")
    if len(a) != 3 or len(b) != 3 or not all(math.isfinite(v) for v in a + b):
        raise wire.RpcError("A hinge is two points")
    if math.dist(a, b) < 1e-6:
        raise wire.RpcError("A hinge needs two points apart")
    h = {k: value[k] for k in HINGE_KEYS if value.get(k) is not None}
    h["from"], h["to"] = a, b
    h.setdefault("label", "Picked")
    return h


def and_list(names: Sequence[str]) -> str:
    names = list(names)
    return names[0] if len(names) == 1 else "%s and %s" % (", ".join(names[:-1]), names[-1])


# -- the engines on this computer --------------------------------------------------

_engines: Optional[Tuple[Any, Any]] = None


def engines() -> Tuple[Any, Any]:
    """``default_engines()``, found once (AVL's version is asked of it)."""
    global _engines
    if _engines is None:
        from flight.analysis import default_engines

        _engines = default_engines()
    return _engines


def forget_engines() -> None:
    global _engines
    _engines = None


def engines_note() -> Optional[str]:
    """What the settings say when flow5 or AVL is missing: the app's own
    estimate stands in."""
    polars, stability = engines()
    if polars.name == "lattice" and stability.name == "lattice":
        return ("flow5 and AVL are not installed. " + wire.APP + ("'s own estimate is used instead, and "
                                                                  "its glide figures are rough"))
    if polars.name == "lattice":
        return ("flow5 is not installed. The polars come from %s's own estimate, and the "
                "glide is rough.") % wire.APP
    if stability.name == "lattice":
        return "AVL is not installed. The stability comes from %s's own estimate." % wire.APP
    return None


def who(engine: Any) -> str:
    return wire.APP + "'s built-in estimate" if engine.name == "lattice" else (
        "%s %s" % (engine.name, engine.version)).strip()


# -- what a report draws ---------------------------------------------------------------


def _at(stations: Sequence[Sequence[float]], y: float, k: int) -> float:
    """A station value (``k``: 0 the leading edge's x, 2 its z, 3 the
    chord) at ``|y|``, straight between the stations."""
    y = abs(y)
    pts = sorted(stations, key=lambda s: s[1])
    if y <= pts[0][1]:
        return pts[0][k]
    for a, b in zip(pts, pts[1:]):
        if a[1] <= y <= b[1]:
            t = (y - a[1]) / (b[1] - a[1]) if b[1] > a[1] else 0.0
            return a[k] + t * (b[k] - a[k])
    return pts[-1][k]


def no_span_lift(summary: dict) -> str:
    """Why a report has no lift along the span, in words (a run whose polar had no angle said "run the analysis again", which
    would give the same): the stability engine works it out at the trim,
    which needs a polar of two angles or more."""
    results = summary.get("results") or {}
    polar = results.get("polar") or []
    warnings = " ".join(results.get("warnings") or [])
    if len(polar) < 2:
        return (("%s, so there is no trim and no lift along the span. See Read with care "
                 "for the reason.")
                % ("No angle of the polar could be solved" if not polar else "Only one angle of the polar was solved"))
    if not (results.get("cruise") or results.get("stability_trim")):
        return ("The aircraft could not be trimmed, so there is no lift along the span. "
                "See Read with care for the reason.")
    if "Stability could not be computed" in warnings:
        return ("The stability could not be calculated, so there is no lift along the "
                "span. See Read with care for the reason.")
    return "This report does not contain the lift along the span. Run the analysis again."


def span_lift(summary: dict) -> Optional[dict]:
    """Lift along the span at the trim, as the view draws it over the wing
    (the part's frame, mm): its base line the wing's
    quarter-chord line, swept as the wing is, and the curve of each
    strip's lift (its lift coefficient times its chord) rising forward
    from it, its tallest ``SPAN_HEIGHT`` root chords; the curve's highest
    point; and where it stalls first: the strip with the highest lift
    coefficient on the right wing (rough: as if every section had the same
    maximum lift). None without the engine's lift along the span."""
    from flight.planform import aircraft_to_part

    results = summary.get("results") or {}
    view = summary.get("view") or {}
    stations = view.get("stations") or []
    loads = results.get("span_load") or []
    if not loads or len(stations) < 2:
        return None
    main = next((s for s in loads if s.get("wing") == "Wing"), loads[0])
    ys = main.get("y") or []
    cls = main.get("cl") or []
    chords = main.get("chord") or []
    if len(ys) < 2 or len(cls) != len(ys):
        return None
    if len(chords) != len(ys):
        chords = [_at(stations, y, 3) for y in ys]
    strips = sorted(zip(ys, cls, chords))
    direction = view.get("direction") or "+y"
    offset = float(view.get("root_offset") or 0.0)
    semi = max(s[1] for s in stations)
    root_chord = min(stations, key=lambda s: s[1])[3]
    top = max((cl * c for _, cl, c in strips), default=0.0)
    if semi <= 0 or top <= 0 or root_chord <= 0:
        return None
    scale = SPAN_HEIGHT * root_chord / top

    def quarter(y: float) -> float:
        return _at(stations, y, 0) + 0.25 * _at(stations, y, 3)

    def part(x: float, y: float) -> List[float]:
        return [round(v, 3) for v in aircraft_to_part((x, y + offset, _at(stations, y, 2)), direction)]

    def up(y: float, load: float) -> List[float]:
        return part(quarter(y) - scale * load, y)

    curve = [part(quarter(-semi), -semi)] + [up(y, cl * c) for y, cl, c in strips] + [part(quarter(semi), semi)]
    # the base line through every station's quarter chord, tip to tip
    at = sorted({s[1] for s in stations})
    line = [part(quarter(y), y) for y in [-v for v in reversed(at) if v > 0] + at]
    out: Dict[str, Any] = {"curve": curve, "base": line, "semi": semi}
    right = [(y, cl, c) for y, cl, c in strips if y > 0.0]
    if right:
        y, cl, c = max(right, key=lambda q: q[1])
        out["stalls_first"] = {"at": up(y, cl * c), "share": y / semi, "cl": cl}
    peak = max(strips, key=lambda q: q[1] * q[2])
    out["peak"] = up(peak[0], peak[1] * peak[2])
    return out


def rotate(points: Sequence[float], a: Sequence[float], b: Sequence[float], degrees: float) -> array:
    """``points`` (x y z flat) turned about the axis from ``a`` to ``b`` by
    ``degrees``, right-handed (Rodrigues)."""
    k = [b[i] - a[i] for i in range(3)]
    n = math.sqrt(sum(v * v for v in k)) or 1.0
    k = [v / n for v in k]
    t = math.radians(degrees)
    c, s = math.cos(t), math.sin(t)
    out = array("f")
    for i in range(0, len(points) - 2, 3):
        v = [points[i] - a[0], points[i + 1] - a[1], points[i + 2] - a[2]]
        cross = [k[1] * v[2] - k[2] * v[1], k[2] * v[0] - k[0] * v[2], k[0] * v[1] - k[1] * v[0]]
        dot = k[0] * v[0] + k[1] * v[1] + k[2] * v[2]
        out.extend(a[j] + v[j] * c + cross[j] * s + k[j] * dot * (1.0 - c) for j in range(3))
    return out


def trim_turn(hinge: dict, span: Sequence[float]) -> Tuple[list, list]:
    """The hinge's two points ordered along the aircraft's right wing
    (``span``, its +y in the part's frame): about that axis a right-handed
    turn takes the trailing edge down, the engines' positive deflection,
    whichever wing the surface is on."""
    a, b = list(hinge["from"]), list(hinge["to"])
    if sum((b[i] - a[i]) * span[i] for i in range(3)) < 0:
        a, b = b, a
    return a, b


class FlightAnalysis:
    kind = KIND

    def __init__(self, sim: Any, saved: Optional[dict] = None):
        saved = saved or {}
        self.sim = sim
        self.id: str = saved.get("id") or new_id("a")
        self.name: str = saved.get("name") or TITLE
        s = saved.get("settings") or {}
        self.travel = float(s.get("travel", 15.0))  # degrees each way
        self.top_speed: Optional[float] = s.get("top_speed")  # m/s, None: the engine's
        self.detail: str = s.get("detail", "quick")
        # each control surface's hinge (body id -> an edge or an axis, as
        # the app sent it: two points, what they came from), picked
        self.hinges: Dict[str, dict] = {}
        for body, h in (s.get("hinges") or {}).items():
            try:
                self.hinges[body] = clean_hinge(h)
            except wire.RpcError:
                pass
        # where each surface's front edge runs (a hinge still to pick is
        # drawn there): body id -> two points, for the part's revision
        self.guesses: Dict[str, Tuple[list, list]] = {}
        # each control surface's box (mm), for telling a hinge picked off
        # it, for the same revision
        self.boxes: Dict[str, List[List[float]]] = {}
        self.guessed_for: Optional[int] = None
        self.guessing = False
        self.reports: List[Report] = [Report.from_state(r) for r in saved.get("reports") or []]
        # a run
        self.status = "idle"  # idle, waiting, running
        self.thread: Optional[threading.Thread] = None
        self.cancel = threading.Event()
        self.progress: Dict[str, Any] = {}
        self.error: Optional[str] = None
        self.log: Optional[str] = None  # where a fault of Flow's says why
        self.stopped = False
        self.started = 0.0
        self.started_at: Optional[str] = None
        self.stage_times: Dict[str, float] = {}
        self.cut: Dict[str, int] = {}  # what the run's cut found: sections, surfaces
        # a report's elevons turned to their trim: (report id, body) ->
        # (positions, triangles), made on a thread from the body's mesh
        self.trimmed: Dict[Tuple[str, str], Tuple[array, array]] = {}
        self.trimming = False

    @property
    def tab(self) -> Any:
        return self.sim.tab

    def state(self) -> dict:
        return {"id": self.id, "kind": KIND, "name": self.name,
                "settings": {"travel": self.travel, "top_speed": self.top_speed,
                             "detail": self.detail, "hinges": self.hinges},
                "reports": [r.state() for r in self.reports]}

    def detail_label(self, detail: Optional[str] = None) -> str:
        return dict((k, l) for k, l, _ in DETAILS).get(detail or self.detail, "Quick")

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
        return {"id": self.id, "kind": "analysis", "label": self.name, "icon": "flight-analysis",
                "summary": self.detail_label(), "run": run, "rename": True, "delete": True,
                "children": [self.report_node(r) for r in self.reports]}

    def report_node(self, r: Report) -> dict:
        n = {"id": r.id, "kind": "report", "label": r.label(), "icon": "report",
             "rename": True, "delete": True, "folded": r is not self.reports[0],
             "children": plots.nodes(r.id, self.plot_defs(r))}
        head = flight_report.headline((r.summary or {}).get("results") or {})
        if head:
            n["headline"] = head
        return n

    def plot_defs(self, r: Report) -> List[tuple]:
        """A Flight Analysis report's plots."""
        return list(plots.FLIGHT)

    # -- the hinges ---------------------------------------

    def control_bodies(self) -> List[dict]:
        """The simulation's control surfaces: a hinge each."""
        return [b for b in solids(self.sim.tab.part) if self.sim.role(b) == "control"]

    def waiting_for(self) -> Optional[str]:
        """The first control surface still without a hinge."""
        for b in self.control_bodies():
            if b["id"] not in self.hinges:
                return b["id"]
        return None

    def hinge_rows(self) -> List[dict]:
        waiting = self.waiting_for()
        running = self.status in ("running", "waiting")
        rows: List[dict] = []
        for b in self.control_bodies():
            name = b.get("name") or b["id"]
            rows.append({
                "type": "axis", "id": "hinge:" + b["id"], "label": name,
                "value": self.hinges.get(b["id"]), "picks": ["edge", "axis"],
                "empty": "Select a hinge",
                "hint": "Select the hinge of %s in the view: a straight edge or an axis" % name,
                "waiting": b["id"] == waiting and not running, "disabled": running,
                "tip": ("The edge or axis %s rotates about. Click to select another one "
                        "in the view.") % name})
        return rows

    def follow_axes(self) -> None:
        """A hinge picked on an axis follows the axis when it moves (the
        same stretch about its point); one on an edge stays as picked."""
        axes = {a.get("name"): a for a in self.sim.tab.part.get("axes") or []}
        for h in self.hinges.values():
            a = axes.get(h.get("axis"))
            if a is None:
                continue
            o, d = a.get("origin") or [0, 0, 0], a.get("direction") or [0, 0, 1]
            n = math.sqrt(sum(v * v for v in d)) or 1.0
            half = math.dist(h["from"], h["to"]) / 2
            h["from"] = [o[i] - d[i] / n * half for i in range(3)]
            h["to"] = [o[i] + d[i] / n * half for i in range(3)]

    def guess_soon(self) -> None:
        """Where the surfaces still to pick have their front edge, from
        their mesh (``part.mesh``), on a thread; then the view's lines."""
        tab = self.sim.tab
        rev = tab.revision()
        if self.guessed_for != rev:
            self.guesses, self.boxes, self.guessed_for = {}, {}, rev
        todo = [b["id"] for b in self.control_bodies()
                if b["id"] not in self.boxes
                or (b["id"] not in self.hinges and b["id"] not in self.guesses)]
        if not todo or self.guessing:
            return
        self.guessing = True
        axis = self.sim.axis()

        def work() -> None:
            try:
                for body in todo:
                    mesh = tab.mesh_for([body])
                    if mesh is None or tab.revision() != rev:
                        continue
                    box = body_box(mesh.positions)
                    if box is not None:
                        self.boxes[body] = box
                    line = front_edge(mesh.positions, axis)
                    if line is not None:
                        self.guesses[body] = line
            except Exception as e:  # the part changed under it, the host went
                print("flow: hinge guess: %s" % e, file=sys.stderr)
            finally:
                try:
                    tab.send_layers()
                finally:
                    self.guessing = False

        threading.Thread(target=work, name="flow-hinges", daemon=True).start()

    def gizmo_meta(self) -> List[dict]:
        """The hinges, as the view lists them: picked ones solid, those
        still to pick dashed."""
        return [{"id": "hinges", "label": "Hinges", "visible": True, "width": 2.5, "over": True},
                {"id": "hinges_to_pick", "label": "Hinges to select", "visible": True,
                 "width": 2.0, "dash": True, "over": True}]

    def send_gizmos(self, sent: Dict[str, Any]) -> set:
        """Sends the hinges' lines that changed; the layers it shows."""
        tab = self.sim.tab
        self.follow_axes()
        bodies = [b["id"] for b in self.control_bodies()]
        picked = [(self.hinges[b]["from"], self.hinges[b]["to"]) for b in bodies
                  if b in self.hinges]
        self.guess_soon()
        to_pick = [self.guesses[b] for b in bodies if b not in self.hinges and b in self.guesses]
        shown = set()
        for lid, lines in (("hinges", picked), ("hinges_to_pick", to_pick)):
            if not lines:
                tab.clear_layer(lid)
                continue
            key = repr(lines)
            if sent.get(lid) != key:
                flat = [float(v) for a, b in lines for v in list(a) + list(b)]
                tab.layer({"id": lid, "kind": "lines"}, [
                    ("positions", "f32", 3, array("f", flat)),
                    ("counts", "u32", 1, array("I", [2] * len(lines))),
                ])
                sent[lid] = key
            shown.add(lid)
        return shown

    # -- settings ----------------------------------------------------------------

    def panel(self) -> dict:
        import common

        running = self.status in ("running", "waiting")
        controls = self.control_bodies()
        elevons: List[dict] = self.hinge_rows() if controls else [{
            "type": "note", "tone": "muted",
            "text": ("No body has the Control surface role. Give one that role in the "
                     "simulation.")}]
        elevons.append({"type": "number", "id": "travel", "label": "Travel", "value": self.travel,
                        "unit": "°", "decimals": 1, "disabled": running,
                        "tip": ("How far the elevons move each way. Sets the roll rate "
                                "at full stick.")})
        detail: List[dict] = [
            {"type": "choice", "id": "detail", "label": "", "value": self.detail, "disabled": running,
             "options": [{"value": k, "label": l, "tip": t} for k, l, t in DETAILS]}]
        note = None if common.REPLAY else engines_note()
        if note:
            detail.append({"type": "note", "tone": "muted", "text": note})
        sections = [
            {"title": "Elevons", "controls": elevons},
            {"title": "Speeds", "controls": [
                {"type": "number", "id": "top_speed", "label": "Up to", "value": self.top_speed,
                 "unit": "m/s", "decimals": 1, "disabled": running,
                 "tip": ("The highest speed the elevon trim is calculated for. When "
                         "empty, 2.5 times the lowest flying speed is used.")}]},
            {"title": "Detail", "controls": detail},
        ]
        if self.status == "running":
            foot: List[dict] = [{"type": "button", "action": "stop", "label": "Stop", "icon": "stop"}]
        elif self.status == "waiting":
            foot = [{"type": "note", "tone": "muted", "text": "Waiting for the run before it"},
                    {"type": "button", "action": "stop", "label": "Don't Run", "icon": "x"}]
        else:
            why = self.can_run()
            foot = [{"type": "button", "action": "run", "label": "Run %s" % self.name, "icon": "play",
                     "primary": True, "disabled": why is not None, "tip": why}]
            if self.error:
                if self.log:
                    foot.insert(0, {"type": "button", "action": "show_log", "label": "Show Log",
                                    "icon": "report", "tip": ("The details Flow saved about the problem")})
                foot.insert(0, {"type": "note", "tone": "error", "text": self.error})
            elif why:
                foot.insert(0, {"type": "note", "tone": "muted", "text": why})
            elif self.stopped:
                foot.insert(0, {"type": "note", "tone": "muted",
                                "text": "Stopped before the end. Run it again to get a report."})
        return {"node": self.id, "title": self.name, "subtitle": "in %s" % self.sim.name,
                "icon": "flight-analysis", "sections": sections, "foot": foot}

    def input(self, id: str, value: Any) -> None:
        if self.status in ("running", "waiting"):
            raise wire.RpcError("Stop the run to change its settings")
        if id.startswith("hinge:"):
            body = id[len("hinge:"):]
            if value is None:
                self.hinges.pop(body, None)
            else:
                hinge = clean_hinge(value)
                # a hinge along another surface, or well off this one
                # (the elevons turned about each
                # other's hinges floated off the wing)
                box = self.boxes.get(body)
                if box is not None:
                    off, near = hinge_off(hinge, box)
                    if off > near:
                        name = next((b.get("name") or b["id"] for b in self.control_bodies()
                                     if b["id"] == body), body)
                        raise wire.RpcError(("The selected line is %d mm from %s. Select "
                                             "the edge or axis %s rotates about.")
                                            % (round(off), name, name))
                self.hinges[body] = hinge
            self.error = None
        elif id == "travel":
            v = float(value) if value is not None else 15.0
            if not 0 < v <= 45:
                raise wire.RpcError("Type a travel between 0 and 45°")
            self.travel = v
        elif id == "top_speed":
            if value is not None and float(value) <= 0:
                raise wire.RpcError("The speed must be more than 0")
            self.top_speed = float(value) if value is not None else None
        elif id == "detail" and value in [k for k, _, _ in DETAILS]:
            self.detail = value
        else:
            raise wire.RpcError("Unknown setting %s" % id)

    def action(self, name: str) -> None:
        if name == "show_log":
            import tunnel

            tunnel.show_log(self.log)
            return
        raise wire.RpcError("Unknown action %s" % name)

    # -- running -----------------------------------------------

    def why_not_run(self) -> Optional[Tuple[str, str, Optional[str]]]:
        """Why it cannot run now: its Run's tip, the reason and what to do
        (a refusal's), or None: a wing, every control
        surface's hinge picked (a tool takes its input picked before it
        runs), and something that weighs."""
        sim = self.sim
        if not sim.wing_bodies():
            return ("Give a body the Wing role first",
                    "The analysis needs a wing, and no body has the Wing role.",
                    "In %s's Aircraft settings, give the wing's body the Wing role." % sim.name)
        missing = [b.get("name") or b["id"] for b in self.control_bodies() if b["id"] not in self.hinges]
        if missing:
            one = len(missing) == 1
            return ("Select %s first" % ("the hinge of %s" % missing[0] if one else "the hinges of %s" % and_list(missing)),
                    ("%s does not have a hinge yet." % missing[0]) if one
                    else ("%s do not have hinges yet." % and_list(missing)),
                    "Under Elevons in its settings, click %s, then select the edge or axis it rotates about in the view."
                    % ("the field of %s" % missing[0] if one else "the field of each one"))
        if sim.mass_kg() is None or sim.cg_point() is None:
            if self.tab.weighing:
                return ("Weighing the part. Wait a moment.", "Flow is still weighing the part.",
                        "Run it again in a moment.")
            return (("The part does not have a weight. Give the bodies materials, or "
                     "type the weight and the CG."),
                    "The part does not have a weight yet.",
                    "Give the bodies materials in the part, or type the weight and the CG in %s's settings."
                    % sim.name)
        return None

    def can_run(self) -> Optional[str]:
        """Why it cannot run now, in a few words (its Run's tip), or None."""
        w = self.why_not_run()
        return w[0] if w else None

    def check_runnable(self) -> None:
        """Refuses, saying why and what to do; the engines are found when
        it starts."""
        w = self.why_not_run()
        if w:
            raise wire.Refusal("Unable to run the %s" % self.name, w[1], w[2])
        return None

    def start(self, foam: Any) -> None:
        """Starts the run on a thread (the extension's queue says when)."""
        import common

        self.status = "running"
        self.error = None
        self.log = None
        self.stopped = False
        self.cancel = threading.Event()
        self.progress = {"message": STEP_WORDS["sections"], "fraction": 0.0, "stage": "sections"}
        self.started = time.monotonic()
        self.started_at = stamp(now()) if not common.REPLAY else None
        self.stage_times = {}
        self.cut = {}
        self.thread = threading.Thread(target=self._run, name="flow-flight", daemon=True)
        self.thread.start()

    def stop(self) -> None:
        if self.status == "running":
            self.cancel.set()
            self.progress["message"] = "Stopping"

    def _event(self, e: dict) -> None:
        """A step of the run: ``{"kind": "stage", "stage", "message",
        "fraction"}`` (the engines' progress mapped onto the bar)."""
        with self.tab.lock:
            stage = e.get("stage")
            if stage and stage != self.progress.get("stage"):
                self.stage_times[self.progress.get("stage") or "sections"] = time.monotonic() - self.started
                self.progress["stage"] = stage
            if e.get("message"):
                self.progress["message"] = e["message"]
            f = e.get("fraction")
            if isinstance(f, (int, float)):
                self.progress["fraction"] = max(float(f), self.progress.get("fraction") or 0.0)
        self.tab.send_view_soon()

    def engine_event(self, keep: Any = None) -> Any:
        """The engines' ``on_event(stage, fraction)`` as the run's events,
        kept by ``keep`` too (a recording)."""
        stages = {"Polars": "polars", "Stability": "stability", "Done": "stability"}

        def on(stage: str, f: float) -> None:
            st = stages.get(stage, "polars")
            e = {"kind": "stage", "stage": st, "message": STEP_WORDS[st],
                 "fraction": round(SECTIONS_SHARE + (1.0 - SECTIONS_SHARE) * max(0.0, min(1.0, f)), 4)}
            if keep is not None:
                keep(e)
            self._event(e)

        return on

    def aircraft(self) -> Tuple[Any, Any, Dict[str, Any]]:
        """The aircraft from the part and the simulation (on the run's
        thread: it asks the app for the sections and the bodies' meshes),
        its planform, and what the report keeps of it to draw."""
        import aircraft as aircraft_
        from flight.planform import join_fins

        sim, tab = self.sim, self.tab
        direction = sim.direction()
        wings, controls = sim.wing_bodies(), sim.control_bodies()
        names = {b["id"]: b.get("name") or b["id"] for b in solids(tab.part)}
        result = aircraft_.fetch_sections(tab.ext.peer, tab.session, wings + controls, direction)
        if self.cancel.is_set():
            from flow.foam import Cancelled

            raise Cancelled()
        hinges = {b: self.hinges[b] for b in controls if b in self.hinges}
        ac, pf = aircraft_.build(result, direction, wings, controls, hinges, names, None,
                                 name=sim.name or "Aircraft")
        fin_ids = [b["id"] for b in solids(tab.part) if sim.role(b) == "fin"]
        fin_wings, left_out, fin_cut = aircraft_.fins(tab.ext.peer, tab.session, fin_ids, direction,
                                                      pf.root_offset, names, pf.stations[-1])
        ac.wings += list(fin_wings)
        join_fins(ac)
        for b in [b for b in solids(tab.part) if sim.role(b) == "body"]:
            mesh = tab.mesh_or_none([b["id"]])
            if mesh is not None:
                ac.bodies.append(aircraft_.body_in_aircraft(names[b["id"]], mesh.positions, mesh.triangles,
                                                            direction, pf.root_offset))
        ac.mass = aircraft_.mass_for(tab.mass, direction, sim.mass_kg(), sim.cg_point(), pf.root_offset)
        ac.check()
        self.cut = {"stations": pf.cut, "surfaces": len(ac.controls)}
        surfaces = {}
        for b in controls:
            if b in hinges:
                surfaces[b] = {"name": names[b], "from": hinges[b]["from"], "to": hinges[b]["to"],
                               "mix": next((c.mix for c in ac.controls if c.name == names[b]), {})}
        root_le = pf.stations[0].leading_edge
        view = {
            "direction": direction, "root_offset": pf.root_offset,
            "stations": [[round(s.leading_edge[0], 6), round(s.leading_edge[1], 6),
                          round(s.leading_edge[2], 6), round(s.chord, 6)] for s in pf.stations],
            "surfaces": surfaces,
            "cg": [round(v, 6) for v in ac.mass.cg],
            "root_le": [round(v, 6) for v in root_le],
        }
        info = {"view": view, "left_out": left_out, "notes": list(pf.notes), "fin_cut": fin_cut,
                "fin_bodies": fin_ids, "openings": list(pf.openings),
                "bodies": wings + controls, "names": [names[b] for b in wings + controls],
                "weight": ac.mass.mass, "cg_mm": round((ac.mass.cg[0] - root_le[0]) * 1000.0, 1)}
        return ac, pf, info

    def request(self) -> Any:
        """What the engines are asked: the simulation's cruise (where the
        wing carries the weight at an easy lift), the settings."""
        from flight.analysis import Request
        from flight.model import Air

        return Request(air=Air(), speed=self.sim.cruise_speed(), travel=self.travel,
                       top_speed=self.top_speed, detail=self.detail)

    def _run(self) -> None:
        import aircraft as aircraft_
        import common
        import flight_recording
        from flow.foam import Cancelled

        report: Optional[Report] = None
        try:
            ac, pf, info = self.aircraft()
            self._event({"kind": "stage", "stage": "polars", "message": STEP_WORDS["polars"],
                         "fraction": SECTIONS_SHARE})
            request = self.request()
            if common.REPLAY:
                rec = self.tab.ext.flight_recording_for(info["names"])
                if rec is None:
                    raise ValueError("There is no recorded Flight Analysis of this part to play (replay mode)")
                results = flight_recording.replay(rec, self._event, self.cancel, pause_at=self.tab.ext.pause_at)
                # the recording's results are for its weight and balance
                ac.mass = flight_recording.aircraft(rec).mass
                info["weight"] = ac.mass.mass
                info["cg_mm"] = round((ac.mass.cg[0] - pf.stations[0].leading_edge[0]) * 1000.0, 1)
                info["view"]["cg"] = [round(v, 6) for v in ac.mass.cg]
            else:
                from flight.analysis import analyse

                polars, stability = engines()
                keep = flight_recording.Recorder() if common.RECORD_TO else None
                if keep is not None:
                    flight_recording.inputs(common.RECORD_TO, ac, request)
                # a watchdog: an engine that never returns (flow5 can stall
                # on a section) stops the run in words
                late = threading.Event()

                def overdue() -> None:
                    late.set()
                    self.cancel.set()

                watchdog = threading.Timer(LIMITS.get(self.detail, LIMITS["careful"]), overdue)
                watchdog.daemon = True
                watchdog.start()
                try:
                    with tempfile.TemporaryDirectory(prefix="cad-flight-") as work:
                        results = analyse(polars, ac, request, work,
                                          self.engine_event(keep.keep if keep else None), self.cancel,
                                          stability=stability)
                except Cancelled:
                    if late.is_set():
                        raise ValueError(("The run was stopped after %s, because the "
                                          "engines had not finished. flow5 can get stuck "
                                          "on a section it cannot solve.") % minutes(LIMITS[self.detail]))
                    raise
                finally:
                    watchdog.cancel()
                if keep is not None:
                    names = {b["id"]: b.get("name") or b["id"] for b in solids(self.tab.part)}
                    flight_recording.record(common.RECORD_TO, ac, request, keep.events, results,
                                            {"polars": who(polars), "stability": who(stability)},
                                            info["names"], note=self.tab.part.get("label", ""),
                                            fin_sections=flight_recording.by_name(info["fin_cut"], names))
            report = Report(new_id("r"), stamp(now()), "", self.summary_of(results, info, ac))
            with self.tab.lock:
                self.reports.insert(0, report)
                self.status = "idle"
                self.progress = {}
        except Cancelled:
            with self.tab.lock:
                self.status = "idle"
                self.error = None
                self.stopped = True
                self.progress = {}
        except wire.RpcError as e:
            with self.tab.lock:
                self.status = "idle"
                self.error = aircraft_.section_error(e)
        except ValueError as e:
            with self.tab.lock:
                self.status = "idle"
                self.error = str(e)
        except Exception:  # a bug: say so, keep the extension alive
            import tunnel

            log = tunnel.fault_log()
            with self.tab.lock:
                self.status = "idle"
                self.error = tunnel.FAULT
                self.log = log
        self.tab.run_finished(self, report)

    def summary_of(self, results: Any, info: dict, ac: Any) -> dict:
        """What the report keeps in the part's file: the results whole,
        the settings it ran with, the weight and CG flown, the stall
        estimate, and what the view draws from (the stations, the hinges)."""
        summary = {"kind": "flight", "results": results.to_json(), "detail": self.detail,
                   "settings": {"travel": self.travel, "top_speed": self.top_speed},
                   "weight": info["weight"], "cg": info["cg_mm"], "view": info["view"],
                   # the aim it ran with: its report says it, not today's
                   "aim": getattr(self.sim, "aim", None),
                   "left_out": info["left_out"], "notes": info["notes"], "bodies": info["bodies"],
                   "seconds": round(float(results.seconds), 2),
                   # what playing its flight needs (flight_motion): the mass and
                   # its spread, the control surfaces, aircraft axes, the root
                   # at y = 0
                   "aircraft": {"name": ac.name, "mass": ac.mass.to_json(),
                                "controls": [c.to_json() for c in ac.controls]}}
        stall = stall_estimate(results, ac)
        if stall is not None:
            summary["stall"] = stall
        try:
            # the wing as the polars' engine flew it (Wing Geometry)
            summary["geometry"] = flight_geometry.flown(ac, info.get("openings") or [], results.engine,
                                                        self.request().air)
        except Exception:  # a bug: the report stands without the plot
            import traceback

            traceback.print_exc()
        return summary

    def time_left(self) -> Optional[str]:
        import common

        f = self.progress.get("fraction") or 0.0
        if common.REPLAY or f < 0.1 or self.status != "running":
            return None
        elapsed = time.monotonic() - self.started
        return "%s left" % minutes(elapsed * (1.0 - f) / f)

    def running_panel(self) -> dict:
        """The right pane while it runs: the bar and the steps ticked."""
        import common

        p = self.progress
        stage = p.get("stage") or "sections"
        order = [k for k, _ in STEPS]
        here = order.index(stage) if stage in order else 0
        steps = []
        last = 0.0
        for i, (k, label) in enumerate(STEPS):
            state = "done" if i < here else ("running" if i == here else "waiting")
            words = []
            if k == "sections" and self.cut:
                n = self.cut.get("surfaces", 0)
                words.append("%d sections · %d control surface%s" % (self.cut.get("stations", 0), n,
                                                                       "" if n == 1 else "s"))
            t = self.stage_times.get(k)
            if state == "done" and t is not None:
                if not common.REPLAY:
                    words.append("%s s" % fmt(max(0.0, t - last), 2))
                last = t
            steps.append({"label": label, "detail": " · ".join(words) or None, "state": state})
        sub = [self.detail_label()]
        if self.started_at:
            sub.insert(0, "Started %s" % self.started_at[-5:])
        left = self.time_left()
        if left:
            sub.append("about %s" % left)
        return {"node": self.id, "title": "%s · running" % self.name,
                "subtitle": "%s · %s" % (self.sim.name, " · ".join(sub)), "icon": "flight-analysis",
                "actions": [{"action": "stop", "label": "Stop", "icon": "stop"}],
                "sections": [{"controls": [
                    {"type": "progress", "label": p.get("message") or "Running", "fraction": p.get("fraction")},
                    {"type": "steps", "steps": steps}]}]}

    # -- a report ---------------------------------------------------------------

    def aim_label(self, aim: Optional[str] = None) -> Optional[str]:
        """The aim's words: ``aim`` (a run's), else the simulation's."""
        from sims import AIMS

        return dict((k, l) for k, l, _, _ in AIMS).get(aim or getattr(self.sim, "aim", ""), None)

    def report_panel(self, r: Report, shown: Optional[str] = None) -> dict:
        """The report in the right pane; ``shown``: the plot showing (its
        sections say "In the view")."""
        s = r.summary or {}
        results = s.get("results") or {}
        notes = []
        stall = s.get("stall")
        if stall and stall.get("source") == "assumed":
            notes.append({"type": "note", "tone": "muted",
                          "text": ("The stall speed is a rough value. It assumes a "
                                   "maximum lift coefficient of %s, which is usual for a "
                                   "flying wing.") % fmt(stall.get("CL") or 0.0, 2)})
        estimate = {"speed": stall["speed"], "peaked": True} if stall and stall.get("speed") else None
        motions = getattr(self.tab, "motions", None)
        extra: Dict[str, Any] = {}
        if motions is not None:
            extra = {"disturb": motions.flown_section(r), "mode_buttons": motions.mode_buttons(r, shown),
                     "speed_playhead": motions.speed_playhead(r)}
        sections = flight_report.sections(results, self.aim_label(s.get("aim")), stall_estimate=estimate,
                                          speed_notes=notes, run=self.run_section(r),
                                          weight=s.get("weight"), span=self.span_section(r),
                                          geometry=self.geometry_section(r), **extra)
        # a plot's section carries the plot's name, as its row in the tree
        # does
        plotted = {"Balance": "balance", "Lift Along the Span": "span", "Elevons to trim against speed": "trim",
                   "Wing Geometry": "geometry",
                   "Speed Range": "speed_range", "Disturb": "disturb", "Flight Modes": "flight_modes"}
        # a motion's section is "In the view" only while it plays: one that
        # cannot says so in its tool pane
        moving = ("speed_range", "disturb", "flight_modes")
        sections = [plots.section(sec, r.id, plotted[sec.get("title")], shown,
                                  motions is None or plotted[sec.get("title")] not in moving
                                  or motions.active(r, plotted[sec.get("title")]))
                    if sec.get("title") in plotted else sec for sec in sections]
        return {"node": r.id, "title": r.name or "Report · %s" % when_long(r.when),
                "subtitle": "%s · %s · %s" % (self.sim.name, self.name, self.detail_label(s.get("detail"))),
                "icon": "report",
                "actions": [
                    {"action": "compare", "label": "Compare…", "disabled": True,
                     "tip": "Not supported yet"},
                    {"action": "export", "label": "Export", "icon": "export", "size": "small",
                     "disabled": True, "tip": "Not supported yet"},
                ],
                "sections": sections}

    def span_section(self, r: Report) -> dict:
        """Where along the span the wing stalls first (the plot Lift Along
        the Span draws the lift at the trim)."""
        lift = span_lift(r.summary or {})
        if not lift:
            return {"title": "Lift Along the Span", "controls": [{
                "type": "note", "tone": "muted", "text": no_span_lift(r.summary or {})}]}
        controls: List[dict] = []
        first = lift.get("stalls_first")
        if first:
            controls.append({"type": "values", "rows": [
                {"label": "Stalls first", "value": "%d%%" % round(100 * first["share"]),
                 "unit": "of the way to the tip", "tip": "Where the lift is highest for the chord"}]})
            controls.append({"type": "note", "tone": "muted",
                             "text": ("Where the lift is highest for the chord. This is "
                                      "rough, because the maximum lift of each section "
                                      "is not calculated.")})
        controls.append({"type": "note", "tone": "muted", "text": ("The lift along the span at trim")})
        return {"title": "Lift Along the Span", "controls": controls}

    def geometry_controls(self, r: Report) -> List[dict]:
        """What Wing Geometry says, in the report and its tool pane: how many sections the engines fly a side, and what
        Flow changed of the part's shape for them."""
        g = (r.summary or {}).get("geometry")
        if not g or not g.get("wings"):
            return [{"type": "note", "tone": "muted",
                     "text": ("This report does not contain the wing geometry. Run the "
                              "analysis again.")}]
        wings = g["wings"]
        main = next((w for w in wings if w.get("kind") == "main"), wings[0])
        engine = "flow5" if g.get("engine") == "flow5" else wire.APP + "'s estimate"
        controls: List[dict] = [{"type": "values", "rows": [
            {"label": "Sections", "value": "%d" % len(main.get("stations") or []), "unit": "a side",
             "tip": "The wing sections that %s uses, including the ends of the control surfaces" % engine}]}]
        controls += [{"type": "note", "tone": "warning", "text": n} for n in flight_geometry.notes(g)]
        controls.append({"type": "note", "tone": "muted",
                         "text": ("The wing as %s analyses it. Each section is a curve "
                                  "on the part, and marks show where Flow changed the "
                                  "shape.") % engine})
        return controls

    def geometry_section(self, r: Report) -> dict:
        return {"title": "Wing Geometry", "controls": self.geometry_controls(r)}

    def geometry_lines(self, r: Report) -> Optional[Dict[str, Any]]:
        """The plot's lines in the part's frame (``flight_geometry.drawn``)."""
        s = r.summary or {}
        view = s.get("view") or {}
        return flight_geometry.drawn(s.get("geometry") or {}, view.get("direction") or "+y",
                                     float(view.get("root_offset") or 0.0))

    # -- the plots' tool panes --------------------------------------

    def plot_panel(self, r: Report, key: str) -> Optional[dict]:
        """The tool pane of one of the report's plots, at the view's
        bottom left while it shows."""
        defs = {k: (label, icon) for k, label, icon in plots.FLIGHT}
        if key not in defs:
            return None
        label, icon = defs[key]
        p: Dict[str, Any] = {"node": plots.plot_id(r.id, key), "title": label, "icon": icon,
                             "subtitle": plots.subtitle(r, self)}
        s = r.summary or {}
        f = s.get("results") or {}
        motions = self.tab.motions
        sections: List[dict] = []
        if key == "balance":
            rows = []
            view = s.get("view") or {}
            cg, le = view.get("cg"), view.get("root_le")
            if cg is not None and le is not None:
                rows.append({"label": "CG", "value": "%d" % round((cg[0] - le[0]) * 1000.0), "unit": "mm"})
                if f.get("neutral_point") is not None:
                    rows.append({"label": "Neutral point", "value": "%d" % round((f["neutral_point"] - le[0]) * 1000.0),
                                 "unit": "mm"})
            if f.get("static_margin") is not None:
                rows.append({"label": "Static margin", "value": "%d%%" % round(100 * f["static_margin"])})
            controls: List[dict] = [{"type": "values", "rows": rows}] if rows else []
            controls.append({"type": "note", "tone": "muted",
                             "text": ("The CG and the neutral point of this run, on the "
                                      "wing root, measured from its leading edge")})
            sections.append({"controls": controls})
        elif key == "span":
            lift = span_lift(s)
            first = (lift or {}).get("stalls_first")
            sections.append({"controls": [{"type": "note", "tone": "muted", "text": (
                ("The lift along the span at trim. The dot shows where the wing stalls "
                 "first, %d%% of the way to the tip.")
                % round(100 * first["share"])) if first else
                "The lift along the span at trim" if lift else no_span_lift(s)}]})
        elif key == "geometry":
            sections.append({"controls": self.geometry_controls(r)})
        elif key == "trim":
            trim = f.get("cruise") or f.get("trim_neutral") or {}
            pitch = float(trim.get("pitch") or 0.0)
            rows = []
            if trim.get("speed"):
                rows.append({"label": "Trims at", "value": fmt(trim["speed"], 3), "unit": "m/s"})
                rows.append({"label": "Nose", "value": "%s° up" % fmt(trim.get("alpha", 0.0), 2)})
                rows.append({"label": "Elevons", "value": "level" if abs(pitch) < 0.05 else
                             "%s° %s" % (fmt(abs(pitch), 2), "down" if pitch > 0 else "up")})
            controls = [{"type": "values", "rows": rows}] if rows else []
            controls.append({"type": "note", "tone": "muted",
                             "text": ("The elevons at their trim position, with their "
                                      "modelled position shown faintly")})
            sections.append({"controls": controls})
        elif key == "speed_range":
            ss = plots.settings(r, "speed_range")
            if motions.speed_playhead(r):
                sections.append({"controls": [{"type": "playback", "layer": SPEEDS_LAYER}]})
            else:
                # while the reason holds
                sections.append({"controls": [motions.warning_row(key, motions.speeds_why)]})
            sections.append({"title": "Also show", "controls": [
                {"type": "switch", "id": "markers", "label": "CG and neutral point", "value": bool(ss["markers"])},
                {"type": "switch", "id": "surfaces", "label": "Elevons", "value": bool(ss["surfaces"])},
                {"type": "note", "tone": "muted", "text": ("Drag the speed, or play it from the "
                                                           "stall speed up")}]})
        elif key == "disturb":
            active = motions.active(r, key)
            # what cannot fly, at the top while the reason holds
            warning = [motions.warning_row(key, motions.why)] if not active and motions.why else []
            sections.append({"controls": warning + motions.disturb_controls(self, r)})
            if active:
                sections.append({"controls": [{"type": "playback", "layer": MOTION_LAYER}]})
            # never greyed: what cannot fly says why when pressed
            p["foot"] = [{"type": "button", "action": "fly", "label": "Fly Again", "icon": "play"}]
        elif key == "flight_modes":
            # the modes, each with Play, the one shown lit; what cannot play at the
            # top while the reason holds
            from flight import motion

            names = [m.get("name") for m in f.get("modes") or [] if m.get("name") in motion.TITLES]
            mode = motions.mode_of(r)
            active = motions.active(r, key)
            buttons = motions.mode_buttons(r, key)
            controls = [motions.warning_row(key, motions.why)] if not active and motions.why else []
            if names:
                controls.append({"type": "list", "rows": [
                    {"label": motion.TITLES[n], "selected": n == mode, "button": buttons[n]} for n in names]})
            else:
                controls.append({"type": "note", "tone": "muted", "text": ("This analysis does not have any flight "
                                                                           "modes")})
            hint = {"type": "note", "tone": "muted", "text": ("Click a mode to play it on the part in "
                                                              "the view")}
            if active:
                sections.append({"controls": controls})
                sections.append({"controls": [{"type": "playback", "layer": MOTION_LAYER}, hint]})
            else:
                sections.append({"controls": controls + [hint]})
        p["sections"] = sections
        return p

    def plot_input(self, r: Report, key: Optional[str], id: str, value: Any) -> None:
        raise wire.RpcError("There is no setting called %s here" % id)

    def plot_action(self, r: Report, key: Optional[str], name: str) -> None:
        raise wire.RpcError("Unknown action %s" % name)

    def run_section(self, r: Report) -> dict:
        s = r.summary or {}
        settings = s.get("settings") or {}
        rows = [{"label": "Detail", "value": self.detail_label(s.get("detail"))}]
        if s.get("weight"):
            rows.append({"label": "Weight", "value": "%d" % round(1000.0 * s["weight"]), "unit": "g"})
        if s.get("cg") is not None:
            rows.append({"label": "CG", "value": "%d" % round(s["cg"]), "unit": "mm",
                         "tip": "Behind the wing root's leading edge"})
        if settings.get("travel"):
            rows.append({"label": "Elevons' travel", "value": fmt(settings["travel"], 2), "unit": "°"})
        if s.get("seconds") is not None:
            rows.append({"label": "Time", "value": "%s s" % fmt(s["seconds"], 2)})
        notes = []
        left = s.get("left_out") or []
        if left:
            notes.append({"type": "note", "tone": "warning",
                          "text": ("%s could not be read across %s span, so %s left out. "
                                   "The yaw stability, Dutch roll and spiral do not "
                                   "include %s.") % (
                                      and_list(left), "its" if len(left) == 1 else "their",
                                      "it is" if len(left) == 1 else "they are",
                                      "it" if len(left) == 1 else "them")})
        for n in s.get("notes") or []:
            notes.append({"type": "note", "tone": "muted", "text": n})
        return flight_report.run_section(rows, s.get("results") or {}, notes)

    def status_of(self, r: Report) -> Optional[str]:
        """The status bar's line for its report: the margin, where it trims,
        best glide."""
        f = (r.summary or {}).get("results") or {}
        parts = []
        if f.get("static_margin") is not None:
            parts.append("Static margin %d%%" % round(100 * f["static_margin"]))
        trim = f.get("cruise") or f.get("trim_neutral")
        if trim:
            parts.append("trims at %s m/s" % fmt(trim.get("speed", 0.0), 3))
        glide = f.get("best_glide")
        if glide and glide.get("CD"):
            parts.append("best glide 1 : %d" % round(glide["CL"] / glide["CD"]))
        return " · ".join(parts) or None

    def stale(self, r: Report) -> bool:
        return False

    def draws_kept(self, r: Report) -> bool:
        return False

    def drawable(self, r: Report) -> bool:
        return True

    # -- what a report draws in the view ---------------------------------------------

    def trim_deflections(self, r: Report) -> Dict[str, float]:
        """Each surface's deflection at the trim (degrees, trailing edge
        down positive): its mix times the pilot's inputs there."""
        s = r.summary or {}
        trim = (s.get("results") or {}).get("cruise") or {}
        inputs = {"pitch": float(trim.get("pitch") or 0.0)}
        out = {}
        for body, surf in ((s.get("view") or {}).get("surfaces") or {}).items():
            mix = surf.get("mix") or {}
            out[body] = sum(float(mix.get(k, 0.0)) * v for k, v in inputs.items())
        return out

    def body_looks(self, r: Report, key: Optional[str]) -> Dict[str, str]:
        """The elevons as they are, ghosted, while Trim shows them turned
        to their trim."""
        if key != "trim":
            return {}
        return {b: "ghost" for b in self.trim_deflections(r) if (r.id, b) in self.trimmed}

    def layer_meta(self, r: Report, key: Optional[str]) -> List[dict]:
        """The plot showing's layers: Balance's CG and neutral point, Lift
        Along the Span's lift with where it stalls first, Trim's elevons
        at their trim, Wing Geometry's sections (the motions' are
        ``flight_motion``'s)."""
        layers: List[dict] = []
        if key == "geometry":
            drawn = self.geometry_lines(r)
            if drawn:
                # the key card is narrow (150): its words short
                key_rows = [{"symbol": "line", "label": "Sections flown"},
                            {"symbol": "line", "tone": "muted", "label": "Section edges"}]
                if drawn["changed"] or drawn["marks"]:
                    key_rows.append({"symbol": "line", "tone": "warning", "label": "Changed by Flow"})
                layers.append({"id": "geometry_edges", "label": "Wing geometry: the edges", "visible": True,
                               "tone": "muted", "width": 1.2, "over": True})
                layers.append({"id": "geometry_sections", "label": "Wing geometry: the sections", "visible": True,
                               "width": 1.6, "over": True, "key": key_rows})
                if drawn["changed"]:
                    layers.append({"id": "geometry_changed", "label": "Wing geometry: changed for the engines",
                                   "visible": True, "tone": "warning", "width": 2.5, "over": True})
                if drawn["marks"]:
                    layers.append({"id": "geometry_marks", "label": "Changes", "visible": True,
                                   "marks": [{"id": "geometry_%d" % i, "at": m["at"], "symbol": "dot",
                                              "tone": "warning", "label": m["label"]}
                                             for i, m in enumerate(drawn["marks"])]})
        elif key == "span":
            lift = span_lift(r.summary or {})
            if lift:
                layers.append({"id": "span_base", "label": "Lift along the span: the quarter-chord line",
                               "visible": True, "dash": True, "tone": "muted", "width": 1.2, "over": True})
                layers.append({"id": "span_lift", "label": "Lift Along the Span", "visible": True, "width": 2.5,
                               "over": True})
                marks = [{"id": "span", "at": lift["peak"], "symbol": "dot", "label": "Lift along the span, at trim"}]
                first = lift.get("stalls_first")
                if first:
                    marks.append({"id": "stall", "at": first["at"], "symbol": "dot", "tone": "warning",
                                  "label": "Stalls first here, %d%% out" % round(100 * first["share"])})
                layers.append({"id": "span_marks", "label": "Where it stalls first", "visible": True, "marks": marks})
        elif key == "trim":
            if any((r.id, b) in self.trimmed for b in self.trim_deflections(r)):
                layers.append({"id": "elevons_trim", "label": "Elevons at trim", "visible": True})
        elif key == "balance":
            marks = self.balance_marks(r)
            if marks:
                layers.append({"id": "report_balance", "label": "CG and neutral point", "visible": True,
                               "marks": marks})
        return layers

    def balance_marks(self, r: Report) -> List[dict]:
        """The run's CG and its neutral point on the root (no handle: the
        run is what it is)."""
        from flight.planform import aircraft_to_part

        s = r.summary or {}
        view = s.get("view") or {}
        f = s.get("results") or {}
        cg, le, np_x = view.get("cg"), view.get("root_le"), f.get("neutral_point")
        if cg is None or le is None or np_x is None:
            return []
        direction, off = view.get("direction") or "+y", float(view.get("root_offset") or 0.0)

        def at(x: float) -> List[float]:
            return [round(v, 3) for v in aircraft_to_part((x, off, cg[2]), direction)]

        return [{"id": "cg", "at": at(cg[0]), "symbol": "cg", "tone": "info",
                 "label": "CG %d mm" % round((cg[0] - le[0]) * 1000.0)},
                {"id": "neutral", "at": at(np_x), "symbol": "diamond",
                 "label": "Neutral point %d mm" % round((np_x - le[0]) * 1000.0)}]

    def send_layers(self, r: Report, key: Optional[str], sent: Dict[str, Any]) -> None:
        tab = self.tab
        for lid in ("pressure", "slice", "streamlines", "tunnel", "seeds"):
            tab.clear_layer(lid)
        shown = self.send_report_layers(r, key, sent)
        for lid in REPORT_LAYERS:
            if lid not in shown:
                tab.clear_layer(lid)

    def send_report_layers(self, r: Report, key: Optional[str], sent: Dict[str, Any]) -> set:
        """Sends the plot showing's lines and surfaces that changed; the
        layers it shows."""
        tab = self.tab
        shown = set()
        lift = span_lift(r.summary or {}) if key == "span" else None
        if lift:
            for lid, line in (("span_lift", lift["curve"]), ("span_base", lift["base"])):
                k = (r.id, repr(line))
                if sent.get(lid) != k:
                    tab.layer({"id": lid, "kind": "lines"}, [
                        ("positions", "f32", 3, array("f", [float(v) for p in line for v in p])),
                        ("counts", "u32", 1, array("I", [len(line)]))])
                    sent[lid] = k
                shown.add(lid)
        drawn = self.geometry_lines(r) if key == "geometry" else None
        if drawn:
            for lid, part in (("geometry_edges", "edges"), ("geometry_sections", "sections"),
                              ("geometry_changed", "changed")):
                lines = drawn[part]
                if not lines:
                    continue
                k = (r.id, lid)
                if sent.get(lid) != k:
                    tab.layer({"id": lid, "kind": "lines"}, [
                        ("positions", "f32", 3, array("f", [float(v) for line in lines for p in line for v in p])),
                        ("counts", "u32", 1, array("I", [len(line) for line in lines]))])
                    sent[lid] = k
                shown.add(lid)
        if key == "trim":
            turns = self.trim_deflections(r)
            have = [(b, self.trimmed[(r.id, b)]) for b in turns if (r.id, b) in self.trimmed]
            if len(have) < len(turns):
                self.trim_soon(r)
            if have:
                k = (r.id, tuple(b for b, _ in have))
                if sent.get("elevons_trim") != k:
                    pos, tri = array("f"), array("I")
                    for _, (p, t) in have:
                        base = len(pos) // 3
                        pos.extend(p)
                        tri.extend(base + i for i in t)
                    tab.layer({"id": "elevons_trim", "kind": "surface"}, [
                        ("positions", "f32", 3, pos), ("triangles", "u32", 3, tri)])
                    sent["elevons_trim"] = k
                shown.add("elevons_trim")
        return shown

    def trim_soon(self, r: Report) -> None:
        """Each control surface's mesh turned about its hinge to the trim,
        on a thread (``part.mesh``); then the view again."""
        if self.trimming:
            return
        tab = self.tab
        view = (r.summary or {}).get("view") or {}
        surfaces = view.get("surfaces") or {}
        ids = {b["id"] for b in solids(tab.part)}
        todo = [(b, d) for b, d in self.trim_deflections(r).items() if (r.id, b) not in self.trimmed and b in ids]
        if not todo:
            return
        self.trimming = True

        def work() -> None:
            import aircraft as aircraft_

            span = aircraft_.span_direction(view.get("direction") or "+y")
            made: Dict[Tuple[str, str], Tuple[array, array]] = {}
            try:
                for body, deflection in todo:
                    mesh = tab.mesh_for([body])
                    if mesh is None:
                        continue
                    a, b = trim_turn(surfaces[body], span)
                    made[(r.id, body)] = (rotate(mesh.positions, a, b, deflection),
                                          array("I", mesh.triangles))
                # all at once: a view made meanwhile shows them all or none
                # (one elevon ghosted, the other not)
                self.trimmed.update(made)
            except Exception as e:  # the part changed under it, the host went
                print("flow: elevons at trim: %s" % e, file=sys.stderr)
            finally:
                self.trimming = False
                try:
                    tab.send_layers()
                finally:
                    tab.send_view()

        threading.Thread(target=work, name="flow-trim", daemon=True).start()


def stall_estimate(results: Any, ac: Any) -> Optional[dict]:
    """The stall speed a quick analysis gives (``flight.motion.stall``, as
    the speed scrubber takes it): where its trimmed lift peaks, else where
    the wing needs a flying wing's usual most lift (the quick engines'
    lift does not peak). ``{"speed", "source", "CL"}``, or None."""
    from flight import motion
    from flight.analysis import ControlPower
    from flight.model import Air

    if not results.polar or ac.mass is None:
        return None
    pitch = results.control_power.get("pitch")
    if pitch is None or abs(pitch.Cm) < 1e-9:
        pitch = ControlPower(Cm=1e9)  # no elevons: the polar untrimmed
    try:
        got = motion.stall(results, pitch, ac, Air())
    except (ValueError, ZeroDivisionError):
        return None
    speed = got.get("speed")
    if not speed or not math.isfinite(speed):
        return None
    return {"speed": round(speed, 3), "source": got.get("source"), "CL": got.get("CL")}


__all__ = ["FlightAnalysis", "KIND", "TITLE", "span_lift", "stall_estimate"]
