"""Seeing how it flies, in the Flow tab (the tracks: ``flight.motion``). Each is a plot of a Flight Analysis's
report (``plots.py``): selected in the tree under the
report, it shows; selecting anything else hides it.

Every track is made from the selected report's own ``FlightResults`` at
that run's weight, CG and inertia and its control surfaces (the report
keeps them, ``summary["aircraft"]``), so what plays is what the report
says.

- **Flight Modes**: the mode chosen in its tool pane (the report's first
  by default) flown on the part in the view (``motion.mode_track``); a
  mode over in 3 s or less opens at ¼× (``motion.playback_for``). The report's Play beside a mode chooses it and selects the plot.
- **Disturb**: its tool pane holds What, Strength, Lasting and Compare
  with (another Flight simulation of the part, its latest Flight
  Analysis flown beside it, faint); each change flies it again
  (``motion.disturb``). The report's Disturb section has the table (rolls
  at most, wings level again after, off course after 20 s) and the traces
  (bank, off course; the comparison dashed), bound to the playhead.
- **Speed Range**: the scrubber in the view (``motion.speed_track``), its
  layer sent whenever a Flight Analysis's report shows, so the report's
  speed bar is bound to it (one value, the host's playhead): dragging the
  bar selects the plot. Its tool pane's Also show switches leave out the
  CG and neutral point, and the elevons' look (``Layer.hide``); its key
  names what it draws (``Layer.key``).

Each plot's settings are the report's (``plots.settings``). One motion
shows at a time. Layers: ``motion`` (and ``motion.1``, a comparison) for
a mode or a disturbance, its input ``motion``; ``speeds`` for the
scrubber, its input ``speeds``.

What cannot play is said where it was asked: Play on a mode, Fly Again, Show Speed
Range are refused (``wire.Refusal``) with a title, the reason and what
to do (``why``), shown by the button pressed; the plot's tool pane keeps
a warning row (``warning_row``) for as long as the reason holds.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

from typing import Any, Dict, List, Optional, Tuple

import wire

LAYER = "motion"
INPUT = "motion"
SPEEDS = "speeds"
SPEED_INPUT = "speeds"
WHATS = [("side_gust", "Side gust", ("A gust from the side. Shows whether the aircraft "
                                     "turns into it and rolls.")),
         ("updraft", "Updraft", ("Rising air. Shows how the aircraft pitches, climbs and "
                                 "settles.")),
         ("headwind", "Headwind", "A gust from ahead. Shows how the speed and height change."),
         ("stick", "Stick", "A short move of the stick. Shows how the aircraft responds.")]
AXES = [("pitch", "Pitch", "Pulled, so the nose goes up"), ("roll", "Roll", "To the right")]
TRACE_POINTS = 240  # a trace in the report, at most
# the tool pane's warning row while its plot cannot show
ROW_TITLES = {"flight_modes": "Unable to play the modes", "disturb": "Unable to fly this",
              "speed_range": "There are no speeds to show"}
# a disturbance refused, by what hits it
FLY_TITLES = {"side_gust": "Unable to fly into a side gust", "updraft": ("Unable to fly into an updraft"),
              "headwind": "Unable to fly into a headwind", "stick": "Unable to move the stick"}
# the tab's actions that are the motion's
ACTIONS = ("play_mode", "stop_motion", "fly", "disturb", "speeds")


def the_mode(name: str) -> str:
    """A mode in a sentence: "the phugoid", "the Dutch roll"."""
    from flight import motion

    title = motion.TITLES.get(name, name)
    return "the " + (title if title.startswith("Dutch") else title.lower())


def why(e: Exception, a: Any, r: Any) -> Dict[str, Optional[str]]:
    """What cannot play and what to do about it, from ``motion.NoMotion``
    (its ``cause``), the analysis ``a`` and its report ``r``: ``short``
    (the tool pane's warning row), ``reason`` (the refusal's), ``todo``
    (only where there is something honest to do)."""
    cause = getattr(e, "cause", "")
    msg = str(e)
    sim = getattr(getattr(a, "sim", None), "name", None) or "the simulation"
    analysis = getattr(a, "name", None) or "Flight Analysis"
    flew = ((getattr(r, "summary", None) or {}).get("aircraft") or {}).get("controls") or []
    if cause == "old":
        return {"short": "This report was made before Flow could play a flight.",
                "reason": ("This report was made before Flow could play a flight. It "
                           "does not contain the weight, balance and control surfaces."),
                "todo": "Run the %s again to get a report that can be played." % analysis}
    if cause == "tunnel":
        return {"short": "The wind tunnel does not calculate the stability at cruise.",
                "reason": ("Playing the flight needs the stability at cruise, which the "
                           "wind tunnel does not calculate."),
                "todo": "Add a Flight Analysis to %s and run it." % sim}
    if cause in ("no_controls", "stability") and not flew:
        todo = give_controls(a, sim, analysis)
        if cause == "stability":
            return {"short": ("This analysis does not contain the stability at cruise, "
                              "because no body is a control surface."),
                    "reason": "%s There are no control surfaces to trim it with (no body has that role)."
                              % msg, "todo": todo}
        return {"short": "No body is a control surface.", "reason": msg, "todo": todo}
    if cause == "stability":
        return {"short": "This analysis does not contain the stability at cruise.", "reason": msg, "todo": None}
    if cause == "inertia":
        return {"short": "This report does not contain the inertia.", "reason": msg,
                "todo": ("Give the bodies materials or masses in the part, then run the "
                         "%s again.")
                        % analysis}
    return {"short": msg, "reason": msg, "todo": None}


def give_controls(a: Any, sim: str, analysis: str) -> str:
    """What to do for an aircraft that flew without control surfaces: the
    bodies whose names say they steer (Elevon L, a rudder) given the role,
    then the analysis run again; once the simulation has some, the run
    again."""
    import sims

    s = getattr(a, "sim", None)
    if s is not None and hasattr(s, "control_bodies") and s.control_bodies():
        return "Run the %s again, because %s now has control surfaces." % (analysis, sim)
    part = getattr(getattr(s, "tab", None), "part", None) or {}
    steer = [b.get("name") or b["id"] for b in part.get("bodies", [])
             if b.get("kind") == "solid" and sims.guess_role(b.get("name") or b["id"]) == "control"]
    if steer and all(n.lower().startswith("elevon") for n in steer):
        names = "the elevons" if len(steer) > 1 else steer[0]
    elif steer:
        names = steer[0] if len(steer) == 1 else "%s and %s" % (", ".join(steer[:-1]), steer[-1])
    else:
        names = "the bodies that steer it"
    return ("In %s's Aircraft settings, give %s the Control surface role, then run the %s again."
            % (sim, names, analysis))


def short_name(name: str) -> str:
    """A simulation's name in a table's heading: its number ("001") when
    it ends in one."""
    last = (name or "").split()[-1:] or [""]
    return last[0] if last[0].isdigit() else name


def thinned(xs: List[float], ys: List[float], n: int = TRACE_POINTS) -> List[List[float]]:
    """At most about ``n`` points, evenly, with the samples where the trace
    is highest and lowest always in: the report's table gives those
    (thinned, the roll's 23° peak drew as 22.7°)."""
    pts = [[x, y] for x, y in zip(xs, ys)]
    if len(pts) <= n:
        return pts
    step = (len(pts) - 1) / (n - 1)
    keep = {round(i * step) for i in range(n)}
    keep |= {max(range(len(ys)), key=lambda i: ys[i]), min(range(len(ys)), key=lambda i: ys[i])}
    return [pts[i] for i in sorted(keep)]


def span_of(series: List[dict], pad: float = 0.08) -> Optional[List[float]]:
    """A chart's y axis from every point of its series, padded: the
    host's own range leaves out the first tenth of x (where a run's
    residuals jump), which is where a disturbance's answer is biggest
    (the roll's chart ran to 16° of its 23°)."""
    ys = [p[1] for s in series for p in s["points"]]
    if not ys:
        return None
    lo, hi = min(ys), max(ys)
    if hi - lo < 1e-9:
        lo, hi = lo - 0.5, hi + 0.5
    m = (hi - lo) * pad
    return [lo - m, hi + m]


class Motions:
    """A tab's motion: the one showing (the plot selected),
    the tracks made and the flights they are made from."""

    def __init__(self, tab: Any, saved: Optional[dict] = None):
        saved = saved or {}
        self.tab = tab
        # a tab saved before plots kept one Disturb setting for every
        # report: each starts with it
        d = saved.get("disturb")
        self.legacy_disturb: Optional[dict] = dict(d) if isinstance(d, dict) else None
        self.showing: Optional[dict] = None  # {"kind", "report", "what"}: what the listed layers are
        self.listed: List[dict] = []  # the mode's or disturbance's layers in the view
        self.flown: Dict[str, dict] = {}  # report id -> its last disturbance's track
        self.speeds_for: Optional[str] = None  # the report whose speeds were sent
        self.speeds_meta: Optional[dict] = None
        self.speeds_forces: List[dict] = []  # the speeds' forces, for the key
        self.flights: Dict[str, Any] = {}  # report id -> LinearFlight
        # why the plot's mode or disturbance does not show, why the report
        # has no speeds (``why``: short, reason, todo)
        self.why: Optional[Dict[str, Optional[str]]] = None
        self.speeds_why: Optional[Dict[str, Optional[str]]] = None

    def state(self) -> dict:
        return {}

    # -- a report's settings ----------------------------------------------------

    def disturbance(self, r: Any) -> dict:
        """The report's Disturb plot's settings (what hits it, how hard,
        how long, the stick's axis, what flies beside it)."""
        import plots

        if "disturb" not in r.plots and self.legacy_disturb:
            r.plots["disturb"] = dict(self.legacy_disturb)
        d = plots.settings(r, "disturb")
        if d.get("what") not in [k for k, _, _ in WHATS]:
            d["what"] = "side_gust"
        if d.get("axis") not in ("pitch", "roll"):
            d["axis"] = "pitch"
        return d

    def playable(self, r: Any) -> bool:
        s = r.summary or {}
        return bool(s.get("aircraft")) and (s.get("results") or {}).get("derivatives") is not None

    def mode_of(self, r: Any) -> Optional[str]:
        """The mode the report's Flight Modes plot flies: the one chosen,
        else its first."""
        import plots
        from flight import motion

        chosen = plots.settings(r, "flight_modes").get("mode")
        names = [m.get("name") for m in ((r.summary or {}).get("results") or {}).get("modes") or []
                 if m.get("name") in motion.TITLES]
        if chosen in names:
            return chosen
        return names[0] if names else None

    # -- a report's flight ----------------------------------------------------

    @staticmethod
    def aircraft_of(summary: dict) -> Any:
        """The aircraft the run flew, its CG and hinges where the part has
        them along the span (the root's offset put back)."""
        from flight.model import Aircraft, ControlSurface, MassProperties

        a = summary.get("aircraft")
        if not a or not a.get("mass"):
            from flight.motion import NoMotion

            raise NoMotion(("This report was made before Flow could play a flight. Run "
                            "the analysis again."), "old")
        off = float((summary.get("view") or {}).get("root_offset") or 0.0)
        m = MassProperties.from_json(a["mass"])
        mass = MassProperties(m.mass, (m.cg[0], m.cg[1] + off, m.cg[2]), m.inertia)
        controls = []
        for c in a.get("controls") or []:
            cs = ControlSurface.from_json(c)
            hinge = tuple((p[0], p[1] + off, p[2]) for p in cs.hinge)
            controls.append(ControlSurface(cs.name, cs.wing, hinge, (cs.span[0] + off, cs.span[1] + off), cs.mix))
        return Aircraft(a.get("name") or "Aircraft", [], controls, [], mass)

    def flight(self, r: Any, name: str) -> Any:
        """The report's linearised flight (``motion.LinearFlight``), made
        once."""
        from flight import motion
        from flight.analysis import FlightResults
        from flight.model import Air

        fl = self.flights.get(r.id)
        if fl is None:
            s = r.summary or {}
            aircraft = self.aircraft_of(s)  # a report too old for it says so first
            results = FlightResults.from_json(s.get("results") or {})
            fl = motion.LinearFlight(results, aircraft, Air(), name)
            self.flights[r.id] = fl
        return fl

    def direction(self, r: Any) -> str:
        return ((r.summary or {}).get("view") or {}).get("direction") or "+y"

    def bodies(self, track: dict) -> Dict[str, List[str]]:
        """The part's bodies each control surface turns, by its name."""
        names = {s["name"] for s in track.get("surfaces", [])}
        for run in track.get("runs", []):
            names |= {s["name"] for s in run.get("surfaces", [])}
        part = self.tab.part or {}
        return {n: [b["id"] for b in part.get("bodies", []) if b.get("name") == n] for n in names}

    def send(self, track: dict, r: Any, lid: str, input_id: str) -> List[dict]:
        from flight import motion

        metas = []
        for layer, arrays in motion.to_layers(track, self.direction(r), lid, bodies=self.bodies(track)):
            self.tab.layer(layer, arrays)
            metas.append({"id": layer["id"], "label": layer["motion"]["title"], "visible": True,
                          "input": input_id})
        return metas

    # -- what shows -------------------------------------------------------------

    def clear(self) -> None:
        """The mode or disturbance showing goes."""
        for meta in self.listed:
            self.tab.layer({"id": meta["id"], "kind": "none"})
        self.listed = []
        self.showing = None

    def forget(self) -> None:
        """Everything shown goes (the report is not shown any more)."""
        self.clear()
        if self.speeds_for is not None:
            self.tab.layer({"id": SPEEDS, "kind": "none"})
        self.speeds_for = None
        self.speeds_meta = None

    def wanted(self, r: Any, key: Optional[str]) -> Optional[dict]:
        """What the plot showing plays: its mode, or its disturbance as set."""
        import json

        if key == "flight_modes":
            mode = self.mode_of(r)
            return {"kind": "mode", "report": r.id, "what": mode} if mode else None
        if key == "disturb":
            return {"kind": "disturbance", "report": r.id,
                    "what": json.dumps(self.disturbance(r), sort_keys=True)}
        return None

    def sync(self, a: Any, r: Any, key: Optional[str]) -> None:
        """While a Flight Analysis's report shows: its speeds sent (the
        report's bar is bound to them), and the motion of the plot showing
        (``key``): its mode, its disturbance flown as set; else nothing.
        What cannot show is kept, why (``self.why``), for the plot's tool
        pane."""
        import flight_analysis
        from flight import motion

        if r is None or a is None or a.kind != flight_analysis.KIND:
            if self.listed or self.speeds_for is not None:
                self.forget()
            return
        if self.speeds_for != r.id:
            self.send_speeds(a, r)
        want = self.wanted(r, key)
        if want is None:
            if self.listed:
                self.clear()
            return
        if self.showing == want:
            return
        try:
            if want["kind"] == "mode":
                self.play_mode(a, r, want["what"])
            else:
                self.fly(a, r)
            self.why = None
        except (motion.NoMotion, ValueError) as e:
            self.clear()
            self.why = why(e, a, r)
        self.showing = want if self.listed else None

    def send_speeds(self, a: Any, r: Any) -> None:
        """The report's trim at each speed, the scrubber's layer."""
        from flight import motion

        self.speeds_for = r.id
        self.speeds_meta = None
        self.speeds_forces = []
        self.speeds_why = None
        try:
            fl = self.flight(r, a.sim.name)
            settings = (r.summary or {}).get("settings") or {}
            track = motion.speed_track(fl.results, fl.aircraft, fl.air,
                                       travel=float(settings.get("travel") or motion.DEFAULT_TRAVEL))
        except (motion.NoMotion, ValueError, KeyError) as e:
            self.speeds_why = why(e, a, r)
            return
        metas = self.send(track, r, SPEEDS, SPEED_INPUT)
        if metas:
            self.speeds_meta = metas[0]
            self.speeds_forces = [{"id": f["id"], "label": f["label"]} for f in track.get("forces") or []]

    def active(self, r: Any, key: Optional[str]) -> bool:
        """Whether a motion of the report shows: the plot showing is the
        speeds, its mode or its disturbance."""
        if r is None:
            return False
        if key == "speed_range":
            return self.speeds_for == r.id and self.speeds_meta is not None
        return bool(self.listed) and (self.showing or {}).get("report") == r.id

    def speeds_key(self, r: Any) -> List[dict]:
        """The speed scrubber's key (PlotsFlightOne): the CG, the neutral
        point and the elevons while they show, and the forces."""
        import plots

        s = plots.settings(r, "speed_range")
        out: List[dict] = []
        if s["markers"]:
            out += [{"symbol": "cg", "label": "CG", "tone": "info"},
                    {"symbol": "diamond", "label": "Neutral point"}]
        if s["surfaces"]:
            out.append({"symbol": "surface", "label": "Elevons"})
        look = {"lift": ("arrow_up", "good"), "weight": ("arrow_down", "info"), "drag": ("arrow_right", "warning")}
        for f in self.speeds_forces:
            sym, tone = look.get(f["id"], ("arrow_right", "info"))
            out.append({"symbol": sym, "label": f["label"], "tone": tone})
        return out

    def layer_meta(self, a: Any, r: Any, key: Optional[str]) -> List[dict]:
        """The motion layers the view lists: the mode or disturbance of the
        plot showing, and the speeds (shown while Speed Range is, there
        for the report's bar otherwise)."""
        import flight_analysis
        import plots

        if r is None or a is None or a.kind != flight_analysis.KIND:
            return []
        out = [dict(m) for m in self.listed]
        if self.speeds_meta is not None and self.speeds_for == r.id:
            on = key == "speed_range"
            meta = dict(self.speeds_meta, visible=on)
            if on:
                s = plots.settings(r, "speed_range")
                meta["hide"] = ([] if s["markers"] else ["markers"]) + ([] if s["surfaces"] else ["surfaces"])
                meta["key"] = self.speeds_key(r)
            out.append(meta)
        return out

    # -- the verbs ----------------------------------------------------------------

    def play_mode(self, a: Any, r: Any, name: str) -> None:
        """The mode's track sent; ``motion.NoMotion`` when it cannot fly."""
        from flight import motion

        if name not in motion.TITLES:
            raise wire.RpcError("There is no flight mode called %s" % name)
        track = motion.mode_track(self.flight(r, a.sim.name), name)
        self.clear()
        self.listed = self.send(track, r, LAYER, INPUT)

    def comparison(self, a: Any, r: Any) -> Optional[Tuple[Any, Any]]:
        """The simulation chosen to fly beside, and its latest Flight
        Analysis report with a flight to play; None."""
        compare = self.disturbance(r).get("compare")
        sim = next((s for s in self.tab.sims if s.id == compare), None)
        if sim is None or sim is a.sim:
            return None
        return latest_report(sim)

    def fly(self, a: Any, r: Any) -> None:
        """The disturbance flown from the report's trimmed cruise, the
        comparison beside it; ``motion.NoMotion`` when it cannot fly."""
        from flight import motion

        d = self.disturbance(r)
        dist = motion.Disturbance(d["what"], d.get("strength"), d.get("lasting"), d.get("axis") or "pitch")
        fl = self.flight(r, a.sim.name)
        other = None
        pick = self.comparison(a, r)
        if pick is not None:
            sim, rr = pick
            try:
                other = self.flight(rr, sim.name)
            except motion.NoMotion:
                other = None
        track = motion.disturb(fl, dist, compare=other)
        self.clear()
        self.listed = self.send(track, r, LAYER, INPUT)
        self.flown[r.id] = track

    def select_plot(self, r: Any, key: str) -> None:
        import plots

        self.tab.selected = plots.plot_id(r.id, key)

    def action(self, name: str, args: Any, a: Any, r: Any) -> None:
        """Play beside a mode, Fly Again, the palette's Disturb It and Show
        Speed Range, Stop: each selects its plot of the report. What cannot
        fly is refused, said by the button pressed (``wire.Refusal``), the plot selected all the same (its tool pane's
        warning row says why while it holds); Speed Range is not selected
        with nothing to show."""
        import flight_analysis
        import plots
        from flight import motion

        titles = {"play_mode": "Unable to play the flight", "speeds": ("Unable to show the speed range")}
        if a is None or r is None or a.kind != flight_analysis.KIND:
            raise wire.Refusal(titles.get(name, "Unable to fly this"), "No Flight Analysis report is showing.",
                               "Select a Flight Analysis's report in the tree, or one of its plots.")
        if name == "play_mode":
            mode = str((args or {}).get("mode") or "")
            if mode not in motion.TITLES:
                raise wire.RpcError("There is no flight mode called %s" % mode)
            plots.settings(r, "flight_modes")["mode"] = mode
            self.select_plot(r, "flight_modes")
            try:
                motion.mode_start(self.flight(r, a.sim.name), mode)
            except (motion.NoMotion, ValueError) as e:
                w = why(e, a, r)
                raise wire.Refusal("Unable to play %s" % the_mode(mode), w["reason"] or "", w["todo"])
        elif name == "stop_motion":
            # the report again: what played goes
            self.tab.selected = r.id
        elif name in ("fly", "disturb"):
            if name == "fly":
                self.showing = None  # flown again, as set
            self.select_plot(r, "disturb")
            d = self.disturbance(r)
            try:
                motion.check_disturbance(self.flight(r, a.sim.name), motion.Disturbance(
                    d["what"], d.get("strength"), d.get("lasting"), d.get("axis") or "pitch"))
            except (motion.NoMotion, ValueError) as e:
                w = why(e, a, r)
                raise wire.Refusal(FLY_TITLES.get(d["what"], "Unable to fly this"), w["reason"] or "", w["todo"])
        elif name == "speeds":
            if self.speeds_for != r.id:
                self.send_speeds(a, r)
            if self.speeds_meta is None:
                w = self.speeds_why or {"reason": "There are no speeds to show.", "todo": None}
                raise wire.Refusal(titles["speeds"], w["reason"] or "", w["todo"])
            self.select_plot(r, "speed_range")
        else:
            raise wire.RpcError("Unknown action %s" % name)

    def input(self, id: str, value: Any, a: Any, r: Any) -> bool:
        """The host's word about a playhead, or a setting of the Speed
        Range, Disturb or Flight Modes plot; False when ``id`` is not the
        motion's."""
        import plots

        if id in (INPUT, SPEED_INPUT) and isinstance(value, dict):
            if r is None:
                return True
            if value.get("closed"):
                # the bar closed: the plot goes, the report shows again
                self.tab.selected = r.id
            elif id == SPEED_INPUT and value.get("done"):
                # the report's bar dragged: Speed Range shows where it was let go
                self.select_plot(r, "speed_range")
            return True
        if r is None:
            return False
        if id in ("markers", "surfaces"):
            plots.settings(r, "speed_range")[id] = bool(value)
            return True
        if id == "flight_mode":
            from flight import motion

            if value not in motion.TITLES:
                raise wire.RpcError("There is no flight mode called %s" % value)
            plots.settings(r, "flight_modes")["mode"] = value
            return True
        if not id.startswith("disturb_"):
            return False
        key = id[len("disturb_"):]
        d = self.disturbance(r)
        if key == "what" and value in [k for k, _, _ in WHATS]:
            if value != d["what"]:
                d["strength"] = d["lasting"] = None  # the new kind's own
            d["what"] = value
        elif key == "axis" and value in ("pitch", "roll"):
            d["axis"] = value
        elif key == "strength":
            if value is not None and abs(float(value)) > (10.0 if d["what"] != "stick" else 15.0):
                raise wire.RpcError("At most %s" % ("10 m/s" if d["what"] != "stick" else "15°"))
            d["strength"] = float(value) if value is not None else None
        elif key == "lasting":
            if value is not None and not 0.05 <= float(value) <= 10.0:
                raise wire.RpcError("Lasting 0.05 to 10 s")
            d["lasting"] = float(value) if value is not None else None
        elif key == "compare":
            # a simulation by its id, or by its name (scripts)
            sim = next((x for x in self.tab.sims if value and value in (x.id, x.name)), None)
            if value and sim is None:
                raise wire.RpcError("There is no simulation called %s" % value)
            d["compare"] = sim.id if sim is not None else None
        else:
            raise wire.RpcError("Unknown setting %s" % id)
        return True

    # -- the report's parts and the plots' panes ----------------------------------

    def mode_buttons(self, r: Any, key: Optional[str]) -> Dict[str, dict]:
        """Play at each mode's row: it shows the mode in the Flight Modes
        plot (selected); the one showing lit. Never greyed: a mode that
        cannot fly is refused when pressed, saying why there."""
        from flight import motion

        showing = self.mode_of(r) if key == "flight_modes" and self.active(r, key) else None
        out = {}
        for name in motion.TITLES:
            out[name] = {"action": "play_mode", "args": {"mode": name}, "label": "Play %s" % the_mode(name),
                         "icon": "play", "active": name == showing,
                         "tip": "Fly %s on the part in the view" % the_mode(name)}
        return out

    def warning_row(self, key: str, w: Optional[Dict[str, Optional[str]]]) -> dict:
        """A plot's tool pane's warning row while it cannot show: its title, the reason in short."""
        return {"type": "note", "tone": "warning", "title": ROW_TITLES.get(key, ("Unable to show this")),
                "text": (w or {}).get("short") or "There is nothing to show."}

    def speed_playhead(self, r: Any) -> Optional[str]:
        return SPEEDS if self.speeds_meta is not None and self.speeds_for == r.id else None

    def disturb_controls(self, a: Any, r: Any) -> List[dict]:
        """The Disturb plot's settings (FlyDisturb's, in its tool pane):
        what hits it, how hard and how long, what flies beside it."""
        from flight import motion

        d = self.disturbance(r)
        dist = motion.Disturbance(d["what"], d.get("strength"), d.get("lasting"), d.get("axis") or "pitch")
        results = (r.summary or {}).get("results") or {}
        # with nothing to trim with there is no cruise: it flies held at
        # its lift where the stability is
        held = results.get("cruise") is None
        cruise = results.get("cruise") or results.get("stability_trim") or {}
        controls: List[dict] = [
            {"type": "choice", "id": "disturb_what", "label": "", "value": d["what"],
             "options": [{"value": k, "label": l, "tip": t} for k, l, t in WHATS]},
        ]
        if d["what"] == "stick":
            controls.append({"type": "choice", "id": "disturb_axis", "label": "Stick", "value": d["axis"],
                             "options": [{"value": k, "label": l, "tip": t} for k, l, t in AXES]})
        controls += [
            {"type": "number", "id": "disturb_strength", "label": "Strength", "value": d.get("strength"),
             "placeholder": motion.DEFAULTS[d["what"]][0], "unit": dist.unit, "decimals": 1,
             "tip": (("The elevon movement in degrees. Positive pulls the nose up or "
                      "rolls right.") if d["what"] == "stick" else
                     "The highest speed of the gust. A negative value reverses its direction.")},
            {"type": "number", "id": "disturb_lasting", "label": "Lasting", "value": d.get("lasting"),
             "placeholder": motion.DEFAULTS[d["what"]][1], "unit": "s", "decimals": 2,
             "tip": "How long the gust takes to rise to full strength and fade away"},
        ]
        others = [s for s in self.tab.sims if s is not a.sim and s.kind == "flight"]
        options = [{"value": "", "label": "Nothing"}] + [
            {"value": s.id, "label": s.name, "tip": None if latest_report(s) else
             "%s does not have a Flight Analysis report to fly yet" % s.name} for s in others]
        controls.append({"type": "select", "id": "disturb_compare", "label": "Compare with",
                         "value": d.get("compare") or "", "options": options,
                         "tip": ("Another simulation of the part. Its latest Flight "
                                 "Analysis is flown beside this one, shown faintly.")})
        if d.get("compare") and self.comparison(a, r) is None:
            name = next((s.name for s in others if s.id == d["compare"]), "that simulation")
            controls.append({"type": "note", "tone": "muted",
                             "text": ("Run a Flight Analysis on %s first. It does not "
                                      "have a flight to compare yet.") % name})
        # with nothing to trim with it flies as if trimmed where the
        # stability is
        controls.append({"type": "note", "tone": "muted",
                         "text": ("Flown %s %s m/s. The flight is played again after "
                                  "each change.")
                                 % ("as if trimmed (there are no control surfaces) at" if held else "trimmed at",
                                    _fmt(cruise.get("speed") or 0.0))})
        return controls

    def flown_section(self, r: Any) -> dict:
        """The report's Disturb section: the last flight's table and its
        traces (FlyDisturb), bound to the playhead; or what to do."""
        controls = self.flown_controls(r)
        if not controls:
            controls = [{"type": "note", "tone": "muted",
                         "text": ("Select Disturb under the report to fly into a gust or "
                                  "move the stick. The result shows here.")}]
        return {"title": "Disturb", "controls": controls}

    def flown_controls(self, r: Any) -> List[dict]:
        """The last flight's table and traces (FlyDisturb), the traces bound
        to the playhead."""
        track = self.flown.get(r.id)
        if track is None:
            return []
        runs = track.get("runs") or []
        if not runs:
            return []
        names = [short_name(x["name"]) for x in runs]

        def side(x: float) -> str:
            return "%s° %s" % (_fmt(abs(x), 2), "right" if x > 0 else "left")

        def roll(run: dict) -> str:
            x = run["verdicts"]["roll_max"]["value"]
            return side(x) if x else "no"

        def first_roll(run: dict) -> Optional[str]:
            """Where it first rolls to, when that is the other way from the
            most it rolls: a gust from the left first rolls it right, away
            from the gust (roll from sideslip), then the nose swings into
            the wind (weathercock) and it rolls left past level."""
            x = run["verdicts"]["roll_max"]["value"]
            bank = next((q["values"] for q in run["traces"] if q["id"] == "bank"), [])
            if not x or not bank:
                return None
            other = min(bank) if x > 0 else max(bank)
            first = next((v for v in bank if abs(v) >= 1.0), None)
            if first is None or abs(other) < 1.0 or (first > 0) == (x > 0):
                return None
            return side(other)

        def level(v: dict) -> str:
            x = v["level_after"]["value"]
            if x is None:
                return "not by the end" if v["departs"]["value"] is None else "departs first"
            return "stays level" if x == 0 else "%s s" % _fmt(x, 2)

        def course(v: dict) -> str:
            oc = v["off_course"]
            return "%s m, heading %s°" % (_fmt(abs(oc["value"]), 2), _fmt(abs(v["heading"]["value"]), 2))

        firsts = [first_roll(x) for x in runs]
        rows = ([["Rolls first"] + [f or "—" for f in firsts]] if any(firsts) else [])
        rows += [["Rolls at most"] + [roll(x) for x in runs],
                ["Wings level again after"] + [level(x["verdicts"]) for x in runs],
                ["Off course after %d s" % round(runs[0]["verdicts"]["off_course"].get("after") or 20)]
                + [course(x["verdicts"]) for x in runs]]
        out: List[dict] = [{"type": "table", "columns": [""] + names, "rows": rows,
                            "align": ["left"] + ["right"] * len(names)}]
        t = track["axis"]["values"]
        for tid, title, unit in (("bank", "Roll", "°, right +"), ("off_course", "Off course", "m, right +")):
            series = []
            for i, x in enumerate(runs):
                tr = next((q for q in x["traces"] if q["id"] == tid), None)
                if tr is None:
                    continue
                n = len(tr["values"])
                series.append({"label": x["name"], "points": thinned(t[:n], tr["values"]), "dash": i > 0})
            chart = {"type": "chart", "id": "disturb-" + tid, "title": title, "y_label": unit,
                     "x_label": "Time, s", "series": series, "playhead": LAYER, "x_range": [t[0], t[-1]]}
            y_range = span_of(series)
            if y_range is not None:
                chart["y_range"] = y_range
            out.append(chart)
        departs = [x for x in runs if x["verdicts"]["departs"]["value"] is not None]
        for x in departs:
            out.append({"type": "note", "tone": "warning", "text": "%s: %s" % (x["name"], x["verdicts"]["departs"]["text"])})
        return out


def latest_report(sim: Any) -> Optional[Tuple[Any, Any]]:
    """A simulation's newest Flight Analysis report with a flight to play:
    (the simulation, the report)."""
    import flight_analysis

    best = None
    for a in getattr(sim, "analyses", []):
        if a.kind != flight_analysis.KIND:
            continue
        for r in a.reports:
            s = r.summary or {}
            if s.get("aircraft") and (s.get("results") or {}).get("derivatives"):
                if best is None or (r.when or "") > (best.when or ""):
                    best = r
    return (sim, best) if best is not None else None


def _fmt(v: float, digits: int = 3) -> str:
    from common import fmt

    return fmt(v, digits)


__all__ = ["Motions", "latest_report", "LAYER", "SPEEDS", "ACTIONS"]
