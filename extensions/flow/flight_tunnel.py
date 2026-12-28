"""A Flight simulation's Wind Tunnel: the part in the tunnel swept over
angles of attack on one mesh, the air turned (``flight.sweep``), and what that means for flying
(``flight.tunnel.analyse_sweep``) laid out as the Flight report
(``flight_report``), with what only the
tunnel has: the pressure on the part and the streamlines at each angle,
an angle picked in the report.

What it adds to a Flow Wind Tunnel (``tunnel.WindTunnel``, whose
streamlines, seeds and layers it keeps, the Streamlines pane at the
picked angle's flow): its settings are the angles
(from, to; every so many degrees in Advanced; sideslip, greyed until the
tunnel turns the part sideways), the speed (faint:
where the simulation's wing carries its weight at an easy cruise), the
mesh. Its run is a sweep: the wing's reference values and the CG from
the simulation, progress per angle in the tree, the pill and the right
pane (each angle ticked with its lift as it finishes, the lift points
filling in on a chart, the angle settling). Its report keeps the sweep's
polar in the part's file and the flow at each angle in the data folder,
with the part it ran on (drawn once the part has changed, as a Wind
Tunnel's report is); the flight numbers are worked out when shown (instant),
at the weight, CG, elevons' pitch power, cruise speed and aim its run had
(``flown``), so runs compare as the part changes: a CG
typed or dragged later is for the next run.

Replays (``EXTENSION_REPLAY=1``) play the recorded sweep of the
same part (``recordings/flying-wing-sweep``): the same bodies, give or
take those inside another (the air never reaches them).

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import os
import shutil
import sys
import time
from typing import Any, Dict, List, Optional, Tuple

import flight_report
import plots
import flow
import wire
from common import (
    LEVELS, RECORD_TO, REPLAY, decimals_for, fmt, minutes, new_id, now, shape_of, stamp, thin, when_long,
)
from flow.case import default_processors
from report import Report
import tunnel
from tunnel import KIND, TITLE, WindTunnel

DEFAULT_FROM, DEFAULT_TO, DEFAULT_STEP = -4.0, 12.0, 2.0
MAX_ANGLE = 30.0
MAX_ANGLES = 25
# roughly what a sweep takes on four cores (measured: the showcase at
# Coarse, meshed in 18 s, the first angle 53 s, each next 24-28 s)
MESH_MINUTES = {"coarse": 0.3, "medium": 1.5, "fine": 6.0}
FIRST_MINUTES = {"coarse": 0.9, "medium": 5.0, "fine": 20.0}
NEXT_MINUTES = {"coarse": 0.45, "medium": 2.5, "fine": 10.0}
SIDESLIP_LATER = "Not supported yet. The tunnel cannot rotate the part sideways."


def angles_between(lo: float, hi: float, step: float) -> List[float]:
    """From ``lo`` to ``hi`` every ``step`` degrees, both ends in."""
    if step <= 0 or hi < lo:
        return [lo]
    n = int(round((hi - lo) / step))
    out = [round(lo + i * step, 6) for i in range(n + 1) if lo + i * step <= hi + 1e-9]
    if abs(out[-1] - hi) > 1e-6:
        out.append(hi)
    return out


def deg(a: float) -> str:
    """An angle as the design writes it: "−4°", "2.5°"."""
    return ("%g°" % round(a, 2)).replace("-", "−")


def signed(v: float, places: int = 2) -> str:
    """A coefficient with a true minus sign: "−0.21"."""
    return ("%.*f" % (places, v)).replace("-", "−")


def about(minutes_: float) -> str:
    if minutes_ < 1.5:
        return "about a minute"
    if minutes_ < 90:
        return "about %d minutes" % round(minutes_)
    return "about %s hours" % fmt(minutes_ / 60.0, 2)


class SweepReport(Report):
    """A sweep's report: its fields are the sweep's (each angle's flow,
    ``flight.sweep_store``); ``results`` is the picked angle's, which the
    Wind Tunnel's layers draw."""

    def __init__(self, *args, **kw):
        super().__init__(*args, **kw)
        self._sweep: Any = None
        self._sweep_loaded = False
        self.angle_index = int(self.summary.get("shown_angle", -1))

    @staticmethod
    def of(r: Report) -> "Report":
        if (r.summary or {}).get("kind") != "sweep":
            return r
        sr = SweepReport(r.id, r.when, r.folder, r.summary, r.name)
        sr.plots = r.plots
        return sr

    @property
    def sweep(self) -> Any:
        if not self._sweep_loaded:
            self._sweep_loaded = True
            folder = self.path()
            if self.folder and os.path.isdir(folder):
                from flight import sweep_store

                try:
                    self._sweep = sweep_store.load(folder)
                except Exception as e:  # a damaged folder: the summary stays
                    print("flow: could not load %s: %s" % (folder, e), file=sys.stderr)
        return self._sweep

    def keep_sweep(self, sweep: Any) -> None:
        self._sweep = sweep
        self._sweep_loaded = True

    def angles(self) -> List[float]:
        return [float(p.get("alpha", 0.0)) for p in self.summary.get("points") or []]

    def shown(self) -> int:
        """The picked angle's index: by default the one nearest the trim
        (the flight's own), else the middle one."""
        n = len(self.angles())
        if n == 0:
            return 0
        if 0 <= self.angle_index < n:
            return self.angle_index
        return n // 2

    @property
    def results(self) -> Optional[flow.Results]:  # type: ignore[override]
        s = self.sweep
        if s is None or not s.angles:
            return None
        return s.angles[min(self.shown(), len(s.angles) - 1)]

    def state(self) -> dict:
        d = super().state()
        d["summary"] = dict(self.summary, shown_angle=self.angle_index)
        return d


class SweepTunnel(WindTunnel):
    """The Wind Tunnel of a Flight simulation: a sweep over angles."""

    def __init__(self, sim: Any, saved: Optional[dict] = None):
        super().__init__(sim, saved)
        s = (saved or {}).get("settings") or {}
        self.angle_from = float(s.get("angle_from", DEFAULT_FROM))
        self.angle_to = float(s.get("angle_to", DEFAULT_TO))
        self.angle_step = float(s.get("angle_step", DEFAULT_STEP))
        # None: the simulation's cruise (``FlightSimulation.cruise_speed``)
        self.speed_set: Optional[float] = s.get("flight_speed")
        self.reports = [SweepReport.of(r) for r in self.reports]
        self.done: List[dict] = []  # the angles finished in this run
        self.current_angle: Optional[float] = None
        self.run_angles: List[float] = []

    def state(self) -> dict:
        d = super().state()
        d["settings"].update({"angle_from": self.angle_from, "angle_to": self.angle_to,
                              "angle_step": self.angle_step, "flight_speed": self.speed_set})
        return d

    # -- what it is -----------------------------------------------------------

    def angles(self) -> List[float]:
        return angles_between(self.angle_from, self.angle_to, self.angle_step)

    def flight_speed(self) -> Optional[float]:
        return self.speed_set if self.speed_set else self.sim.cruise_speed()

    def angles_text(self) -> str:
        return "%s to %s" % (deg(self.angle_from), deg(self.angle_to))

    def why_not_run(self) -> Optional[Tuple[str, str, Optional[str]]]:
        why = super().why_not_run()
        if why:
            return why
        if not self.sim.wing_bodies():
            return ("Give a body the Wing role first. The lift coefficient uses its area.",
                    "The lift coefficient uses the wing area, and no body has the Wing role.",
                    "In %s's Aircraft settings, give the wing's body the Wing role." % self.sim.name)
        return None

    def check_runnable(self) -> Optional[flow.Foam]:
        """As a Wind Tunnel's, and the wing measured: its area and mean
        chord are what the coefficients are on."""
        foam = super().check_runnable()
        if self.sim.np_balance is None:
            if self.sim.balance_error:
                raise self.refusal(self.sim.balance_error)
            raise self.refusal("The wing is still being measured.", "Run it again in a moment.")
        return foam

    def node(self) -> dict:
        n = super().node()
        n["summary"] = self.angles_text()
        if self.status == "running":
            n["run"]["step"] = self.progress.get("message") or "Running"
        return n

    def report_node(self, r: Report) -> dict:
        if not isinstance(r, SweepReport):
            return super().report_node(r)
        n = {"id": r.id, "kind": "report", "label": r.label(), "icon": "report",
             "rename": True, "delete": True, "folded": r is not self.reports[0],
             "children": plots.nodes(r.id, self.plot_defs(r))}
        tf = self.flight_of(r)
        glide = (tf.get("flight") or {}).get("best_glide") if tf else None
        if glide and glide.get("CD"):
            n["headline"] = {"text": "best glide 1:%d" % round(glide["CL"] / glide["CD"]), "tone": "info"}
        return n

    def plot_defs(self, r: Report) -> List[tuple]:
        """A sweep's plots: its flow at the angle picked, and its balance."""
        if not isinstance(r, SweepReport):
            return super().plot_defs(r)
        return list(plots.SWEEP)

    # -- settings ---------------------------------------------------------------

    def panel(self) -> dict:
        base = super().panel()
        running = self.status in ("running", "waiting")
        speed = self.flight_speed()
        weight = self.sim.mass_kg()

        def angle(id_: str, label: str, value: float, tip: str) -> dict:
            return {"type": "number", "id": id_, "label": label, "value": value, "unit": "°",
                    "decimals": 1, "min": -MAX_ANGLE, "max": MAX_ANGLE, "disabled": running, "tip": tip}

        frm = angle("angle_from", "From", self.angle_from, "The first angle of the wing to the air")
        to = angle("angle_to", "To", self.angle_to, ("The last angle. Go past the stall to "
                                                     "see where it happens."))
        step = {"type": "number", "id": "angle_step", "label": "Every", "value": self.angle_step,
                "unit": "°", "decimals": 1, "min": 0.5, "max": 10.0, "disabled": running,
                "tip": ("The step between angles, in degrees. Each angle is calculated "
                        "separately on the same mesh.")}
        slip = {"type": "number", "id": "sideslip", "label": "Sideslip", "value": None, "placeholder": 0.0,
                "unit": "°", "decimals": 1, "disabled": True, "tip": SIDESLIP_LATER}
        spd = {"type": "number", "id": "flight_speed", "label": "Speed", "value": self.speed_set,
               "placeholder": round(speed, 1) if speed and not self.speed_set else None, "unit": "m/s",
               "decimals": 1, "disabled": running,
               "tip": ("%s km/h. " % fmt(speed * 3.6) if speed else "") +
               ("The speed of the air, which sets the Reynolds number of the polar. Each "
                "angle is then flown at the speed where the lift equals the weight.")}
        speed_note = {"type": "note", "tone": "muted",
                      "text": (("Cruising at %s g, from the simulation. Type another "
                                "weight to change it.")
                               % fmt(weight * 1000.0, 3)) if weight and not self.speed_set else
                      ("Type a speed. The simulation does not have a weight or a wing yet."
                       if not speed else "Clear to cruise at the simulation's weight")}
        mesh = {"type": "choice", "id": "mesh", "label": "", "value": self.level, "disabled": running,
                "options": [{"value": k, "label": l, "tip": t} for k, l, t in LEVELS]}
        n = len(self.angles())
        took = MESH_MINUTES[self.level] + FIRST_MINUTES[self.level] + NEXT_MINUTES[self.level] * (n - 1)
        mesh_note = {"type": "note", "tone": "muted",
                     "text": "%d angle%s, %s" % (n, "" if n == 1 else "s", about(took))}
        simple = [
            {"title": "Angles", "controls": [frm, to, spd, speed_note]},
            {"title": "Mesh", "controls": [mesh, mesh_note]},
        ]
        # Advanced: the angles' step and sideslip, then the Wind Tunnel's
        # own (its reference values are the wing's here: none to type);
        # the streamlines are the report's Flow plot's (``plot_panel``)
        rest = [sec for sec in base["advanced"] if sec.get("title") not in ("Flow", "Mesh", "Reference")]
        advanced = [
            {"title": "Angles", "controls": [frm, to, step, slip, spd, speed_note]},
            {"title": "Mesh", "controls": [mesh, mesh_note]},
        ] + rest
        foot = base["foot"]
        return dict(base, sections=simple, advanced=advanced, foot=foot)

    def input(self, id: str, value: Any) -> None:
        if id in ("angle_from", "angle_to", "angle_step", "flight_speed", "sideslip"):
            if self.status in ("running", "waiting"):
                raise wire.RpcError("Stop the run to change its settings")
            if id == "sideslip":
                raise wire.RpcError(SIDESLIP_LATER)
            if id == "flight_speed":
                if value is not None and float(value) <= 0:
                    raise wire.RpcError("The speed must be more than 0")
                self.speed_set = float(value) if value is not None else None
                return
            if value is None:
                value = {"angle_from": DEFAULT_FROM, "angle_to": DEFAULT_TO, "angle_step": DEFAULT_STEP}[id]
            v = float(value)
            if id == "angle_step":
                if not 0.5 <= v <= 10.0:
                    raise wire.RpcError("Every 0.5° to 10°")
                self.angle_step = v
            else:
                if abs(v) > MAX_ANGLE:
                    raise wire.RpcError("Type angles from −30° to 30°")
                lo, hi = (v, self.angle_to) if id == "angle_from" else (self.angle_from, v)
                if hi <= lo:
                    raise wire.RpcError("The last angle must be larger than the first")
                if len(angles_between(lo, hi, self.angle_step)) > MAX_ANGLES:
                    raise wire.RpcError("At most %d angles are allowed. Use larger steps." % MAX_ANGLES)
                self.angle_from, self.angle_to = lo, hi
            return
        super().input(id, value)

    def plot_input(self, r: Report, key: str, id: str, value: Any) -> None:
        """The angle the flow shows at (the report's slider, the Flow
        plot's), then the Wind Tunnel's own."""
        if id == "angle":
            if not isinstance(r, SweepReport):
                raise wire.RpcError("There are no results to show")
            i = max(0, min(len(r.angles()) - 1, int(round(float(value)))))
            if i != r.shown():
                self.traced = None
            r.angle_index = i
            return
        super().plot_input(r, key, id, value)

    def plot_panel(self, r: Report, key: str) -> Optional[dict]:
        """A sweep's Flow plot has the angle it shows the flow at first;
        its Balance says what it marks."""
        if not isinstance(r, SweepReport):
            return super().plot_panel(r, key)
        if key == "balance":
            return {"node": plots.plot_id(r.id, key), "title": "Balance", "icon": "balance",
                    "subtitle": plots.subtitle(r, self), "sections": [{"controls": [
                        {"type": "note", "tone": "muted",
                         "text": "The CG and the neutral point of this run, on the wing root"}]}]}
        p = super().plot_panel(r, key)
        angles = r.angles()
        if p is not None and key == "flow" and len(angles) > 1:
            i = r.shown()
            p["sections"].insert(0, {"controls": [
                {"type": "slider", "id": "angle", "label": "Angle", "value": float(i), "min": 0.0,
                 "max": float(len(angles) - 1), "step": 1.0, "text": deg(angles[i])}]})
        return p

    def streamline_subtitle(self, r: Report) -> Optional[str]:
        """The angle picked in the report: the lines are traced in its
        flow, and follow the slider."""
        if isinstance(r, SweepReport) and r.angles():
            return "at %s" % deg(r.angles()[r.shown()])
        return None

    def shown_sweep_report(self) -> Optional[SweepReport]:
        sel = self.tab.find(self.tab.selected or "")[2]
        if isinstance(sel, SweepReport) and sel in self.reports:
            return sel
        r = self.reports[0] if self.reports else None
        return r if isinstance(r, SweepReport) else None

    # -- running ------------------------------------------------------------------

    def start(self, foam: Optional[flow.Foam]) -> None:
        self.done = []
        self.current_angle = None
        super().start(foam)

    def _event(self, e: dict) -> None:
        kind = e.get("kind")
        with self.tab.lock:
            if kind == "angle":
                self.done.append({"angle": float(e.get("angle", 0.0)), "point": e.get("point") or {},
                                  "iterations": e.get("iterations"), "converged": e.get("converged", True),
                                  "at": time.monotonic() - self.started})
                self.live_res = {"iteration": []}
            elif kind == "iteration" and e.get("angle") is not None:
                a = float(e["angle"])
                if self.current_angle != a:
                    self.current_angle = a
                    self.live_res = {"iteration": []}
        super()._event(e)
        with self.tab.lock:
            if self.progress.get("stage") == "solve":
                count = len(self.run_angles or self.angles())
                k = min(len(self.done) + 1, count)
                self.progress["message"] = "Solving angle %d of %d" % (k, count)

    def sweep_setup(self) -> Any:
        """What the sweep runs: the simulation's wing (its area, span and
        mean chord: the coefficients are on them) and CG, the angles, the
        speed, the mesh."""
        from flight.sweep import SweepSetup

        sim = self.sim
        if sim.np_balance is None:
            raise flow.RunFailed(sim.balance_error or ("The wing is still being measured. Run "
                                                       "it again in a moment."))
        speed = self.flight_speed()
        if not speed:
            raise flow.RunFailed("Type a speed. The simulation does not have a weight yet.")
        ref = sim.np_balance.reference
        cg = sim.cg_point()
        if cg is None:  # a quarter of the mean chord, at its height
            cg = (ref.mac_leading_edge[0] + 0.25 * ref.chord, 0.0, ref.mac_leading_edge[2])
        return SweepSetup(speed=speed, direction=sim.direction(), reference=ref, cg=tuple(cg),
                          angles=self.angles(), mesh=self.level, fluid="air")

    def _run(self, foam: Optional[flow.Foam]) -> None:  # noqa: C901 - one run, start to end
        from flight import sweep_store
        from flight.sweep import SweepRun

        report: Optional[Report] = None
        try:
            bodies = self.sim.chosen_bodies()
            mesh = self.tab.mesh_for(bodies)
            if mesh is None:
                raise flow.RunFailed("The simulation does not have any bodies in the air")
            setup = self.sweep_setup()
            flown = self.flown_now()
            self.run_angles = list(setup.angles)
            rid = new_id("r")
            folder = os.path.join("reports", rid)
            from common import DATA

            case_dir = flow.case_folder(os.path.join(DATA, folder, "case"), rid)
            if REPLAY:
                rec = self.tab.ext.sweep_recording_for(mesh, self.inside_names())
                if rec is None:
                    raise flow.RunFailed("There is no recorded sweep of this part to play (replay mode)")
                results = sweep_store.replay(rec, self._event, self.cancel, pause_at=self.tab.ext.pause_at)
                self.run_angles = [p.alpha for p in results.points]
            elif RECORD_TO:
                results = sweep_store.record(RECORD_TO, foam, setup, mesh, case_dir, self._event, self.cancel,
                                             note=self.tab.part.get("label", ""), processors=self.processors)
            else:
                results = SweepRun(foam, setup, mesh, case_dir, self._event, self.cancel,
                                   self.processors).run()
            summary = dict(results.summary(), kind="sweep")
            summary.update({
                # the shape of the part that ran, not today's: the part
                # can change while it runs
                "shape": shape_of(mesh),
                "bodies": bodies,
                "level": self.level,
                "flown": flown,
                "processors": (results.engine or {}).get("processors") or self.run_processors,
            })
            report = SweepReport(rid, stamp(now()), folder, summary)
            # the pitch power, when the run started before it was worked out
            # and the part is still the one it ran on (``flown``)
            pitch = self.sim.pitch_power
            if flown["pitch"] is None and pitch is not None and not self.stale(report):
                report.summary["flown"] = dict(flown, pitch=pitch.to_json())
            report.angle_index = -1
            os.makedirs(report.path(), exist_ok=True)
            sweep_store.save(results, report.path())
            report.keep_sweep(results)
            # the part it ran on, at the sweep's folder's root: its report
            # draws on it once the part has changed
            flow.store.save_mesh(mesh, report.path())
            report.keep_mesh(mesh)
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
            log = tunnel.fault_log()
            with self.tab.lock:
                self.status = "idle"
                self.error = tunnel.FAULT
                self.log = log
        self.tab.run_finished(self, report)

    def inside_names(self) -> List[str]:
        """The names of the solids inside another (weight only): the air
        never reaches them, so a recording with or without them is the
        same run."""
        part = self.tab.part
        return [b.get("name") or b["id"] for b in part.get("bodies", []) if b["id"] in self.tab.inside]

    def report_bodies(self, r: Report) -> List[str]:
        if isinstance(r, SweepReport):
            return list(r.summary.get("bodies") or [])
        return super().report_bodies(r)

    # -- the right pane while it runs ---------------------------------------------

    def running_panel(self) -> dict:
        p = self.progress
        stage = p.get("stage") or "mesh"
        angles = self.run_angles or self.angles()
        steps: List[dict] = []
        mesh_detail = []
        if self.cells:
            mesh_detail.append("%s cells" % format(self.cells, ","))
        t = self.stage_times.get("mesh")
        if t is not None and not REPLAY:
            mesh_detail.append(minutes(t))
        steps.append({"label": "Mesh around the part", "detail": " · ".join(mesh_detail) or None,
                      "state": "running" if stage == "mesh" else "done"})
        last = self.stage_times.get("mesh") or 0.0
        for d in self.done:
            took = None if REPLAY else minutes(d["at"] - last)
            last = d["at"]
            lift = "lift %s" % signed((d["point"] or {}).get("CL", 0.0))
            steps.append({"label": "Angle %s" % deg(d["angle"]), "state": "done",
                          "detail": " · ".join(x for x in (lift, took) if x)})
        left = angles[len(self.done):]
        if stage != "mesh" and left:
            it = p.get("iteration")
            steps.append({"label": "Angle %s" % deg(left[0]), "state": "running",
                          "detail": "iteration %d" % it if it else None})
            left = left[1:]
        if left:
            label = "Angle %s" % deg(left[0]) if len(left) == 1 else "Angles %s to %s" % (deg(left[0]), deg(left[-1]))
            steps.append({"label": label, "state": "waiting",
                          "detail": "%d to go" % len(left) if len(left) > 1 else None})
        sections: List[dict] = [{"title": "Steps", "controls": [{"type": "steps", "steps": steps}]}]
        # the lift points filling in as each angle finishes
        pts = [[d["angle"], (d["point"] or {}).get("CL", 0.0)] for d in self.done]
        series = [{"label": "Lift coefficient", "points": pts, "dots": True}]
        if self.live.get("Cl") and self.current_angle is not None and stage == "solve":
            series.append({"label": "Settling", "points": [[self.current_angle, self.live["Cl"][-1]]],
                           "dots": True})
        lo, hi = (min(angles), max(angles)) if angles else (DEFAULT_FROM, DEFAULT_TO)
        sections.append({"title": "Lift coefficient so far", "controls": [{
            "type": "chart", "id": "sweep-lift", "x_label": "Angle of the wing to the air, %s to %s"
            % (deg(lo), deg(hi)), "series": series, "x_range": [lo, hi]}]})
        res = self.live_res
        if res.get("iteration"):
            rseries = []
            for k, label in (("p", "Pressure"), ("Ux", "Air speed"), ("k", "Turbulence")):
                ys = res.get(k) or []
                rp = [[float(x), float(y)] for x, y in zip(res["iteration"], ys) if y]
                if rp:
                    rseries.append({"label": label, "points": thin(rp, 300)})
            if rseries:
                sections.append({"title": "Settling, angle %s" % deg(self.current_angle or 0.0), "controls": [{
                    "type": "chart", "id": "residuals", "log_y": True, "x_label": "Step",
                    "y_label": "change per step", "series": rseries}]})
        sub = [self.level_label(), "%d cores" % (self.processors or default_processors(4))]
        if self.started_at:
            sub.insert(0, "Started %s" % self.started_at[-5:])
        left_t = self.time_left()
        if left_t:
            sub.append("about %s" % left_t)
        return {"node": self.id, "title": "%s · running" % self.name,
                "subtitle": "%s · %s" % (self.sim.name, " · ".join(sub)), "icon": "flow",
                "actions": [{"action": "stop", "label": "Stop", "icon": "stop"}],
                "sections": sections}

    # -- the report ---------------------------------------------------------------

    def flown_now(self) -> dict:
        """What a run flies with, kept with its report (``flown``): the
        weight (kg), the CG (aircraft axes, m), the cruise speed (m/s), the
        elevons' pitch power, the aim, and where the wing root is (aircraft
        axes, m; the CG's mm are from its leading edge). The CG and the
        speed are its setup's in a run (None: none yet, the setup's stand-in),
        not in a replay, whose setup is the recording's. The pitch power is
        None when the run started before it was worked out: the report takes
        it once there (``flown``)."""
        sim = self.sim
        pitch = sim.pitch_power
        cg = sim.cg_point()
        return {
            "mass": sim.mass_kg(),
            "cg": list(cg) if cg is not None else None,
            "speed": self.flight_speed(),
            "pitch": pitch.to_json() if pitch is not None else None,
            "aim": getattr(sim, "aim", None),
            "root_le": list(sim.np_balance.root_le) if sim.np_balance is not None else None,
            "root_offset": sim.planform.root_offset if sim.planform is not None else None,
        }

    def flown(self, r: SweepReport) -> dict:
        """What a report's flight numbers are worked out at: what its run
        had. A report from before runs kept it takes
        the CG and the speed its sweep ran at and today's weight, pitch
        power, aim and root, the only ones there are. The pitch power is
        worked out about a fixed CG, from the shape alone, so a run that
        started before it was there takes today's while the part is still
        the one it ran on, and keeps it."""
        from flight.analysis import ControlPower

        setup = r.summary.get("setup") or {}
        kept = r.summary.get("flown")
        pitch = self.sim.pitch_power
        if kept is None:
            kept = dict(self.flown_now(), pitch=pitch, cg=None, speed=None)
        elif kept.get("pitch") is not None:
            kept = dict(kept, pitch=ControlPower(**kept["pitch"]))
        elif pitch is not None and not self.stale(r):
            r.summary["flown"] = dict(kept, pitch=pitch.to_json())
            kept = dict(kept, pitch=pitch)
        cg = kept.get("cg") or setup.get("cg")
        return dict(kept, cg=tuple(cg) if cg else None,
                    speed=kept.get("speed") or setup.get("speed") or self.flight_speed())

    def flight_of(self, r: SweepReport) -> Optional[dict]:
        """What the sweep means for flying at the weight, CG, pitch power
        and speed its run had (``flown``; ``flight.tunnel.analyse_sweep``:
        instant)."""
        from flight.model import MassProperties, PolarPoint
        from flight.sweep import SweepResults
        from flight.tunnel import analyse_sweep

        s = r.summary
        f = self.flown(r)
        mass, cg = f["mass"], f["cg"] or (0.0, 0.0, 0.0)
        setup = s.get("setup") or {}
        if not mass:
            return None
        sweep = SweepResults(setup=setup, points=[PolarPoint.from_json(p) for p in s.get("points") or []],
                             runs=list(s.get("runs") or []), cells=int(s.get("cells") or 0),
                             elapsed=float(s.get("elapsed") or 0.0), engine=dict(s.get("engine") or {}))
        try:
            return analyse_sweep(sweep, MassProperties(mass, tuple(cg)), pitch=f["pitch"],
                                 speed=f["speed"]).to_json()
        except Exception as e:  # a bug: the report still shows the tunnel's
            print("flow: sweep analysis: %s" % e, file=sys.stderr)
            return None

    def report_panel(self, r: Report, shown: Optional[str] = None) -> dict:
        if not isinstance(r, SweepReport):
            return super().report_panel(r, shown)
        s = r.summary
        sections: List[dict] = []
        tf = self.flight_of(r)
        if tf is None:
            sections.append({"controls": [{"type": "note", "tone": "warning",
                                           "text": ("This run did not have a weight. Give "
                                                    "the bodies materials or type the "
                                                    "weight, then run it again to see how it "
                                                    "flies.")}]})
        else:
            f = self.flown(r)
            sections.extend(flight_report.sections(tf["flight"], self.aim_label(f.get("aim")),
                                                   tunnel=tf, weight=f["mass"]))
            if sections and sections[0].get("title") is None:
                sections[0] = plots.section(dict(sections[0], title="Balance"), r.id, "balance", shown)
        sections.append(plots.section(self.angle_section(r), r.id, "flow", shown))
        sections.append(self.run_section(r))
        return {"node": r.id, "title": r.name or "Report · %s" % when_long(r.when),
                "subtitle": "%s · %s · %s" % (self.sim.name, self.name, self.angles_text_of(r)),
                "icon": "report",
                "actions": [
                    {"action": "compare", "label": "Compare…", "disabled": True,
                     "tip": "Not supported yet"},
                    {"action": "export", "label": "Export", "icon": "export", "size": "small",
                     "disabled": True, "tip": "Not supported yet"},
                ],
                "sections": sections}

    def status_of(self, r: Report) -> Optional[str]:
        """The status bar's line for a sweep's report: its margin, where it
        trims, its best glide (the design's)."""
        if not isinstance(r, SweepReport):
            return None
        tf = self.flight_of(r)
        f = (tf or {}).get("flight") or {}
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

    def aim_label(self, aim: Optional[str] = None) -> Optional[str]:
        """The aim's words: ``aim`` (a run's), else the simulation's."""
        from sims import AIMS

        return dict((k, l) for k, l, _, _ in AIMS).get(aim or getattr(self.sim, "aim", ""), None)

    def angles_text_of(self, r: SweepReport) -> str:
        a = r.angles()
        return "%s to %s" % (deg(min(a)), deg(max(a))) if a else self.angles_text()

    def angle_section(self, r: SweepReport) -> dict:
        """What only the tunnel has: the flow at each angle, picked."""
        angles = r.angles()
        i = r.shown()
        controls: List[dict] = []
        if len(angles) > 1:
            controls.append({"type": "slider", "id": "angle", "label": "Angle", "value": float(i),
                             "min": 0.0, "max": float(len(angles) - 1), "step": 1.0,
                             "text": deg(angles[i])})
        pts = r.summary.get("points") or []
        if pts and i < len(pts):
            p = pts[i]
            controls.append({"type": "values", "rows": [
                {"label": "Lift coefficient", "value": fmt(p.get("CL", 0.0), 3), "strong": True},
                {"label": "Drag coefficient", "value": fmt(p.get("CD", 0.0), 3)},
                {"label": "Pitch about the CG", "value": fmt(p.get("Cm", 0.0), 2),
                 "tip": ("The moment coefficient about the CG of this run, based on the "
                         "mean chord")},
            ]})
        if r.results is None:
            controls.append({"type": "note", "tone": "info",
                             "text": ("The flow of this run is not on this computer. Run "
                                      "it again to see it.")})
        else:
            controls.append({"type": "note", "tone": "muted",
                             "text": ("The view shows the pressure on the part and the "
                                      "streamlines at this angle")})
        return {"title": "Pressure and streamlines", "controls": controls}

    def run_section(self, r: SweepReport) -> dict:
        s = r.summary
        runs = s.get("runs") or []
        rows = [
            {"label": "Cells", "value": format(int(s.get("cells") or 0), ",")},
            {"label": "Angles", "value": str(len(runs))},
            {"label": "Steps", "value": str(sum(int(x.get("iterations") or 0) for x in runs))},
            {"label": "Time", "value": minutes(float(s.get("elapsed") or 0.0)) +
             (" on %d cores" % s["processors"] if s.get("processors") else "")},
            {"label": "Speed", "value": fmt(float((s.get("setup") or {}).get("speed") or 0.0), 3),
             "unit": "m/s"},
        ]
        controls: List[dict] = [{"type": "values", "rows": rows}]
        unsettled = [x["angle"] for x in runs if not x.get("converged", True)]
        if unsettled:
            controls.append({"type": "note", "tone": "warning",
                             "text": "At %s, the forces had not fully settled" % ", ".join(deg(a) for a in unsettled)})
        return {"title": "The run", "controls": controls}

    # -- layers ---------------------------------------------------------------------

    def send_layers(self, r: Report, key: Optional[str], sent: Dict[str, Any]) -> None:
        """The picked angle's pressure and streamlines: a new angle sends
        them again."""
        if isinstance(r, SweepReport):
            k = (r.id, r.shown())
            if sent.get("sweep_angle") != k:
                for lid in ("pressure", "streamlines", "tunnel"):
                    sent.pop(lid, None)
                self.traced = None
                sent["sweep_angle"] = k
        super().send_layers(r, key, sent)

    def layer_meta(self, r: Report, key: Optional[str]) -> List[dict]:
        """The Flow plot's pressure and streamlines at the angle picked;
        Balance's CG and the tunnel's neutral point on the root (marks: no
        handle, the run is what it is), as the design's report draws
        them."""
        layers = super().layer_meta(r, key)
        if isinstance(r, SweepReport) and key == "balance":
            marks = self.report_marks(r)
            if marks:
                layers.append({"id": "report_balance", "label": "CG and neutral point", "visible": True,
                               "marks": marks})
        return layers

    def report_marks(self, r: SweepReport) -> List[dict]:
        from aircraft import _shift, span_direction
        from flight.planform import aircraft_to_part

        tf = self.flight_of(r)
        np_x = ((tf or {}).get("flight") or {}).get("neutral_point")
        f = self.flown(r)
        cg, root_le, root_offset = f["cg"], f.get("root_le"), f.get("root_offset")
        if np_x is None or cg is None or root_le is None or root_offset is None:
            return []
        # where the run had them: the CG it flew, on the root it had
        direction = (r.summary.get("setup") or {}).get("direction") or self.sim.direction()
        le = root_le[0]
        span, off = span_direction(direction), root_offset * 1000.0

        def at(x: float) -> List[float]:
            return _shift(aircraft_to_part((x, 0.0, cg[2]), direction), span, off)

        return [
            {"id": "cg", "at": at(cg[0]), "symbol": "cg", "tone": "info",
             "label": "CG %d mm" % round((cg[0] - le) * 1000.0)},
            {"id": "neutral", "at": at(np_x), "symbol": "diamond",
             "label": "Neutral point %d mm" % round((np_x - le) * 1000.0)},
        ]


def is_sweep(a: Any) -> bool:
    return isinstance(a, SweepTunnel)


__all__ = ["SweepTunnel", "SweepReport", "KIND", "TITLE", "angles_between"]
