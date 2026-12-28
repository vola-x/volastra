"""The Flight Analysis in the Flow tab: its run and
its report, over the wire as the app speaks it (``main.py`` as a
process, the host ``test_flight_ui.ShowcaseHost``: the surface showcase's
bodies, its sections as the app's FreeCAD cut them), the engines
replayed from ``recordings/flying-wing-analysis`` (flow5 and AVL, made
by ``make flight-recording``); and its parts in the extension's own
process: the aircraft made from the part with the picked hinges, lift
along the span, the elevons turned to their trim, the run on the app's
built-in estimate when neither flow5 nor AVL is installed.

Checks: it waits for its hinges, its Run saying which to pick; picked,
it runs, its progress in the row, the pill and the right pane, its
steps ticked, Stop cancelling it; its report under it, selected: the
cards, the speed bar (the stall red, to best glide green, the ticks
toned), the four charts, stability and the five modes as verdicts, who
computed what in the run's details; in the view lift along the span with
where it stalls first, the CG and the neutral point, the elevons at trim
over their ghosts; the view's nose up the screen.
"""

from __future__ import annotations

import json
import math
import os
import shutil
import tempfile
import threading
import time
import unittest

import helpers  # noqa: F401

import test_flight_ui as ui
import wire
from test_main import is_view, node, panel_controls

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
RECORDING = os.path.join(ROOT, "recordings", "flying-wing-analysis")
# the elevons' top front edges (the hinges the recording was made with
# are picked in the app; these are near them, along each elevon)
HINGE_L = {"from": [110.0, 102.84, 13.96], "to": [410.0, 214.51, 25.44], "edge": "Edge57",
           "body": "elevon_l", "label": "Edge · 320 mm"}
HINGE_R = {"from": [-110.0, 102.84, 13.96], "to": [-410.0, 214.51, 25.44], "edge": "Edge80",
           "body": "elevon_r", "label": "Edge · 320 mm"}


def results_np(recording):
    with open(os.path.join(recording, "results", "flight.json")) as f:
        return json.load(f)["neutral_point"]


def pane_section(view, title):
    found = [s for s in (view.get("pane") or {}).get("sections", []) if s.get("title") == title]
    return found[0] if found else None


@unittest.skipUnless(os.path.isfile(os.path.join(RECORDING, "meta.json")), "no recorded Flight Analysis")
class FlightAnalysisRunTests(unittest.TestCase):
    def setUp(self):
        self.data = tempfile.mkdtemp(prefix="flow analysis ")
        self.host = ui.ShowcaseHost(self.data)

    def tearDown(self):
        self.host.close()
        shutil.rmtree(self.data, ignore_errors=True)

    def call(self, method, **params):
        params["session"] = 1
        r = self.host.call(method, params)
        self.assertEqual(r["type"], "response", r)
        return r["result"]

    def analysis(self):
        """A Flight simulation of the showcase, its Flight Analysis added."""
        self.call("mode.open", mode="flow", part=ui.PART, saved=None)
        v = self.call("mode.new", kind="flight")
        sim = v["selected"]
        v = self.call("mode.add", kind="flight_analysis", node=sim)
        return v["selected"], v

    def picked(self):
        fa, _ = self.analysis()
        self.call("mode.input", node=fa, id="hinge:elevon_l", value=HINGE_L)
        v = self.call("mode.input", node=fa, id="hinge:elevon_r", value=HINGE_R)
        return fa, self.ready(v)

    def ready(self, v):
        """The view once Run can be pressed: it is greyed while the part is
        weighed."""
        def can_run(view):
            return not node(view, label="Flight Analysis")["run"].get("disabled")
        return v if can_run(v) else self.until_view(can_run, fresh=False)

    def until_view(self, test, timeout=60, fresh=True):
        if fresh:
            self.host.events = []
        e = self.host.pump(lambda e: is_view(e) and test(e[0]["params"]["view"]), timeout)
        return e[0]["params"]["view"]

    def test_it_waits_for_its_hinges(self):
        fa, v = self.analysis()
        row = node(v, label="Flight Analysis")
        self.assertEqual(row["summary"], "Quick")
        self.assertTrue(row["run"]["disabled"])
        self.assertEqual(row["run"]["tip"], "Select the hinges of Elevon L and Elevon R first")
        foot = v["settings"]["foot"]
        self.assertEqual(foot[0]["text"], "Select the hinges of Elevon L and Elevon R first")
        self.assertTrue(foot[1]["disabled"])
        hinges = [c for c in panel_controls(v["settings"]) if c["type"] == "axis"]
        self.assertEqual([(h["label"], h["waiting"]) for h in hinges], [("Elevon L", True), ("Elevon R", False)])
        # Run refused (from the palette or a key: nothing greyed pressed),
        # saying why and what to do: in the view answered, naming the row it answers
        answer = self.host.call("mode.run", {"session": 1, "node": fa})
        self.assertEqual(answer["type"], "response")
        refused = answer["result"]["refusal"]
        self.assertEqual(refused["title"], "Unable to run the Flight Analysis")
        self.assertEqual(refused["reason"], "Elevon L and Elevon R do not have hinges yet.")
        self.assertIn("then select the edge or axis it rotates about", refused["todo"])
        self.assertEqual(refused["on"], {"node": fa})
        self.assertNotIn("refusal", self.call("mode.select", node=fa), "said once, in that answer")
        v = self.call("mode.input", node=fa, id="hinge:elevon_l", value=HINGE_L)
        self.assertEqual(node(v, label="Flight Analysis")["run"]["tip"], "Select the hinge of Elevon R first")
        v = self.ready(self.call("mode.input", node=fa, id="hinge:elevon_r", value=HINGE_R))
        run = node(v, label="Flight Analysis")["run"]
        self.assertEqual((run.get("disabled"), run["tip"]), (False, "Run Flight Analysis"))
        # the settings: travel, speeds up to, Detail one of two
        travel = [c for c in panel_controls(v["settings"]) if c.get("id") == "travel"][0]
        self.assertEqual((travel["value"], travel["unit"]), (15.0, "°"))
        detail = [c for c in panel_controls(v["settings"]) if c.get("id") == "detail"][0]
        self.assertEqual(([o["label"] for o in detail["options"]], detail["value"]), (["Quick", "Careful"], "quick"))
        self.assertEqual(v["forward"], [0.0, -1.0, 0.0], "the nose to the part's -Y: up the screen from above")

    def test_it_runs_and_its_report_reads_as_d1(self):
        fa, _ = self.picked()
        # held at half way: its progress in the row, the pill and the pane
        self.call("extension.replay", pause_at=0.5)
        self.call("mode.run", node=fa)
        v = self.until_view(lambda v: node(v, label="Flight Analysis")["run"]["state"] == "running"
                            and (v.get("progress") or {}).get("fraction", 0) >= 0.4)
        row = node(v, label="Flight Analysis")["run"]
        self.assertTrue(row["step"])
        self.assertEqual(v["progress"]["label"], "Flight Analysis")
        self.assertTrue(v["busy"])
        self.assertEqual(v["pane"]["title"], "Flight Analysis · running")
        steps = [c for c in panel_controls(v["pane"]) if c["type"] == "steps"][0]["steps"]
        self.assertEqual([s["label"] for s in steps], ["Cut the wing across its span",
                                                       "Lift, drag and pitch at each angle",
                                                       "Stability and the flight modes"])
        self.assertEqual(steps[0]["state"], "done")
        self.assertIn("control surfaces", steps[0]["detail"])
        self.assertEqual(v["pane"]["actions"][0]["action"], "stop")
        self.call("extension.replay", pause_at=None)
        v = self.until_view(lambda v: node(v, label="Flight Analysis")["run"]["state"] == "idle"
                            and node(v, label="Flight Analysis")["children"])
        report = node(v, label="Flight Analysis")["children"][0]
        self.assertEqual(v["selected"], report["id"], "the new report shows")
        self.assertTrue(report["headline"]["text"].startswith("margin "))
        self.assertTrue(v["status"].startswith("Static margin "), v["status"])
        self.assertIn("best glide 1 : ", v["status"])
        # the right pane: D1
        cards = v["pane"]["sections"][0]["controls"]
        self.assertEqual(cards[0]["type"], "scale")
        self.assertEqual([c["label"] for c in cards[1]["cards"]], ["Trims at", "Best glide", "Slowest sink"])
        # the recording's weight: its results are for it
        with open(os.path.join(RECORDING, "aircraft.json")) as f:
            grams = round(1000 * json.load(f)["mass"]["mass"])
        self.assertIn("%d g" % grams, cards[1]["cards"][0]["detail"])
        speeds = pane_section(v, "Speed Range")["controls"]
        self.assertEqual([z["tone"] for z in speeds[0]["zones"]], ["error", "good"])
        self.assertEqual([m["label"].rsplit(" ", 1)[0] for m in speeds[0]["marks"]],
                         ["Stall", "Slowest sink", "Trim", "Best glide"])
        span = pane_section(v, "Lift Along the Span")
        self.assertEqual(span["plot"], report["id"] + "/span")
        self.assertTrue(any("highest for the chord" in c.get("text", "") for c in span["controls"]))
        charts = [c["id"] for s in v["pane"]["sections"] for c in s["controls"] if c["type"] == "chart"]
        self.assertEqual(charts, ["lift-pitch", "polar", "sink", "trim"])
        stability = pane_section(v, "Stability")["controls"][0]
        self.assertEqual([r["label"] for r in stability["rows"]], ["Pitch", "Weathercock", "Roll from sideslip"])
        modes = pane_section(v, "Flight Modes")["controls"][0]["rows"]
        self.assertEqual(sorted(m["label"].replace(" (rough)", "") for m in modes),
                         ["Dutch roll", "Phugoid", "Roll", "Short period", "Spiral"])
        run = pane_section(v, "The run")["controls"]
        with open(os.path.join(RECORDING, "meta.json")) as f:
            engines = json.load(f)["engines"]
        said = " ".join(c.get("text", "") for c in run)
        for who in engines.values():
            self.assertIn(who, said, "who computed what, in the run's details")
        self.assertNotIn("left out of this analysis", said, "the winglets are in it")
        self.assertEqual(v["pane"]["subtitle"], "Flight Simulation 001 · Flight Analysis · Quick")
        # The simulation now shows the analysis's neutral
        # point (the margin at its own CG), and says so
        with open(os.path.join(RECORDING, "aircraft.json")) as f:
            root_le = json.load(f)["wings"][0]["stations"][0]["leading_edge"][0]
        np_mm = round((results_np(RECORDING) - root_le) * 1000.0)
        sim_row = node(v, label="Flight Simulation 001")
        if sim_row.get("headline") is None:
            # the simulation's own balance may still be on its way (the
            # winglets' cut is more stations than it was)
            v = self.until_view(lambda v: node(v, label="Flight Simulation 001").get("headline") is not None)
            sim_row = node(v, label="Flight Simulation 001")
        sv = self.call("mode.select", node=sim_row["id"])
        scale = [c for c in panel_controls(sv["settings"]) if c.get("type") == "scale"][0]
        self.assertTrue(scale["detail"].startswith("Neutral point %d mm" % np_mm), scale["detail"])
        self.assertIn("Neutral point from the Flight Analysis, 16 Oct 09:5", scale["detail"])
        self.assertEqual(sim_row["headline"]["text"], scale["label"].replace("Static margin ", ""))
        # the view, a plot at a time: the report's row
        # shows Balance, the CG and the neutral point
        v = self.call("mode.select", node=report["id"])
        lids = [l["id"] for l in v["layers"]]
        self.assertIn("report_balance", lids)
        self.assertNotIn("span_lift", lids)
        self.assertEqual(v["settings"]["title"], "Balance")
        self.assertTrue(pane_section(v, "Balance")["shown"])
        # Lift Along the Span: the lift with where it stalls first
        v = self.call("mode.select", node=report["id"] + "/span")
        lids = [l["id"] for l in v["layers"]]
        for lid in ("span_base", "span_lift", "span_marks"):
            self.assertIn(lid, lids)
        self.assertNotIn("report_balance", lids)
        marks = [l for l in v["layers"] if l["id"] == "span_marks"][0]["marks"]
        self.assertEqual(marks[0]["label"], "Lift along the span, at trim")
        self.assertTrue(marks[1]["label"].startswith("Stalls first here, "), marks[1]["label"])
        self.assertLess(marks[1]["at"][0], 0.0, "on the right wing: the part's -X")
        self.assertTrue(pane_section(v, "Lift Along the Span")["shown"])
        self.assertFalse(pane_section(v, "Balance")["shown"])
        # Wing Geometry: the sections flow5 flew, both
        # halves, the part see-through under them, the key to the lines
        self.assertEqual([c["label"] for c in node(v, id=report["id"])["children"]][-1], "Wing Geometry")
        v = self.call("mode.select", node=report["id"] + "/geometry")
        layers = {l["id"]: l for l in v["layers"]}
        for lid in ("geometry_edges", "geometry_sections"):
            self.assertTrue(layers[lid]["over"], lid)
        self.assertNotIn("span_lift", layers)
        self.assertEqual([k["label"] for k in layers["geometry_sections"]["key"]],
                         ["Sections flown", "Section edges"])
        self.assertEqual(v["part"], "faded")
        self.assertEqual(v["settings"]["title"], "Wing Geometry")
        geometry = pane_section(v, "Wing Geometry")
        self.assertTrue(geometry["shown"])
        rows = geometry["controls"][0]["rows"]
        self.assertEqual(rows[0]["label"], "Sections")
        self.assertGreaterEqual(int(rows[0]["value"]), 2)
        self.assertTrue(geometry["controls"][-1]["text"].startswith("The wing as flow5 analyses it"))
        # Trim: the elevons turned to their trim, the bodies ghosted
        self.call("mode.select", node=report["id"] + "/trim")
        v = self.until_view(lambda v: any(l["id"] == "elevons_trim" for l in v["layers"]))
        self.assertEqual(v["bodies"].get("elevon_l"), "ghost")
        self.assertEqual(v["bodies"].get("elevon_r"), "ghost")
        self.assertNotIn("span_lift", [l["id"] for l in v["layers"]])
        # the palette's Show Lift Along the Span (once the bar's toggle)
        v = self.call("mode.action", node=report["id"], action="span")
        self.assertEqual(v["selected"], report["id"] + "/span")
        self.assertNotIn("elevons_trim", [l["id"] for l in v["layers"]])
        self.assertNotIn("elevon_l", v["bodies"])
        # the analysis selected: no plot shows
        v = self.call("mode.select", node=fa)
        self.assertFalse(any(l["id"] in ("span_lift", "report_balance", "elevons_trim") for l in v["layers"]))

    def test_stop_cancels_it(self):
        fa, _ = self.picked()
        self.call("extension.replay", pause_at=0.3)
        self.call("mode.run", node=fa)
        self.until_view(lambda v: node(v, label="Flight Analysis")["run"]["state"] == "running")
        self.call("mode.stop", node=fa)
        self.call("extension.replay", pause_at=None)
        v = self.until_view(lambda v: node(v, label="Flight Analysis")["run"]["state"] == "idle")
        self.assertEqual(node(v, label="Flight Analysis")["children"], [], "no report")
        v = self.call("mode.select", node=fa)
        notes = [c.get("text") for c in v["settings"]["foot"] if c["type"] == "note"]
        self.assertIn("Stopped before the end. Run it again to get a report.", notes)


class FakeExt:
    """Enough of ``main.Extension`` for a tab in this process: its peer
    answers ``part.sections`` from the showcase's recording and
    ``part.mesh`` as ``test_flight_ui.ShowcaseHost`` does (the wing, the
    elevons and the winglets as the app meshed them, a box for each
    other body)."""

    def __init__(self):
        with open(ui.SECTIONS) as f:
            self.cut = json.load(f)
        for st in self.cut["stations"]:
            for o in st["outlines"]:
                o["body"] = ui.ident(ui.ENGINE[o["body"]])
        self.peer = self
        self.pause_at = None
        self.done = threading.Event()

    def call(self, method, params, timeout=None):
        if method == "part.sections":
            if (params.get("span") or [0, 0, 0])[2] > 0.9:
                return dict(ui.fin_sections(), revision=1), {}, []
            return dict(self.cut, revision=1), {}, []
        if method == "part.mesh":
            result, (p, t, o) = ui.mesh_answer(params.get("bodies"))
            return result, {"positions": p.tobytes(), "triangles": t.tobytes(), "bodies": o.tobytes()}, []
        raise AssertionError(method)

    def notify(self, *a, **k):
        pass

    def cancel_run(self, a):
        a.stop()

    def request_run(self, tab, a, foam):
        a.start(foam)

    def run_done(self, a):
        self.done.set()

    def flight_recording_for(self, names):
        return None


class InProcessTests(unittest.TestCase):
    """The analysis's parts in the extension's own process."""

    def setUp(self):
        import common

        self.replay = common.REPLAY
        common.REPLAY = False
        import mass
        import tab as tabmod

        self.ext = FakeExt()
        self.t = tabmod.FlowTab(self.ext, 1, json.loads(json.dumps(ui.PART)), None)
        self.t.layer = lambda *a, **k: None
        self.t.send_view = lambda: None
        self.t.mass = mass.PartMass(revision=1, mass=0.8, centre=[0.0, 4.0, 4.0],
                                    inertia=[[0.022, 0, 0], [0, 0.008, 0], [0, 0, 0.030]])
        self.t.weighed_for = self.t.changes
        self.t.weigh = lambda: None
        self.sim = self.t.new("flight")
        self.wait(lambda: self.sim.np_balance is not None and not self.sim.balancing)
        self.sim.weight, self.sim.cg = 812.0, 174.0
        self.t.add("flight_analysis", self.sim.id)
        self.fa = self.sim.analyses[-1]
        self.fa.hinges = {"elevon_l": dict(HINGE_L), "elevon_r": dict(HINGE_R)}

    def tearDown(self):
        import common
        import flight_analysis

        common.REPLAY = self.replay
        flight_analysis.forget_engines()
        for k in ("CAD_FLOW5", "CAD_AVL"):
            os.environ.pop(k, None)

    def wait(self, test, timeout=30.0):
        end = time.time() + timeout
        while time.time() < end:
            if test():
                return
            time.sleep(0.02)
        self.fail("it never came")

    def test_the_aircraft_turns_each_elevon_about_its_picked_hinge(self):
        ac, pf, info = self.fa.aircraft()
        # the winglets cut along their own span, joined to the wing's tips
        self.assertEqual([w.name for w in ac.wings], ["Wing", "Winglets"])
        self.assertEqual((ac.wings[1].kind, ac.wings[1].joins), ("fin", "Wing"))
        # their cut from above their curl, a kink's pair of cuts one station
        # (the old work-round kept three, 30% of their
        # height apart)
        st = ac.wings[1].stations
        self.assertGreater(len(st), 3)
        self.assertGreater(st[0].leading_edge[2] - ac.wings[0].stations[-1].leading_edge[2], 0.01, "above the curl")
        for a, b in zip(st, st[1:]):
            self.assertGreater(math.dist(a.leading_edge, b.leading_edge), 0.02 * a.chord)
        self.assertEqual(sorted(c.name for c in ac.controls), ["Elevon L", "Elevon R"])
        left = [c for c in ac.controls if c.name == "Elevon L"][0]
        # the picked edge in aircraft axes (x back = part y, y right = -part x)
        a, b = left.hinge
        self.assertAlmostEqual(a[0], 0.10284, places=5)
        self.assertAlmostEqual(abs(a[1]), 0.110, places=5)
        self.assertAlmostEqual(abs(b[1]), 0.410, places=5)
        self.assertLess(abs(a[1]), abs(b[1]), "from the root out")
        self.assertEqual(left.mix["pitch"], 1.0)
        # each on the pilot's side its name says: Elevon L
        # on the part's +X, the aircraft's -y; the elevons on opposite
        # wings roll opposite ways, the right one up for a roll right
        right = [c for c in ac.controls if c.name == "Elevon R"][0]
        self.assertLess(b[1], 0.0, "Elevon L on the pilot's left")
        self.assertGreater(right.hinge[1][1], 0.0, "Elevon R on the pilot's right")
        self.assertEqual((right.mix["roll"], left.mix["roll"]), (-1.0, 1.0))
        self.assertAlmostEqual(ac.mass.mass, 0.812)
        self.assertAlmostEqual((ac.mass.cg[0] - pf.stations[0].leading_edge[0]) * 1000.0, 174.0, places=3)
        self.assertGreater(ac.mass.inertia[0], 0.0, "the materials' inertia, scaled to the weight")
        self.assertEqual(info["left_out"], [])
        self.assertIn("Pod", [b.name for b in ac.bodies])

    def test_a_hinge_along_the_flight_is_refused_in_words(self):
        self.fa.hinges["elevon_l"] = {"from": [260.0, 100.0, 14.0], "to": [260.0, 200.0, 14.0]}
        with self.assertRaises(ValueError) as e:
            self.fa.aircraft()
        self.assertIn("The hinge of Elevon L runs along the flight direction", str(e.exception))

    def test_a_hinge_off_its_surface_is_refused_in_words(self):
        """the elevons picked the other way round (each
        the other's edge) turned about each other's hinges and floated off
        the wing; the run says so instead, as the app cut the surface."""
        self.fa.hinges = {"elevon_l": dict(HINGE_R), "elevon_r": dict(HINGE_L)}
        with self.assertRaises(ValueError) as e:
            self.fa.aircraft()
        self.assertRegex(str(e.exception), r"^The hinge of Elevon L is \d+ mm away from it\. Select the edge or axis "
                                            r"Elevon L rotates about\.$")
        # an axis along the surface, its stretch short and ahead of the
        # edge by a hinge gap, is its hinge
        self.fa.hinges = {"elevon_l": {"from": [240.0, 149.2, 18.9], "to": [280.0, 164.1, 20.5]},
                          "elevon_r": dict(HINGE_R)}
        ac, _, _ = self.fa.aircraft()
        self.assertEqual(sorted(c.name for c in ac.controls), ["Elevon L", "Elevon R"])

    def test_without_flow5_and_avl_it_runs_on_cads_estimate(self):
        import flight_analysis

        os.environ["CAD_FLOW5"] = "/nowhere/flow5"
        os.environ["CAD_AVL"] = "/nowhere/avl"
        flight_analysis.forget_engines()
        detail = [s for s in self.fa.panel()["sections"] if s["title"] == "Detail"][0]["controls"]
        self.assertEqual(detail[1]["text"], "flow5 and AVL are not installed. %s's own estimate is used "
                                            "instead, and its glide figures are rough" % wire.APP)
        self.t.run(self.fa.id)
        self.assertTrue(self.ext.done.wait(120), "the run never ended")
        self.assertIsNone(self.fa.error)
        r = self.fa.reports[0]
        results = r.summary["results"]
        self.assertEqual(results["computed_by"], ["Everything: %s's built-in estimate." % wire.APP])
        self.assertTrue(results["modes"])
        self.assertAlmostEqual(r.summary["weight"], 0.812)
        self.assertEqual(r.summary["stall"]["source"], "assumed")
        run = [s for s in self.fa.report_panel(r)["sections"] if s.get("title") == "The run"][0]
        self.assertIn("Everything: %s's built-in estimate." % wire.APP, [c.get("text") for c in run["controls"]])

    def test_lift_along_the_span_and_where_it_stalls_first(self):
        import flight_analysis

        _, pf, info = self.fa.aircraft()
        ys = [i / 20.0 * 0.45 for i in range(-20, 21) if i]
        # more lift for the chord outboard (a swept wing's), the most at 60%
        cls = [0.4 + 0.2 * math.exp(-((abs(y) / 0.45 - 0.6) / 0.15) ** 2) for y in ys]
        chords = [flight_analysis._at(info["view"]["stations"], y, 3) for y in ys]
        summary = {"view": info["view"],
                   "results": {"span_load": [{"wing": "Wing", "y": ys, "cl": cls, "chord": chords}]}}
        lift = flight_analysis.span_lift(summary)
        first = lift["stalls_first"]
        self.assertAlmostEqual(first["share"], 0.6, places=6)
        self.assertLess(first["at"][0], 0.0, "the right wing: the part's -X")
        # Over the wing, from its quarter-chord line
        # (the part's +Y is back along the flight, its -X the right wing)
        st = info["view"]["stations"]

        def quarter(x_part):
            y = abs(x_part) / 1000.0
            return (flight_analysis._at(st, y, 0) + 0.25 * flight_analysis._at(st, y, 3)) * 1000.0

        for p in lift["base"]:
            self.assertAlmostEqual(p[1], quarter(p[0]), places=2)
        self.assertEqual(len(lift["base"]), 3, "the tips and the root: a straight, swept wing")
        self.assertGreater(lift["base"][0][1], lift["base"][1][1], "swept: the tips behind the root")
        root_chord = st[0][3] * 1000.0
        for p in lift["curve"]:
            ahead = quarter(p[0]) - p[1]
            self.assertGreaterEqual(ahead, -0.01, "rising forward from the line")
            self.assertLessEqual(ahead, flight_analysis.SPAN_HEIGHT * root_chord + 0.01)
        self.assertEqual(len(lift["curve"]), len(ys) + 2, "from tip to tip, its ends on the base line")
        self.assertAlmostEqual(lift["curve"][0][1], quarter(lift["curve"][0][0]), places=2)

    def test_the_elevons_at_trim_turn_their_trailing_edges_up_or_down(self):
        import aircraft
        import flight_analysis

        span = aircraft.span_direction("+y")  # the right wing: the part's -X
        for hinge in (HINGE_L, HINGE_R):
            a, b = flight_analysis.trim_turn(hinge, span)
            # a point behind the hinge (the trailing edge: the part's +Y)
            mid = [(a[i] + b[i]) / 2 for i in range(3)]
            te = [mid[0], mid[1] + 60.0, mid[2]]
            down = flight_analysis.rotate(te, a, b, 5.0)
            up = flight_analysis.rotate(te, a, b, -5.0)
            self.assertLess(down[2], te[2] - 4.0, "trailing edge down: positive")
            self.assertGreater(up[2], te[2] + 4.0)

    def test_the_recording_is_of_this_aircraft(self):
        """The recorded engines flew the wing the extension cuts from the
        part now: the same stations, the elevons on the same span."""
        path = os.path.join(RECORDING, "aircraft.json")
        if not os.path.isfile(path):
            self.skipTest("no recorded Flight Analysis")
        from flight.model import Aircraft

        with open(path) as f:
            rec = Aircraft.from_json(json.load(f))
        ac, _, _ = self.fa.aircraft()
        got = ac.wing("Wing").stations
        want = rec.wing("Wing").stations
        self.assertEqual(len(got), len(want))
        for g, w in zip(got, want):
            self.assertLess(math.dist(g.leading_edge, w.leading_edge), 1e-4)
            self.assertAlmostEqual(g.chord, w.chord, places=4)
        self.assertEqual(sorted(c.name for c in rec.controls), sorted(c.name for c in ac.controls))
        for c in rec.controls:
            mine = [x for x in ac.controls if x.name == c.name][0]
            self.assertAlmostEqual(abs(c.span[0]), abs(mine.span[0]), places=4)
            self.assertAlmostEqual(abs(c.span[1]), abs(mine.span[1]), places=4)


class NoSpanLift(unittest.TestCase):
    """a report without the lift along the span says why,
    not "run the analysis again" when that would give the same."""

    def test_it_says_why(self):
        from flight_analysis import no_span_lift

        trim = {"alpha": 5.0, "speed": 10.0, "CL": 0.5, "CD": 0.02, "pitch": 0.0}
        point = {"alpha": 5.0, "CL": 0.5, "CD": 0.02, "Cm": 0.0}
        cases = [
            ({"polar": []}, "^No angle of the polar could be solved, so there is no trim"),
            ({"polar": [point]}, "^Only one angle of the polar was solved"),
            ({"polar": [point, point]}, "^The aircraft could not be trimmed"),
            ({"polar": [point, point], "cruise": trim, "warnings": ["Stability could not be computed: no"]},
             "^The stability could not be calculated"),
            ({"polar": [point, point], "cruise": trim}, "Run the analysis again\\.$"),
        ]
        for results, words in cases:
            self.assertRegex(no_span_lift({"results": results}), words)
        self.assertRegex(no_span_lift({}), "^No angle")


if __name__ == "__main__":
    unittest.main()
