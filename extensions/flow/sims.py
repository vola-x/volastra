"""Simulations: the top of the Flow tab's tree.

A simulation holds what its analyses share (where the air comes from,
which bodies are in it) and the analyses themselves. Two kinds so far:

- **General**: a part in a wind tunnel, as the first Flow Study was: air
  from a side, air or water, on the ground or in free air, the solid
  bodies in or out.
- **Flight** (fixed-wing drones first): the aircraft (where its nose
  points, what each body is), its weight and balance (weight and centre
  of gravity from the part's materials, ``part.mass``, or typed), what to
  aim the static margin at, and the air. The balance:
  the wing cut from the part's mesh in Flow's own process (the Wing and
  Control surface bodies, ``aircraft.mesh_sections``, ``meshcut``,
  the engine's exact ``part.sections`` held it 20 to 30 s
  on a real aircraft, and the Flight Analysis keeps it) with its
  winglets or fins (the Fin bodies cut along their own span), its neutral point from the built-in lattice
  (``flight.balance.quick_balance``, on a thread), the static margin
  with its band and verdict, the CG range and the CG to aim for; in the
  view the CG with a handle that drags it along the root (the margin
  follows at once, ``Balance.with_cg``), the neutral point and the mean
  chord with the CG range. The CG is measured as builders do, behind
  the wing root's leading edge. The part is weighed once after each
  change (``tab.FlowTab.weigh``), not each time the simulation is
  selected.

Water simulations are later (submerged flow only).

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import sys
import threading
from typing import Any, Dict, List, Optional

import wire
from common import AXES, FLUIDS, SIDES, body_name, direction_of, fmt, new_id, solids

KINDS = ("general", "flight")
TITLES = {"general": "General", "flight": "Flight"}

# A body's part in an aircraft (the Flight simulation's Aircraft section).
ROLES = [
    ("wing", "Wing", "Makes the lift"),
    ("control", "Control surface", "Moves to steer, such as an elevon, aileron, flap or rudder"),
    ("fin", "Fin", "Keeps the nose into the wind, such as a winglet or fin"),
    ("body", "Body", "In the air and makes drag, such as a pod or canopy"),
    ("out", "Left out", "Not in the air, such as a folded propeller or a body inside another"),
]
ROLE_WORDS = [  # a body's name says what it probably is
    ("control", ("elevon", "aileron", "flap", "rudder", "elevator", "ruddervator")),
    ("fin", ("winglet", "fin", "tail")),
    ("wing", ("wing",)),
    ("out", ("propeller", "prop", "spinner")),
]
# A body inside another (a pod's camera): its weight counts, it is not in
# the air. Found from the part's shape (``inside``), not one of ROLES.
INSIDE = "inside"
AIMS = [
    ("cautious", "Cautious", 0.15, ("A static margin of 15%. Steady and forgiving, for a "
                                    "first flight.")),
    ("allround", "All-round", 0.10, "A static margin of 10%. Stable and still responsive."),
    ("lively", "Lively", 0.05, ("A static margin of 5%. Responds quickly and needs a "
                                "steady hand.")),
]
AIRS = [("sea_level", "Sea level, 15 °C", "The standard atmosphere at sea level: 1.225 kg/m³")]
# The static margin's band (the design's: red to 0, amber to 5%, green to
# 15%, amber past it), its words, and the scale it is drawn on.
BAND_TONES = {"unstable": "error", "low": "warning", "good": "good", "high": "warning", "unknown": "muted"}
BAND_WORDS = {"unstable": "unstable", "low": "barely stable", "good": "stable", "high": "very stable",
              "unknown": ""}
MARGIN_SCALE = (-0.05, 0.25)
# Where the neutral point's moments are taken: a CG as models usually
# have it, this share of the mean chord behind its leading edge.
PROBE_CG = 0.18
MARGIN_ZONES = [(-0.05, 0.0, "error"), (0.0, 0.05, "warning"), (0.05, 0.15, "good"), (0.15, 0.25, "warning")]
# The Flight Analysis is built: the bar offers it on a
# Flight simulation and Add takes it.
FLIGHT_ANALYSIS_BUILT = True


def flight_analysis_addable() -> bool:
    """Whether Add takes a Flight Analysis: once it is built (before that,
    under the harness and in tests only, so its settings could be tried
    while the bar showed it greyed)."""
    import common

    return FLIGHT_ANALYSIS_BUILT or common.REPLAY


def guess_role(name: str) -> str:
    low = name.lower()
    for role, words in ROLE_WORDS:
        if any(w in low for w in words):
            return role
    return "body"


class Simulation:
    """What every kind shares: its name, its analyses, the reference
    lengths measured from the part for the bodies it puts in the air."""

    kind = ""

    def __init__(self, tab: Any, saved: Optional[dict] = None):
        saved = saved or {}
        self.tab = tab
        self.id: str = saved.get("id") or new_id("s")
        self.name: str = saved.get("name") or ""
        self.analyses: List[Any] = []
        # the frontal area (m²) and the length along the flow (m), measured
        # from the part's mesh on a thread
        self.computed: Dict[str, float] = {}
        self.computing = False
        self.computed_for: Optional[tuple] = None

    # -- what the analyses ask ----------------------------------------------

    def direction(self) -> str:
        raise NotImplementedError

    def fluid(self) -> str:
        return "air"

    def ground(self) -> bool:
        return False

    def chosen_bodies(self) -> List[str]:
        """The solid bodies in the air (ids)."""
        raise NotImplementedError

    def side_label(self) -> str:
        d = self.direction()
        return dict((dd, lbl) for _, lbl, dd in SIDES).get(d, "Front").lower()

    # -- the tree and the view ------------------------------------------------

    def summary(self) -> Optional[str]:
        if not any(a.reports for a in self.analyses):
            return "No runs"
        return None

    def headline(self) -> Optional[dict]:
        return None

    def node(self) -> dict:
        n = {"id": self.id, "kind": "simulation", "label": self.name,
             "icon": "flow" if self.kind == "general" else "flight",
             "rename": True, "delete": True,
             "children": [a.node() for a in self.analyses]}
        head = self.headline()
        if head:
            n["headline"] = head
        else:
            n["summary"] = self.summary()
        return n

    def panel(self) -> dict:
        raise NotImplementedError

    def picks(self) -> Dict[str, str]:
        """What a click on each solid in the view does while this is
        selected."""
        part = self.tab.part
        chosen = set(self.chosen_bodies())
        return {
            b["id"]: ("Leave %s out of the simulation" if b["id"] in chosen
                      else "Put %s back in the simulation") % (b.get("name") or b["id"])
            for b in solids(part)
        }

    def body_looks(self) -> Dict[str, str]:
        """What is not in the air, a ghost: solids left out, and surfaces
        (never in)."""
        chosen = set(self.chosen_bodies())
        return {b["id"]: "ghost" for b in self.tab.part.get("bodies", []) if b["id"] not in chosen}

    def state(self) -> dict:
        return {"id": self.id, "kind": self.kind, "name": self.name,
                "analyses": [a.state() for a in self.analyses]}

    # -- measuring the part ---------------------------------------------------

    def ref_key(self) -> tuple:
        return (int(self.tab.part.get("revision", 0)), self.direction(), tuple(self.chosen_bodies()))

    def measure(self) -> None:
        """The frontal area and the length along the flow of the bodies in
        the air, on a thread (a big part takes a moment). Asked while it
        measures, it measures again once done if the part or the bodies
        changed meanwhile."""
        key = self.ref_key()
        with self.tab.lock:
            if self.computed_for == key or self.computing:
                return
            self.computing = True

        def work() -> None:
            import flow

            try:
                mesh = self.tab.mesh_for(self.chosen_bodies())
                if mesh is None or len(mesh.triangles) == 0:
                    self.computed = {}
                else:
                    d = self.direction()
                    self.computed = {
                        "area": flow.frontal_area(mesh, d) * 1e-6,
                        "length": flow.length_along(mesh, d) * 1e-3,
                    }
                self.computed_for = key
            except Exception as e:
                print("flow: reference: %s" % e, file=sys.stderr)
            finally:
                with self.tab.lock:
                    self.computing = False
                    again = self.ref_key() != key
                if again:
                    self.measure()
                self.tab.send_layers()
                self.tab.send_view()

        threading.Thread(target=work, name="flow-reference", daemon=True).start()

    def forget_measures(self) -> None:
        self.computed = {}
        self.computed_for = None

    def bodies_section(self, running: bool) -> List[dict]:
        part = self.tab.part
        if not solids(part):
            return [{"controls": [{
                "type": "note", "tone": "warning",
                "text": ("This part does not have any solid bodies yet, and a flow "
                         "simulation needs at least one")}]}]
        return []


class GeneralSimulation(Simulation):
    """A part in a wind tunnel: the first Flow Study's setup, shared by its
    Wind Tunnels."""

    kind = "general"

    def __init__(self, tab: Any, saved: Optional[dict] = None):
        super().__init__(tab, saved)
        s = (saved or {}).get("settings") or {}
        self.side: str = s.get("side", "front")
        self.fluid_: str = s.get("fluid", "air")
        self.ground_: bool = bool(s.get("ground", False))
        self.bodies: Optional[List[str]] = s.get("bodies")  # ids, None: every solid

    def direction(self) -> str:
        return direction_of(self.side)

    def fluid(self) -> str:
        return self.fluid_

    def ground(self) -> bool:
        return self.ground_

    def chosen_bodies(self) -> List[str]:
        ids = [b["id"] for b in solids(self.tab.part)]
        if self.bodies is None:
            return ids
        return [b for b in self.bodies if b in ids]

    def summary(self) -> Optional[str]:
        none = super().summary()
        if none:
            return none
        tunnel = next((a for a in self.analyses if a.reports), None)
        speed = (tunnel.reports[0].summary.get("setup") or {}).get("speed") if tunnel else None
        return "%g m/s" % round(float(speed), 1) if speed else None

    def state(self) -> dict:
        d = super().state()
        d["settings"] = {"side": self.side, "fluid": self.fluid_, "ground": self.ground_,
                         "bodies": self.bodies}
        return d

    def panel(self) -> dict:
        running = any(a.status == "running" for a in self.analyses)
        sections = self.bodies_section(running)
        sections.append({"title": "Air", "controls": [
            {"type": "choice", "id": "side", "label": "Air from", "value": self.side,
             "disabled": running,
             "options": [{"value": k, "label": l, "tip": ("The air comes from the %s of the part "
                                                          "(flows along %s)")
                          % (l.lower(), d.upper())} for k, l, d in SIDES]},
            {"type": "choice", "id": "fluid", "label": "Fluid", "value": self.fluid_,
             "disabled": running, "options": [{"value": k, "label": l} for k, l in FLUIDS]},
            {"type": "switch", "id": "ground", "label": "On the ground", "value": self.ground_,
             "disabled": running,
             "tip": ("Adds a road under the lowest point of the part, as for a moving "
                     "car. When off, the part is in free air, as for an aircraft.")},
        ]})
        bodies = solids(self.tab.part)
        if bodies:
            chosen = set(self.chosen_bodies())
            controls: List[dict] = [
                {"type": "switch", "id": "body:" + b["id"], "label": b.get("name") or b["id"],
                 "value": b["id"] in chosen, "disabled": running}
                for b in bodies
            ]
            controls.append({"type": "note", "tone": "muted",
                             "text": "Click a body in the view to leave it out or put it back"})
            sections.append({"title": "Bodies in the air", "controls": controls})
        return {"node": self.id, "title": self.name, "subtitle": "Shared by its analyses",
                "icon": "flow", "sections": sections}

    def input(self, id: str, value: Any) -> None:
        if id == "side" and value in [k for k, _, _ in SIDES]:
            self.side = value
        elif id == "fluid" and value in dict(FLUIDS):
            self.fluid_ = value
        elif id == "ground":
            self.ground_ = bool(value)
        elif id.startswith("body:"):
            self.set_body(id[5:], bool(value))
        else:
            raise wire.RpcError("Unknown setting %s" % id)

    def set_body(self, body: str, on: bool) -> None:
        chosen = self.chosen_bodies()
        if on and body not in chosen:
            chosen.append(body)
        if not on:
            chosen = [b for b in chosen if b != body]
        ids = [b["id"] for b in solids(self.tab.part)]
        self.bodies = None if sorted(chosen) == sorted(ids) else chosen

    def pick(self, body: str) -> None:
        if body not in [b["id"] for b in solids(self.tab.part)]:
            raise wire.RpcError("Only solid bodies can be in a flow simulation")
        self.set_body(body, body not in self.chosen_bodies())


class FlightSimulation(Simulation):
    """An aircraft's: what each body is, its weight and balance, the air.
    Shared by its Wind Tunnels (air from the nose) and its Flight
    Analyses."""

    kind = "flight"

    def __init__(self, tab: Any, saved: Optional[dict] = None):
        super().__init__(tab, saved)
        s = (saved or {}).get("settings") or {}
        self.nose: str = s.get("nose", "front")
        self.roles: Dict[str, str] = dict(s.get("roles") or {})  # body id -> role
        self.weight: Optional[float] = s.get("weight")  # g, None: from the materials
        # mm behind the wing root's leading edge, None: from the materials
        self.cg: Optional[float] = s.get("cg")
        self.aim: str = s.get("aim", "allround")
        self.air: str = s.get("air", "sea_level")
        # the CG, the neutral point and the CG range drawn in the view while
        # it is selected (the bar's CG and Neutral Point before plots)
        self.show_balance = bool(s.get("show_balance", True))
        # the balance: the wing cut from the part and its neutral point (at
        # a stand-in CG; the margin is taken at the CG of the moment)
        self.np_balance: Any = None  # flight.balance.Balance
        self.planform: Any = None  # aircraft.Planform
        self.balance_for: Optional[tuple] = None
        self.balancing = False
        self.balance_error: Optional[str] = None
        # the elevons' pitch power per degree from the built-in lattice,
        # hinged on their front edges (``aircraft.pitch_power``)
        self.pitch_power: Any = None

    def direction(self) -> str:
        # air at the nose: the nose to the front, the air from the front
        return direction_of(self.nose)

    def role(self, body: dict) -> str:
        """What the user said it is; else inside another body (weight
        only); else what its name says."""
        r = self.roles.get(body["id"])
        if r in dict((k, l) for k, l, _ in ROLES):
            return r
        if body["id"] in self.tab.inside:
            return INSIDE
        return guess_role(body.get("name") or body["id"])

    def chosen_bodies(self) -> List[str]:
        return [b["id"] for b in solids(self.tab.part) if self.role(b) not in ("out", INSIDE)]

    def state(self) -> dict:
        d = super().state()
        d["settings"] = {"nose": self.nose, "roles": self.roles, "weight": self.weight,
                         "cg": self.cg, "aim": self.aim, "air": self.air,
                         "show_balance": self.show_balance}
        return d

    # -- weight and balance ---------------------------------------------------

    def axis(self):
        return AXES[self.direction()]

    def forward(self) -> List[float]:
        """Where the nose points, in the part's frame: the view from above
        turns so it points up the screen."""
        return [0.0 - v for v in AXES[self.direction()]]

    def computed_weight(self) -> Optional[float]:
        """g, from the materials (``part.mass``), the bodies in the air and
        those inside them alike."""
        m = self.tab.mass
        if m is None or not m.mass:
            return None
        return m.mass * 1000.0

    def mass_kg(self) -> Optional[float]:
        """The weight flown: typed, else the materials'."""
        w = self.weight if self.weight else self.computed_weight()
        return w / 1000.0 if w else None

    def computed_cg_point(self) -> Optional[tuple]:
        """The materials' CG in aircraft axes (m)."""
        from flight.planform import part_to_aircraft

        m = self.tab.mass
        if m is None or m.centre is None or not m.mass:
            return None
        return part_to_aircraft(m.centre, self.direction())

    def computed_cg(self) -> Optional[float]:
        """The materials' CG, mm behind the wing root's leading edge (None
        until the wing is cut)."""
        p = self.computed_cg_point()
        if p is None or self.np_balance is None:
            return None
        return (p[0] - self.np_balance.root_le[0]) * 1000.0

    def cg_point(self) -> Optional[tuple]:
        """The CG flown, aircraft axes (m): typed (along the flight
        direction, at the materials' height, else the root's), else the
        materials'."""
        p = self.computed_cg_point()
        if self.cg is not None and self.np_balance is not None:
            le = self.np_balance.root_le
            x = le[0] + self.cg / 1000.0
            return (x, p[1], p[2]) if p is not None else (x, 0.0, le[2])
        return p

    def wing_bodies(self) -> List[str]:
        return [b["id"] for b in solids(self.tab.part) if self.role(b) == "wing"]

    def control_bodies(self) -> List[str]:
        return [b["id"] for b in solids(self.tab.part) if self.role(b) == "control"]

    def fin_bodies(self) -> List[str]:
        return [b["id"] for b in solids(self.tab.part) if self.role(b) == "fin"]

    def balance_key(self) -> tuple:
        """What the balance is found from: the shape, the nose, and the
        bodies of each role with their names (the elevons and fins are
        named after them)."""
        part = self.tab.part

        def named(ids: List[str]) -> tuple:
            return tuple((i, body_name(part, i)) for i in ids)

        return (int(part.get("revision", 0)), self.direction(), named(self.wing_bodies()),
                named(self.control_bodies()), named(self.fin_bodies()))

    def find_balance(self) -> None:
        """The wing cut from the part and its neutral point, on a thread:
        the Wing and Control surface bodies, then the Fin bodies along
        their own span, cut from the part's mesh in Flow's own process
        (``aircraft.mesh_sections``: the mesh the app hands over, shared
        with ``tab.FlowTab.find_inside``), not by the engine, whose exact
        cut held it 20 to 30 s on a real aircraft; then
        the built-in lattice. Once per shape, nose and roles; asked while
        it cuts, it cuts again once done if they changed meanwhile."""
        key = self.balance_key()
        with self.tab.lock:
            if self.balance_for == key or self.balancing:
                return
            if not self.wing_bodies():
                self.np_balance = self.planform = None
                self.balance_for = key
                self.balance_error = None
                return
            self.balancing = True
            direction = self.direction()
            wings, controls, fins = self.wing_bodies(), self.control_bodies(), self.fin_bodies()
            names = {x["id"]: x.get("name") or x["id"] for x in solids(self.tab.part)}

        def work() -> None:
            import aircraft
            import common
            import flight_recording
            from flight.balance import quick_balance
            from flight.model import Aircraft, MassProperties
            from flight.planform import fin_up, join_fins, reference

            try:
                mesh, ids = self.tab.solid_mesh()
                if mesh is None:
                    raise ValueError(("The part does not have any solid bodies to use as "
                                      "the wing"))
                if common.RECORD_TO:
                    # kept with a Flight Analysis's recording (``make
                    # flight-recording``): what tests' stand-in host answers
                    # ``part.mesh`` with for these bodies
                    flight_recording.record_mesh(common.RECORD_TO, mesh, ids, names, wings + controls + fins)
                result = aircraft.mesh_sections(mesh, ids, wings + controls, aircraft.span_direction(direction))
                pf = aircraft.planform(result, direction, wings, controls)
                # the winglets and fins, cut along their own span and joined
                # to the wing's tips: they move the
                # neutral point back, as they do the Flight Analysis's
                fin_wings: List[Any] = []
                if fins:
                    try:
                        fin_cut = aircraft.mesh_sections(mesh, ids, fins, fin_up(direction))
                    except ValueError:
                        fin_cut = None  # no mesh of them: left out
                    if fin_cut is not None:
                        fin_wings = aircraft.fins_from(fin_cut, direction, fins, pf.root_offset, names)[0]
                # moments about where a CG usually is (18% of the mean
                # chord, at its height), whatever the weight says (it
                # may not have come yet): the neutral point hardly moves with
                # it, and the same part always gives the same one
                ac = Aircraft(self.name or "Aircraft", [pf.wing()] + fin_wings)
                join_fins(ac)
                ref = reference(ac)
                probe = (ref.mac_leading_edge[0] + PROBE_CG * ref.chord, 0.0, ref.mac_leading_edge[2])
                ac = Aircraft(ac.name, ac.wings, mass=MassProperties(1.0, probe))
                b = quick_balance(ac, direction)
                with self.tab.lock:
                    self.planform, self.np_balance = pf, b
                    # the last shape's until this one's is worked out (next):
                    # a sweep run meanwhile keeps none and takes it once
                    # there (``flight_tunnel.SweepTunnel.flown``)
                    self.pitch_power = None
                    self.balance_error = None
                self.tab.send_layers()
                self.tab.send_view()
                # then the elevons' power, for trimming a sweep at a speed
                surfaces = aircraft.control_surfaces(result, direction, controls, pf, names)
                self.pitch_power = aircraft.pitch_power(pf, surfaces, probe)
            except wire.RpcError as e:
                self.np_balance = self.planform = None
                self.balance_error = aircraft.section_error(e)
            except ValueError as e:
                self.np_balance = self.planform = None
                self.balance_error = str(e)
            except Exception as e:  # a bug: say so, keep the extension alive
                import traceback

                traceback.print_exc()
                self.np_balance = self.planform = None
                self.balance_error = "The neutral point could not be found: %s" % e
            finally:
                with self.tab.lock:
                    self.balance_for = key
                    self.balancing = False
                    again = self.balance_key() != key
                if again:
                    self.find_balance()
                self.tab.send_layers()
                self.tab.send_view()

        threading.Thread(target=work, name="flow-balance", daemon=True).start()

    def analysis_neutral_point(self) -> Optional[tuple]:
        """The newest Flight Analysis report's neutral point (aircraft x,
        m) and when it ran; None before one has run."""
        best = None
        for a in self.analyses:
            if getattr(a, "kind", "") != "flight_analysis":
                continue
            for r in a.reports:
                x = ((r.summary or {}).get("results") or {}).get("neutral_point")
                if x is not None and (best is None or (r.when or "") > (best[1] or "")):
                    best = (float(x), r.when)
        return best

    def balance(self) -> Any:
        """The balance at the CG and weight of the moment (``Balance``), or
        None: no wing yet, or nothing to weigh. Its neutral point is the
        newest Flight Analysis's once one has run (the engines', flow5's
        or AVL's), else the quick estimate's: the
        simulation's margin is then its report's."""
        from dataclasses import replace

        b, cg = self.np_balance, self.cg_point()
        if b is None or cg is None:
            return None
        got = self.analysis_neutral_point()
        if got is not None:
            b = replace(b, neutral_point=got[0], source="analysis")
        return replace(b.with_cg(cg), mass=self.mass_kg())

    def neutral_point_source(self) -> str:
        """Where the neutral point the balance shows comes from, in words."""
        from common import when_long

        got = self.analysis_neutral_point()
        if got is not None:
            return "Neutral point from the Flight Analysis, %s" % when_long(got[1])
        return "Neutral point from a quick estimate. Run a Flight Analysis for a better value."

    def balance_summary(self) -> Optional[dict]:
        import aircraft

        b = self.balance()
        return aircraft.summary(b, self.aim) if b is not None else None

    def cruise_speed(self) -> Optional[float]:
        """Where the wing carries the weight at an easy cruise (m/s)."""
        import aircraft

        m = self.mass_kg()
        if self.np_balance is None or not m:
            return None
        return aircraft.cruise_speed(m, self.np_balance.reference.area)

    def summary(self) -> Optional[str]:
        w = self.weight if self.weight else self.computed_weight()
        if w:
            return "%s kg" % fmt(w / 1000.0, 2) if w >= 1000 else "%s g" % fmt(w, 3)
        return super().summary()

    def headline(self) -> Optional[dict]:
        """The static margin in its band's colour, once it is known."""
        s = self.balance_summary()
        if s is None:
            return None
        return {"text": "%d%%" % round(100 * s["margin"]), "tone": BAND_TONES[s["band"]]}

    def balance_layers(self) -> tuple:
        """What the view draws of the balance while the simulation is
        selected: (layers, their polylines), or ([], {})."""
        import aircraft

        b = self.balance()
        if b is None or self.planform is None:
            return [], {}
        return aircraft.view_layers(b, self.aim, self.planform, self.direction())

    def panel(self) -> dict:
        running = any(a.status == "running" for a in self.analyses)
        sections = self.bodies_section(running)
        part = self.tab.part
        aircraft: List[dict] = [
            {"type": "choice", "id": "nose", "label": "Nose", "value": self.nose, "disabled": running,
             "options": [{"value": k, "label": l, "tip": ("The nose points to the %s of the part, "
                                                          "and the air comes from there") % l.lower()} for k, l, _ in SIDES]},
        ]
        weight_only = [b for b in solids(part) if self.role(b) == INSIDE]
        for b in solids(part):
            if self.role(b) == INSIDE:
                continue
            aircraft.append({
                "type": "select", "id": "role:" + b["id"], "label": b.get("name") or b["id"],
                "value": self.role(b), "disabled": running,
                "options": [{"value": k, "label": l, "tip": t} for k, l, t in ROLES]})
        if weight_only:
            aircraft.append({"type": "note", "tone": "muted",
                             "text": "Inside other bodies, so only their weight counts: %s"
                                     % ", ".join(b.get("name") or b["id"] for b in weight_only)})
        surfaces = [b for b in part.get("bodies", []) if b.get("kind") != "solid"]
        if surfaces:
            aircraft.append({"type": "note", "tone": "muted",
                             "text": ("Surfaces are left out, because they do not have a "
                                      "thickness: %s")
                                     % ", ".join(b.get("name") or b["id"] for b in surfaces)})
        sections.append({"title": "Aircraft", "controls": aircraft})

        weight, cg = self.computed_weight(), self.computed_cg()
        balance: List[dict] = [
            {"type": "number", "id": "weight", "label": "Weight", "value": self.weight,
             "placeholder": round(weight, 1) if weight else None, "unit": "g", "decimals": 0,
             "tip": ("Calculated from the materials of the bodies. Type the weight you "
                     "will fly at to change it, or clear it to go back.")},
            {"type": "number", "id": "cg", "label": "CG", "value": self.cg,
             "placeholder": round(cg, 1) if cg is not None else None, "unit": "mm", "decimals": 0,
             "disabled": self.np_balance is None,
             "tip": "Measured behind the wing root's leading edge. Type where you balance it, "
                    "or drag it in the view."},
            {"type": "choice", "id": "aim", "label": "Aim for", "value": self.aim,
             "options": [{"value": k, "label": l, "tip": t} for k, l, _, t in AIMS]},
        ]
        if self.tab.weighing:
            balance.append({"type": "note", "tone": "muted", "text": "Weighing the part…"})
        elif self.tab.mass_error:
            balance.append({"type": "note", "tone": "warning", "text": self.tab.mass_error})
        m = self.tab.mass
        if m is not None and m.unweighed:
            names = ", ".join(body_name(part, b) for b in m.unweighed)
            one = len(m.unweighed) == 1
            balance.append({"type": "note", "tone": "warning",
                            "text": "%s %s not included in the mass, because %s a material. Give %s one in Materials."
                                    % (names, "was" if one else "were",
                                       "it does not have" if one else "they do not have",
                                       "it" if one else "them")})
        balance.extend(self.balance_controls())
        sections.append({"title": "Weight and balance", "controls": balance})
        sections.append({"title": "In the view", "controls": [
            {"type": "switch", "id": "show_balance", "label": "CG and neutral point", "value": self.show_balance,
             "tip": ("Shows the CG, the neutral point and the CG range on the part while "
                     "the simulation is selected")}]})
        sections.append({"title": "Air", "controls": [
            {"type": "select", "id": "air", "label": "Air", "value": self.air,
             "options": [{"value": k, "label": l, "tip": t} for k, l, t in AIRS]}]})
        return {"node": self.id, "title": self.name, "subtitle": "Shared by its analyses",
                "icon": "flight", "sections": sections}

    def balance_controls(self) -> List[dict]:
        """The static margin with its band and verdict, the neutral point
        and the CG range; or why not yet."""
        if not self.wing_bodies():
            return [{"type": "note", "tone": "muted",
                     "text": "Give a body the Wing role. The balance is measured from the wing."}]
        if self.balance_error:
            return [{"type": "note", "tone": "warning", "text": self.balance_error}]
        if self.np_balance is None:
            return [{"type": "note", "tone": "muted", "text": "Finding the neutral point…"}]
        s = self.balance_summary()
        if s is None:
            return [{"type": "note", "tone": "warning",
                     "text": ("The part does not have a weight. Give the bodies "
                              "materials, or type the weight and the CG.")}]
        tone = BAND_TONES[s["band"]]
        out: List[dict] = [{
            "type": "scale", "label": "Static margin %d%%" % round(100 * s["margin"]),
            "verdict": BAND_WORDS[s["band"]], "tone": tone,
            "min": MARGIN_SCALE[0], "max": MARGIN_SCALE[1], "value": s["margin"],
            "zones": [{"from": a, "to": b, "tone": t} for a, b, t in MARGIN_ZONES],
            "detail": "Neutral point %d mm · CG range %d–%d mm. %s" % (
                round(s["neutral_point"]), round(s["range"][0]), round(s["range"][1]),
                self.neutral_point_source()),
            "tip": ("How far the neutral point is behind the CG, as a share of the mean "
                    "chord (%d mm). Below 0 is unstable, and 5 to 15%% suits a model.") % round(s["mean_chord"])}]
        if s["band"] != "good":
            out.append({"type": "note", "tone": tone, "text": s["verdict"]})
        out.append({"type": "note", "tone": "muted",
                    "text": "%s: balance it at %d mm" % (s["target_label"], round(s["target"]))})
        if self.planform is not None:
            for n in self.planform.notes:
                out.append({"type": "note", "tone": "muted", "text": n})
        return out

    def input(self, id: str, value: Any) -> None:
        if id == "cg_handle":
            self.drag_cg(value)
            return
        if id == "nose" and value in [k for k, _, _ in SIDES]:
            self.nose = value
        elif id.startswith("role:") and value in dict((k, l) for k, l, _ in ROLES):
            self.roles[id[5:]] = value
        elif id == "weight":
            if value is not None and float(value) <= 0:
                raise wire.RpcError("The weight must be more than 0")
            self.weight = float(value) if value is not None else None
        elif id == "cg":
            self.cg = float(value) if value is not None else None
        elif id == "aim" and value in [k for k, _, _, _ in AIMS]:
            self.aim = value
        elif id == "air" and value in dict((k, l) for k, l, _ in AIRS):
            self.air = value
        elif id == "show_balance":
            self.show_balance = bool(value)
        else:
            raise wire.RpcError("Unknown setting %s" % id)

    def drag_cg(self, value: Any) -> None:
        """The CG's handle dragged along the root (``{handle, at, done}``,
        the part's frame, mm): it becomes the typed CG, and the margin
        follows."""
        from flight.planform import part_to_aircraft

        if self.np_balance is None or not isinstance(value, dict):
            raise wire.RpcError("There is not a CG to move yet")
        at = value.get("at")
        if not (isinstance(at, list) and len(at) == 3):
            raise wire.RpcError("A handle needs a place")
        x = part_to_aircraft([float(v) for v in at], self.direction())[0]
        self.cg = round((x - self.np_balance.root_le[0]) * 1000.0, 1)

    def pick(self, body: str) -> None:
        found = [b for b in solids(self.tab.part) if b["id"] == body]
        if not found:
            raise wire.RpcError("Only solid bodies can be in a flow simulation")
        if self.role(found[0]) in ("out", INSIDE):
            guess = guess_role(found[0].get("name") or body)
            self.roles[body] = "body" if guess == "out" else guess
        else:
            self.roles[body] = "out"


def make(kind: str, tab: Any, saved: Optional[dict] = None) -> Simulation:
    if kind == "flight":
        return FlightSimulation(tab, saved)
    return GeneralSimulation(tab, saved)
