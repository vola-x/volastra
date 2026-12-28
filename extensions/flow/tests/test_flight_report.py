"""A Flight Analysis's report as the right pane shows it: the
built-in lattice's results for the showcase wing, laid out in plain
words; and a part saved with a Flight Analysis opens with its report in
the tree, its headline the static margin in its verdict's colour.
"""

from __future__ import annotations

import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
for p in (ROOT, HERE):
    if p not in sys.path:
        sys.path.insert(0, p)

import flight_helpers  # noqa: E402,F401  (the import path)
import flight_report  # noqa: E402
from flight_helpers import showcase_aircraft  # noqa: E402
from flight.analysis import Request, analyse  # noqa: E402
from flight.lattice import Lattice  # noqa: E402
from flight.planform import reference  # noqa: E402


def lattice_results():
    ac = showcase_aircraft()
    ac.reference = reference(ac)
    with tempfile.TemporaryDirectory() as tmp:
        return analyse(Lattice(), ac, Request(), tmp).to_json()


class FlightReportTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.results = lattice_results()

    def test_the_report_reads_in_plain_words(self):
        sections = flight_report.sections(self.results, "All-round")
        # the static margin on its band first, then the cards
        margin, cards = sections[0]["controls"][0], sections[0]["controls"][1]["cards"]
        self.assertEqual(margin["type"], "scale")
        self.assertEqual(margin["label"], "Static margin %d%%" % round(100 * self.results["static_margin"]))
        self.assertEqual((margin["tone"], margin["value"]), ("good", self.results["static_margin"]))
        self.assertEqual([z["tone"] for z in margin["zones"]], ["error", "warning", "good", "warning"])
        self.assertIn("aiming All-round", margin["verdict"])
        self.assertEqual([c["label"] for c in cards], ["Trims at", "Best glide", "Slowest sink"])
        self.assertTrue(cards[1]["value"].startswith("1 : "))
        speeds = [s for s in sections if s.get("title") == "Speed Range"][0]["controls"][0]
        self.assertEqual(speeds["type"], "scale")
        self.assertEqual([m["label"].split(" ")[0] for m in speeds["marks"]][0], "Stall")
        self.assertEqual(speeds["marks"], sorted(speeds["marks"], key=lambda m: m["at"]))
        # One bar from 0, the stall red, from it to best
        # glide green, each tick in its colour, the ends written
        self.assertEqual((speeds["min"], speeds["unit"]), (0.0, "m/s"))
        self.assertGreaterEqual(speeds["max"], 25.0)
        stall = speeds["marks"][0]["at"]
        glide = self.results["best_glide"]["speed"]
        self.assertEqual(speeds["zones"], [{"from": 0.0, "to": stall, "tone": "error"},
                                           {"from": stall, "to": glide, "tone": "good"}])
        tones = {m["label"].rsplit(" ", 1)[0]: m.get("tone") for m in speeds["marks"]}
        self.assertEqual(tones, {"Stall": "error", "Slowest sink": "info", "Trim": None, "Best glide": "good"})
        titles = [s.get("title") for s in sections]
        # titled as the plots that show them
        self.assertEqual(sections[0]["title"], "Balance")
        for t in ("Speed Range", "Lift and pitch against angle", "Drag polar", "Sink against speed",
                  "Elevons to trim against speed", "Stability", "Flight Modes"):
            self.assertIn(t, titles)
        charts = [c for s in sections for c in s["controls"] if c["type"] == "chart"]
        self.assertEqual(len(charts), 4)
        lift = [c for c in charts if c["id"] == "lift-pitch"][0]
        self.assertTrue(lift["marks"] and lift["marks"][0]["label"].startswith("trim "))
        polar = [c for c in charts if c["id"] == "polar"][0]
        self.assertEqual(polar["series"][1]["points"][0], [0.0, 0.0], "the best glide's tangent")
        modes = [s for s in sections if s.get("title") == "Flight Modes"][0]["controls"][0]
        self.assertEqual(modes["type"], "verdicts")
        rows = modes["rows"]
        self.assertEqual([m["label"].replace(" (rough)", "") for m in rows],
                         ["Short period", "Phugoid", "Roll", "Spiral", "Dutch roll"])
        rough = self.results.get("rough_modes") or {}
        for m in rows:
            self.assertEqual(m["label"].endswith(" (rough)"), m["label"].replace(" (rough)", "").lower() in rough)
            self.assertNotIn("verdict", m, "a dot in its tone, no word")
            self.assertIn(m["tone"], ("good", "warning", "error"))
        stability = [s for s in sections if s.get("title") == "Stability"][0]["controls"][0]
        self.assertEqual(stability["type"], "verdicts")
        self.assertEqual([r["label"] for r in stability["rows"]], ["Pitch", "Weathercock", "Roll from sideslip"])
        for r in stability["rows"]:
            self.assertIn(r["verdict"], ("Stable", "Weak", "Unstable"))
        self.assertEqual(stability["rows"][0]["verdict"], "Stable")
        # never the engine's words
        text = repr(sections)
        for word in ("eigen", "Cm_a", "Cn_b", "Cl_b", "VLM", "lattice"):
            self.assertNotIn(word, text)

    def test_verdicts_follow_the_bands_and_the_modes(self):
        self.assertEqual(flight_report.margin_verdict(-0.02)["tone"], "error")
        self.assertEqual(flight_report.margin_verdict(0.03)["tone"], "warning")
        self.assertEqual(flight_report.margin_verdict(0.10)["tone"], "good")
        self.assertEqual(flight_report.margin_verdict(0.20)["tone"], "warning")
        swoop = flight_report.mode_words({"name": "phugoid", "real": -0.075, "imag": 1.16})
        self.assertEqual(swoop["tone"], "good")
        self.assertIn("a slow swoop every 5.4 s", swoop["text"])
        self.assertIn("dies away in about 40 s", swoop["text"])
        spiral = flight_report.mode_words({"name": "spiral", "real": 0.05, "imag": 0.0})
        self.assertEqual(spiral["tone"], "warning")
        self.assertIn("easy to correct", spiral["text"])

    def test_a_neutral_mode_reads_in_words(self):
        """a root of exactly zero neither dies away nor
        grows; its time is infinite, which the words must not try to
        print (the report failed on a neutral spiral)."""
        spiral = flight_report.mode_words({"name": "spiral", "real": 0.0, "imag": 0.0})
        self.assertEqual(spiral, {"tone": "warning",
                                  "text": "stays at the same bank angle"})
        for name in ("phugoid", "dutch roll", "roll", "short period"):
            self.assertEqual(flight_report.mode_words({"name": name, "real": 0.0, "imag": 1.0})["text"],
                             "does not die away", name)
        out = flight_report.sections({"modes": [{"name": "spiral", "real": 0.0, "imag": 0.0}]})
        row = out[-1]["controls"][0]["rows"][0]
        self.assertEqual((row["label"], row["tone"]), ("Spiral", "warning"))
        self.assertTrue(row["text"].startswith("stays at the same bank"))
        self.assertEqual(flight_report.headline({"static_margin": 0.03}),
                         {"text": "margin 3%", "tone": "warning"})


class RoughModesTests(unittest.TestCase):
    """The results: the modes an engine computes only
    roughly say so, with why once per reason; who computed what goes in
    the run's details."""

    def test_rough_modes_and_who_computed_what(self):
        results = {"modes": [{"name": "short period", "real": -6.6, "imag": 13.1},
                             {"name": "dutch roll", "real": 0.05, "imag": 1.2},
                             {"name": "spiral", "real": -0.002, "imag": 0.0}],
                   "rough_modes": {"dutch roll": "its yaw from roll rate is missing",
                                   "spiral": "its yaw from roll rate is missing"},
                   "computed_by": ["The polars, trim, control power and glide: flow5 7.54.",
                                   "Stability and the flight modes: AVL 3.40."]}
        out = flight_report.sections(results, run=flight_report.run_section(
            [{"label": "Detail", "value": "Quick"}], results))
        modes = [sec for sec in out if sec.get("title") == "Flight Modes"][0]["controls"]
        labels = [r["label"] for r in modes[0]["rows"]]
        self.assertEqual(labels, ["Short period", "Dutch roll (rough)", "Spiral (rough)"])
        self.assertEqual(modes[1]["text"], "Dutch roll and Spiral are rough: its yaw from roll rate is missing")
        run = out[-1]
        self.assertEqual(run["title"], "The run", "who computed what is in the run's details")
        self.assertEqual(run["controls"][0]["rows"][0]["value"], "Quick")
        self.assertEqual([c["text"] for c in run["controls"][1:]], results["computed_by"])


class TunnelReportTests(unittest.TestCase):
    """the Wind Tunnel's sweep as the same report, its
    curves charted, its stall shaded on the sink, the lift still rising
    at the last angle saying "below"."""

    def test_the_recorded_sweep_reads_as_a_flight_report(self):
        import os

        from flight import sweep_store
        from flight.model import MassProperties
        from flight.tunnel import analyse_sweep

        folder = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "recordings",
                              "flying-wing-sweep", "results")
        if not os.path.isdir(folder):
            self.skipTest("the sweep's recording is not there")
        tf = analyse_sweep(sweep_store.load(folder), MassProperties(0.812, (0.004, 0.0, 0.004))).to_json()
        sections = flight_report.sections(tf["flight"], None, tunnel=tf)
        charts = {c["id"]: c for s in sections for c in s["controls"] if c["type"] == "chart"}
        self.assertEqual(len(charts["lift-pitch"]["series"][0]["points"]), len(tf["curves"]["lift"]))
        shade = charts["sink"]["shade"][0]
        self.assertEqual(shade["tone"], "error")
        self.assertAlmostEqual(shade["to"], tf["stall"]["speed"], places=6)
        self.assertIn("stalls below", shade["label"])
        cards = sections[0]["controls"][1]["cards"]
        self.assertIn("stalls below", cards[-1]["detail"])
        # no elevons' power: it trims with them level near no lift, at
        # 50 m/s, no speed to fly at
        self.assertEqual(cards[0]["label"], "Trims at")
        self.assertEqual(cards[0]["value"], "too fast")
        self.assertIn("needs up elevon", cards[0]["detail"])
        speeds = [s for s in sections if s.get("title") == "Speed Range"][0]["controls"][0]
        self.assertNotIn("Trim", [m["label"].split(" ")[0] for m in speeds["marks"]])
        # The tunnel's bar coloured along its length too
        self.assertEqual([z["tone"] for z in speeds["zones"]], ["error", "good"])
        self.assertAlmostEqual(speeds["zones"][1]["to"], tf["flight"]["best_glide"]["speed"])


class SavedFlightAnalysisTests(unittest.TestCase):
    """In the extension's own process: a tab whose part was saved with a
    Flight Analysis and its report."""

    def test_its_report_shows_in_the_tree_and_the_pane(self):
        import tab as tabmod

        class Ext:
            peer = None

        results = lattice_results()
        saved = {"version": 2, "simulations": [{
            "id": "s1", "kind": "flight", "name": "Flight Simulation 001",
            "settings": {"nose": "front"},
            "analyses": [{"id": "a1", "kind": "flight_analysis", "name": "Flight Analysis",
                          "settings": {"travel": 12.0, "detail": "careful"},
                          "reports": [{"id": "r1", "when": "2026-10-16 09:55", "folder": "",
                                       "summary": {"results": results}}]}]}],
            "selected": "r1"}
        part = {"label": "Wing", "revision": 1, "bodies": [
            {"id": "Loft", "name": "Wing", "kind": "solid", "visible": True},
            {"id": "E", "name": "Elevon L", "kind": "solid", "visible": True}]}
        t = tabmod.FlowTab(Ext(), 1, part, saved)
        t.layer = lambda *a, **k: None
        view = t.view()
        analysis = view["tree"]["nodes"][0]["children"][0]
        self.assertEqual(analysis["label"], "Flight Analysis")
        self.assertEqual(analysis["summary"], "Careful")
        self.assertTrue(analysis["run"]["disabled"], "its hinge is not picked")
        self.assertEqual(analysis["run"]["tip"], "Select the hinge of Elevon L first")
        report = analysis["children"][0]
        self.assertEqual(report["headline"]["tone"], "good")
        self.assertTrue(report["headline"]["text"].startswith("margin "))
        self.assertEqual(view["pane"]["subtitle"], "Flight Simulation 001 · Flight Analysis · Careful")
        self.assertNotEqual((view.get("banner") or {}).get("tone"), "info",
                            "a flight report has no flow to miss")
        t.selected = "a1"
        view = t.view()
        self.assertEqual(view["settings"]["title"], "Flight Analysis")
        travel = [c for s in view["settings"]["sections"] for c in s["controls"]
                  if c.get("id") == "travel"][0]
        self.assertEqual(travel["value"], 12.0)
        hinge = [c for s in view["settings"]["sections"] for c in s["controls"]
                 if c["type"] == "axis"][0]
        self.assertEqual((hinge["id"], hinge["label"]), ("hinge:E", "Elevon L"))
        self.assertEqual(t.state()["simulations"][0]["analyses"][0]["kind"], "flight_analysis")


if __name__ == "__main__":
    unittest.main()
