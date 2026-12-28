"""A Wind Tunnel report's Flow plot's tool pane (the streamlines' settings now: a
report's display, not its run's). ``WindTunnel.plot_panel`` with a stub
simulation and tab: Pressure, Streamlines, Slice and Tunnel each headed
by its switch, the streamlines' settings beneath theirs while on, Reset
Seeds at the foot; what it says when the report cannot place lines; the
analysis's own settings without them; the settings kept per report, a
report starting as the analysis's last; saved values (a part saved before
plots) loading as they were.

The plots over the wire, their handles and their layers are in
``test_main`` and ``test_flight_ui``.
"""

from __future__ import annotations

import json
import types
import unittest

import helpers  # noqa: F401

import plots
import tunnel
from common import CP_RANGE, LINE_COUNTS
from report import Report


class StubTab:
    def __init__(self):
        self.part = {"bbox": [[-5, -5, -5], [5, 5, 5]]}
        self.selected = None
        self.shape = None

    def find(self, node):
        return None, None, None

    def shape_for(self, bodies):
        return self.shape


class StubSim:
    def __init__(self):
        self.tab = StubTab()
        self.computed = {}
        self.computing = False
        self.name = "General Simulation 001"

    def chosen_bodies(self):
        return ["Pad"]

    def fluid(self):
        return "air"

    def direction(self):
        return "y"


def report(flow=True, shape=None, rid="r1"):
    r = Report(rid, "2026-10-17 09:00", "", {"shape": shape} if shape else {})
    r.keep(types.SimpleNamespace(flow=object() if flow else None, setup={}, streamlines=[], slices=[]))
    return r


def ids(panel):
    out = []
    for sec in list(panel.get("sections") or []) + list(panel.get("advanced") or []):
        if sec.get("switch"):
            out.append(sec["switch"]["id"])
        out += [c.get("id") or c.get("action") or c["type"] for c in sec.get("controls") or []]
    return out + [c.get("id") or c.get("action") or c["type"] for c in panel.get("foot") or []]


def section(panel, switch):
    return next(s for s in panel["sections"] if (s.get("switch") or {}).get("id") == switch)


class FlowPlotTests(unittest.TestCase):
    def test_each_layer_is_headed_by_its_switch_its_settings_beneath(self):
        t = tunnel.WindTunnel(StubSim())
        r = report()
        p = t.plot_panel(r, "flow")
        self.assertEqual((p["node"], p["title"], p["icon"]), ("r1/flow", "Flow", "flow-plot"))
        self.assertEqual(p["subtitle"], "%s · Wind Tunnel" % r.label())
        self.assertNotIn("advanced", p, "one level: no Simple | Advanced")
        # as a report starts: the pressure, its range; no streamlines yet
        self.assertEqual(ids(p), ["pressure", "range", "streamlines", "slice", "tunnel"])
        rng = section(p, "pressure")["controls"][0]
        self.assertEqual((rng["from"]["id"], rng["from"]["value"], rng["to"]["value"]),
                         ("cp_min", CP_RANGE[0], CP_RANGE[1]))
        self.assertNotIn("foot", p, "no seeds to reset")
        t.plot_input(r, "flow", "streamlines", True)
        p = t.plot_panel(r, "flow")
        self.assertEqual(ids(p), ["pressure", "range", "streamlines", "seeding", "count", "colour", "note",
                                  "slice", "tunnel", "reset_seeds"])
        controls = {c.get("id"): c for c in section(p, "streamlines")["controls"] if c.get("id")}
        self.assertEqual([o["label"] for o in controls["seeding"]["options"]], ["Near part", "On a line"])
        self.assertEqual((controls["count"]["min"], controls["count"]["max"]),
                         (float(LINE_COUNTS[0]), float(LINE_COUNTS[1])))
        self.assertEqual([o["value"] for o in controls["colour"]["options"]], ["pressure", "speed"])
        self.assertTrue(section(p, "slice")["switch"]["disabled"], "this run kept no slices")
        # the range typed and cleared; its ends never cross
        t.plot_input(r, "flow", "cp_min", -1.5)
        self.assertEqual(t.cp_range(r), (-1.5, CP_RANGE[1]))
        with self.assertRaises(Exception):
            t.plot_input(r, "flow", "cp_max", -2.0)
        t.plot_input(r, "flow", "cp_min", None)
        self.assertEqual(t.cp_range(r), CP_RANGE)

    def test_the_note_follows_where_the_lines_start(self):
        t = tunnel.WindTunnel(StubSim())
        r = report()
        t.plot_input(r, "flow", "streamlines", True)
        note = [c for c in section(t.plot_panel(r, "flow"), "streamlines")["controls"] if c["type"] == "note"]
        self.assertIn("box's handles", note[0]["text"])
        t.plot_input(r, "flow", "seeding", "line")
        note = [c for c in section(t.plot_panel(r, "flow"), "streamlines")["controls"] if c["type"] == "note"]
        self.assertIn("line's ends", note[0]["text"])

    def test_a_report_that_cannot_place_lines_says_why(self):
        t = tunnel.WindTunnel(StubSim())

        def said(r):
            t.plot_input(r, "flow", "streamlines", True)
            p = t.plot_panel(r, "flow")
            lines = section(p, "streamlines")["controls"]
            self.assertEqual([c["type"] for c in lines], ["note"], "no controls")
            self.assertNotIn("foot", p, "nothing to reset")
            return lines[0]["text"]

        gone = Report("r2", None, "", {})
        gone.keep(None)
        self.assertIn("not on this computer", said(gone))
        self.assertIn("only saved its lines", said(report(flow=False)))
        t.sim.tab.shape = {"area": 2.0, "box": [[0, 0, 0], [9, 9, 9]]}
        self.assertIn("part has changed", said(report(shape={"area": 1.0, "box": [[0, 0, 0], [1, 1, 1]]})))

    def test_the_analysis_settings_do_not_list_them(self):
        t = tunnel.WindTunnel(StubSim())
        p = t.panel()
        listed = ids(p)
        for gone in ("seeding", "count", "colour", "reset_seeds", "pressure", "streamlines"):
            self.assertNotIn(gone, listed)
        titles = [s.get("title") for s in p["sections"] + p["advanced"]]
        self.assertNotIn("Streamlines", titles)
        with self.assertRaises(Exception):
            t.input("count", 55)

    def test_kept_per_report_a_new_one_starting_as_the_last(self):
        """Plot settings are kept per report (2026-10-17); a report
        starts its lines as the analysis's last did, so every report of it
        starts them the same way."""
        t = tunnel.WindTunnel(StubSim())
        a, b = report(rid="ra"), report(rid="rb")
        t.plot_input(a, "flow", "count", 55)
        t.plot_input(a, "flow", "colour", "speed")
        t.plot_input(a, "flow", "slice", True)
        self.assertEqual((t.lines_of(b)["count"], t.lines_of(b)["colour"]), (55, "speed"))
        self.assertFalse(plots.settings(b, "flow")["slice"], "what shows is the report's own")
        t.plot_input(b, "flow", "count", 200)
        self.assertEqual(t.lines_of(a)["count"], 55)
        state = Report.from_state(json.loads(json.dumps(a.state())))
        self.assertEqual((state.plots["flow"]["count"], state.plots["flow"]["slice"]), (55, True))

    def test_saved_values_load_and_save_back(self):
        """A part saved before plots keeps them under its analysis: its
        reports start with them, and they save back where they were."""
        saved = {"id": "a1", "streamlines": {"seeding": "line", "count": 40, "colour": "speed",
                                             "box": None, "line": [[-9.0, 0.0, 0.0], [-9.0, 0.0, 4.0]]}}
        t = tunnel.WindTunnel(StubSim(), saved)
        r = report()
        t.plot_input(r, "flow", "streamlines", True)
        values = {c["id"]: c["value"] for c in section(t.plot_panel(r, "flow"), "streamlines")["controls"]
                  if c.get("id")}
        self.assertEqual(values, {"seeding": "line", "count": 40.0, "colour": "speed"})
        self.assertEqual(t.state()["streamlines"], saved["streamlines"])
        json.dumps(t.state())
        # values no longer offered fall back to the defaults
        t = tunnel.WindTunnel(StubSim(), {"streamlines": {"seeding": "everywhere", "colour": "heat"}})
        self.assertEqual((t.seeding, t.colour_by, t.line_count), ("part", "pressure", LINE_COUNTS[2]))

    def test_a_bar_saved_before_plots_starts_the_flow_plot(self):
        s = plots.from_bar({"pressure": False, "streamlines": True, "slice_index": 3, "balance": True})
        self.assertEqual({k: s["flow"][k] for k in ("pressure", "streamlines", "slice", "slice_index")},
                         {"pressure": False, "streamlines": True, "slice": False, "slice_index": 3})


if __name__ == "__main__":
    unittest.main()
