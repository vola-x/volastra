"""Seeing how it flies, from a Flight Analysis's report,
as its plots (one at a time),
over the wire as the app speaks it (``main.py`` as a process, the host
``test_flight_ui.ShowcaseHost``, the engines replayed from
``recordings/flying-wing-analysis``).

Checks: the report's plots under it in the tree, its row showing the
first; every mode's row has Play, which selects the Flight Modes plot with
that mode flying on the part (a ``motion`` layer listed and sent, made
from the report's own results, weight and CG), a fast one opening at ¼×,
the mode chosen in its tool pane too; the Disturb plot's tool pane holds
What, Strength, Lasting, Compare with and Fly Again, the report's
Disturb section the table and the traces bound to the playhead, each
change flying it again, a second simulation flown beside it; the Speed
Range plot shows the scrubber, whose layer is there whenever the report
shows so the report's speed bar is bound to it, the bar's drag selecting
the plot, its Also show switches leaving out the CG and the elevons, its
key naming what it draws; one motion at a time, the report's other layers
away; the bar holding actions only; and the tracks are the report's: its
cruise, its modes.
"""

from __future__ import annotations

import json
import os
import shutil
import tempfile
import unittest

import helpers  # noqa: F401

import test_flight_analysis_ui as fa
import test_flight_ui as ui
from test_main import is_view, node

RECORDING = fa.RECORDING


def motions(view):
    return [(l["id"], l.get("visible")) for l in view.get("layers") or []
            if l["id"] in ("motion", "motion.1", "speeds")]


def section(view, title):
    found = [s for s in (view.get("pane") or {}).get("sections", []) if s.get("title") == title]
    return found[0] if found else None


class ThinnedTests(unittest.TestCase):
    def test_a_trace_thinned_keeps_its_extremes(self):
        """thinned evenly, a sharp peak between the
        kept samples was lost (the roll's 23° drew as 22.7°)."""
        import flight_motion

        xs = [i / 30.0 for i in range(631)]
        ys = [0.0] * 631
        ys[61], ys[45] = -23.048, 15.608
        pts = flight_motion.thinned(xs, ys)
        self.assertLessEqual(len(pts), flight_motion.TRACE_POINTS + 2)
        self.assertEqual(min(p[1] for p in pts), -23.048)
        self.assertEqual(max(p[1] for p in pts), 15.608)
        self.assertEqual(pts, sorted(pts), "in time")


@unittest.skipUnless(os.path.isfile(os.path.join(RECORDING, "meta.json")), "no recorded Flight Analysis")
class SeeingHowItFliesTests(unittest.TestCase):
    def setUp(self):
        self.data = tempfile.mkdtemp(prefix="flow motion ")
        self.host = ui.ShowcaseHost(self.data)

    def tearDown(self):
        self.host.close()
        shutil.rmtree(self.data, ignore_errors=True)

    def call(self, method, **params):
        params["session"] = 1
        r = self.host.call(method, params)
        self.assertEqual(r["type"], "response", r)
        return r["result"]

    def sent(self, lid):
        """The last motion layer sent with this id."""
        for e in reversed(self.host.events):
            if e[0].get("event") == "mode.layer" and e[0]["params"]["layer"]["id"] == lid:
                return e[0]["params"]["layer"]
        return None

    def report(self, sims=1):
        """A Flight simulation (or two) of the showcase, each with its
        Flight Analysis run (replayed); the first's report selected."""
        self.call("mode.open", mode="flow", part=ui.PART, saved=None)
        reports = []
        for _ in range(sims):
            v = self.call("mode.new", kind="flight")
            sim = v["selected"]
            v = self.call("mode.add", kind="flight_analysis", node=sim)
            a = v["selected"]
            self.call("mode.input", node=a, id="hinge:elevon_l", value=fa.HINGE_L)
            v = self.call("mode.input", node=a, id="hinge:elevon_r", value=fa.HINGE_R)
            # Run is greyed while the part is weighed
            can_run = lambda v, a=a: any(  # noqa: E731
                n["id"] == a and not n["run"].get("disabled") for s in v["tree"]["nodes"] for n in s["children"])
            if not can_run(v):
                self.host.pump(lambda e: is_view(e) and can_run(e[0]["params"]["view"]), 60)
            self.call("mode.run", node=a)
            self.host.events = []
            e = self.host.pump(lambda e, a=a: is_view(e) and any(
                n["id"] == a and n["children"] for s in e[0]["params"]["view"]["tree"]["nodes"]
                for n in s["children"]), 60)
            v = e[0]["params"]["view"]
            reports.append([n for s in v["tree"]["nodes"] for n in s["children"] if n["id"] == a][0]["children"][0]["id"])
        return reports[0], self.call("mode.select", node=reports[0])

    def plot(self, rid, key):
        return "%s/%s" % (rid, key)

    def test_play_beside_each_mode(self):
        rid, v = self.report()
        report = node(v, id=rid)
        self.assertEqual([c["label"] for c in report["children"]],
                         ["Balance", "Lift Along the Span", "Trim", "Speed Range", "Disturb", "Flight Modes",
                          "Wing Geometry"])
        self.assertEqual({c["kind"] for c in report["children"]}, {"plot"})
        rows = section(v, "Flight Modes")["controls"][0]["rows"]
        self.assertEqual({r["button"]["action"] for r in rows}, {"play_mode"})
        self.assertTrue(all(r["button"]["icon"] == "play" and not r["button"].get("disabled") for r in rows))
        # its row shows its first plot, Balance; the speeds there for the
        # report's bar, not shown
        self.assertEqual(v["settings"]["node"], self.plot(rid, "balance"))
        self.assertEqual(motions(v), [("speeds", False)])
        self.assertTrue(any(l["id"] == "report_balance" for l in v["layers"]))
        self.assertFalse(any(l["id"] == "span_lift" for l in v["layers"]), "one plot at a time")
        # Play beside a mode: the Flight Modes plot, that mode; a fast mode
        # opens at a quarter of real time
        v = self.call("mode.action", node=rid, action="play_mode", args={"mode": "short period"})
        self.assertEqual(v["selected"], self.plot(rid, "flight_modes"))
        self.assertEqual(motions(v), [("motion", True), ("speeds", False)])
        meta = self.sent("motion")["motion"]
        self.assertEqual(meta["title"], "Short period")
        self.assertEqual(meta["playback"]["rate"], 0.25)
        self.assertEqual(meta["playback"]["rates"], [0.25, 0.5, 1.0])
        # made from the report's results: its cruise, its words
        with open(os.path.join(RECORDING, "results", "flight.json")) as f:
            results = json.load(f)
        trim = results["stability_trim"] or results["cruise"]
        self.assertAlmostEqual(meta["frame"]["speed"], trim["speed"], places=2)
        modes = section(v, "Flight Modes")
        self.assertEqual((modes["plot"], modes["shown"]), (self.plot(rid, "flight_modes"), True))
        rows = modes["controls"][0]["rows"]
        playing = [r for r in rows if r["label"].startswith("Short period")][0]["button"]
        self.assertEqual((playing["action"], playing["active"]), ("play_mode", True))
        self.assertIn(meta["caption"]["lines"][0], [r["text"] for r in rows], "the report's words")
        # its tool pane: the modes, each with Play, the one playing lit; its
        # playback bound to the motion; nothing to warn of
        pane = v["settings"]
        controls = [c for sec in pane["sections"] for c in sec["controls"]]
        listed = [c for c in controls if c["type"] == "list"][0]["rows"]
        self.assertEqual([r["label"] for r in listed], [r["label"] for r in rows])
        chosen = [r for r in listed if r["selected"]]
        self.assertEqual([r["label"] for r in chosen], ["Short period"])
        self.assertEqual((chosen[0]["button"]["args"], chosen[0]["button"]["active"]),
                         ({"mode": "short period"}, True))
        self.assertIn({"type": "playback", "layer": "motion"}, controls)
        self.assertFalse(any(c.get("title") for c in controls if c["type"] == "note"))
        self.assertNotIn("refusal", v)
        # while it plays, the report's other layers stay away
        self.assertFalse(any(l["id"] in ("span_lift", "elevons_trim", "report_balance") for l in v["layers"]))
        self.assertNotIn("elevon_l", v["bodies"])
        # a slow one at 1×, the host's rates; chosen in the tool pane too
        v = self.call("mode.action", node=rid, action="play_mode", args={"mode": "phugoid"})
        meta = self.sent("motion")["motion"]
        self.assertEqual(meta["title"], "Phugoid")
        self.assertNotIn("rate", meta["playback"])
        v = self.call("mode.input", node=self.plot(rid, "flight_modes"), id="flight_mode", value="roll")
        self.assertEqual(self.sent("motion")["motion"]["title"], "Roll")
        # the bar closed: the plot goes, the report's row (its first plot)
        v = self.call("mode.input", node=self.plot(rid, "flight_modes"), id="motion", value={"closed": True})
        self.assertEqual((v["selected"], motions(v)), (rid, [("speeds", False)]))
        self.assertTrue(any(l["id"] == "report_balance" for l in v["layers"]))
        # another plot, or no report selected: the motion goes
        self.call("mode.action", node=rid, action="play_mode", args={"mode": "dutch roll"})
        v = self.call("mode.select", node=self.plot(rid, "span"))
        self.assertEqual(motions(v), [("speeds", False)])
        self.assertTrue(any(l["id"] == "span_lift" for l in v["layers"]))
        v = self.call("mode.select", node=node(v, label="Flight Simulation 001")["id"])
        self.assertEqual(motions(v), [])
        # the bar: actions only
        for tab in v["bar"]["tabs"]:
            self.assertEqual([i.get("action") for i in tab.get("items") or []], ["run", "stop"][:len(tab.get("items") or [])])

    def test_disturb_it_beside_another_simulation(self):
        rid, v = self.report(sims=2)
        self.assertNotIn("disturb", [i.get("action") for i in v["bar"]["tabs"][1]["items"]])
        idle = section(v, "Disturb")
        self.assertEqual(idle["plot"], self.plot(rid, "disturb"))
        self.assertIn("Select Disturb", idle["controls"][0]["text"])
        # the palette's Disturb It: the plot selected, flown
        v = self.call("mode.action", node=rid, action="disturb")
        self.assertEqual(v["selected"], self.plot(rid, "disturb"))
        pane = v["settings"]
        controls = [c for sec in pane["sections"] for c in sec["controls"]]
        ids = [c.get("id") for c in controls]
        for i in ("disturb_what", "disturb_strength", "disturb_lasting", "disturb_compare"):
            self.assertIn(i, ids)
        what = [c for c in controls if c.get("id") == "disturb_what"][0]
        self.assertEqual([o["label"] for o in what["options"]], ["Side gust", "Updraft", "Headwind", "Stick"])
        self.assertEqual([c.get("action") for c in pane["foot"]], ["fly"])
        self.assertIn({"type": "playback", "layer": "motion"}, controls)
        top = section(v, "Disturb")
        self.assertTrue(top["shown"])
        table = [c for c in top["controls"] if c["type"] == "table"][0]
        self.assertEqual(table["columns"], ["", "001"])
        self.assertEqual([r[0] for r in table["rows"]],
                         ["Rolls first", "Rolls at most", "Wings level again after", "Off course after 20 s"])
        charts = [c for c in top["controls"] if c["type"] == "chart"]
        # The table's roll is the trace's, both ways,
        # and the chart's axis holds all of it (the host's own range leaves
        # out the first tenth of the time, where the gust hits)
        from common import fmt

        bank = [p[1] for p in charts[0]["series"][0]["points"]]
        lo, hi = min(bank), max(bank)
        first = next(b for b in bank if abs(b) >= 1.0)
        self.assertGreater(first, 0.0, "a gust from the left first rolls it right, away from the gust")
        self.assertEqual(table["rows"][0][1], "%s° right" % fmt(hi, 2))
        self.assertEqual(table["rows"][1][1], "%s° left" % fmt(abs(lo), 2))
        self.assertLessEqual(charts[0]["y_range"][0], lo)
        self.assertGreaterEqual(charts[0]["y_range"][1], hi)
        off = [p[1] for p in charts[1]["series"][0]["points"]]
        self.assertTrue(charts[1]["y_range"][0] <= min(off) and charts[1]["y_range"][1] >= max(off))
        self.assertEqual([c["title"] for c in charts], ["Roll", "Off course"])
        self.assertTrue(all(c["playhead"] == "motion" for c in charts))
        self.assertEqual(motions(v), [("motion", True), ("speeds", False)])
        self.assertEqual(self.sent("motion")["motion"]["camera"], "behind")
        # compared with the second simulation: flown beside it, dashed
        plot = self.plot(rid, "disturb")
        other = node(v, label="Flight Simulation 002")["id"]
        compare = [c for c in controls if c.get("id") == "disturb_compare"][0]
        self.assertEqual([o["label"] for o in compare["options"]], ["Nothing", "Flight Simulation 002"])
        v = self.call("mode.input", node=plot, id="disturb_compare", value=other)
        self.assertEqual(motions(v), [("motion", True), ("motion.1", True), ("speeds", False)])
        self.assertEqual(self.sent("motion.1")["motion"]["lane"]["index"], 1)
        top = section(v, "Disturb")
        table = [c for c in top["controls"] if c["type"] == "table"][0]
        self.assertEqual(table["columns"], ["", "001", "002"])
        roll = [c for c in top["controls"] if c["type"] == "chart"][0]
        self.assertEqual([s["dash"] for s in roll["series"]], [False, True])
        # an updraft does not roll it
        v = self.call("mode.input", node=plot, id="disturb_what", value="updraft")
        table = [c for c in section(v, "Disturb")["controls"] if c["type"] == "table"][0]
        self.assertEqual(table["rows"][0], ["Rolls at most", "no", "no"])
        flat = [c for c in section(v, "Disturb")["controls"] if c["type"] == "chart"][0]
        self.assertEqual([round(v, 6) for v in flat["y_range"]], [-0.58, 0.58], "no roll: an axis about level")
        self.assertEqual(self.sent("motion")["motion"]["title"], "Updraft")
        # the stick: its axis too, its strength in degrees
        v = self.call("mode.input", node=plot, id="disturb_what", value="stick")
        controls = [c for sec in v["settings"]["sections"] for c in sec["controls"]]
        self.assertIn("disturb_axis", [c.get("id") for c in controls])
        self.assertEqual([c for c in controls if c.get("id") == "disturb_strength"][0]["unit"], "°")
        self.assertEqual(self.refused(plot, "disturb_strength", 40.0), "At most 15°")
        # kept with the report: another plot and back, as it was
        v = self.call("mode.select", node=self.plot(rid, "balance"))
        self.assertEqual(motions(v), [("speeds", False)])
        self.assertTrue(any(l["id"] == "report_balance" for l in v["layers"]))
        v = self.call("mode.select", node=plot)
        self.assertEqual(self.sent("motion")["motion"]["title"], "Stick")
        saved = [r for sim in v["state"]["simulations"] for a in sim["analyses"] for r in a["reports"]
                 if r["id"] == rid][0]["plots"]["disturb"]
        self.assertEqual((saved["what"], saved["compare"]), ("stick", other))

    def refused(self, node, id, value):
        r = self.host.call("mode.input", {"session": 1, "node": node, "id": id, "value": value})
        self.assertEqual(r["type"], "error")
        return r["error"]["message"]

    def test_the_speed_scrubber_and_the_reports_bar_are_one(self):
        rid, v = self.report()
        speeds = section(v, "Speed Range")
        self.assertEqual(speeds["plot"], self.plot(rid, "speed_range"))
        self.assertEqual(speeds["controls"][0]["playhead"], "speeds")
        meta = self.sent("speeds")["motion"]
        self.assertEqual(meta["axis"]["quantity"], "speed")
        self.assertFalse(meta["playback"]["play"])
        with open(os.path.join(RECORDING, "results", "flight.json")) as f:
            cruise = json.load(f)["cruise"]["speed"]
        self.assertAlmostEqual(meta["playback"]["start"], cruise, places=1)
        self.assertEqual([m["label"].split(" ")[0] for m in meta["marks"]][0], "Stall")
        # Speed Range selected: shown, keyed; its tool pane binds its
        # playback and holds Also show
        plot = self.plot(rid, "speed_range")
        v = self.call("mode.select", node=plot)
        self.assertEqual(motions(v), [("speeds", True)])
        layer = [l for l in v["layers"] if l["id"] == "speeds"][0]
        self.assertEqual(layer["hide"], [])
        self.assertEqual([k["label"] for k in layer["key"]],
                         ["CG", "Neutral point", "Elevons", "Lift", "Weight", "Drag"])
        self.assertTrue(section(v, "Speed Range")["shown"])
        pane = v["settings"]
        controls = [c for sec in pane["sections"] for c in sec["controls"]]
        self.assertIn({"type": "playback", "layer": "speeds"}, controls)
        also = [sec for sec in pane["sections"] if sec.get("title") == "Also show"][0]
        self.assertEqual([(c["id"], c["value"]) for c in also["controls"] if c["type"] == "switch"],
                         [("markers", True), ("surfaces", True)])
        self.assertFalse(any(l["id"] == "span_lift" for l in v["layers"]), "the part moves")
        # Also show off: left out of the view, out of the key, the
        # motion not sent again (its playhead stays)
        before = len([e for e in self.host.events if e[0].get("event") == "mode.layer"])
        v = self.call("mode.input", node=plot, id="markers", value=False)
        v = self.call("mode.input", node=plot, id="surfaces", value=False)
        layer = [l for l in v["layers"] if l["id"] == "speeds"][0]
        self.assertEqual(layer["hide"], ["markers", "surfaces"])
        self.assertEqual([k["label"] for k in layer["key"]], ["Lift", "Weight", "Drag"])
        after = len([e for e in self.host.events if e[0].get("event") == "mode.layer"
                     and e[0]["params"]["layer"]["id"] == "speeds"])
        self.assertLessEqual(after, before)
        # a mode played: the speeds hide
        v = self.call("mode.action", node=rid, action="play_mode", args={"mode": "phugoid"})
        self.assertEqual(motions(v), [("motion", True), ("speeds", False)])
        # the palette's Show Speed Range; the bar closed: the report again
        v = self.call("mode.action", node=rid, action="speeds")
        self.assertEqual((v["selected"], motions(v)), (plot, [("speeds", True)]))
        v = self.call("mode.input", node=plot, id="speeds", value={"closed": True})
        self.assertEqual((v["selected"], motions(v)), (rid, [("speeds", False)]))
        # the report's bar dragged and let go: Speed Range shows
        v = self.call("mode.input", node=rid, id="speeds", value={"at": 11.0, "done": True})
        self.assertEqual((v["selected"], motions(v)), (plot, [("speeds", True)]))


if __name__ == "__main__":
    unittest.main()
