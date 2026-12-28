"""Delete asks first: every row that deletes says, in the
tree Flow sends (``Node.delete_ask``), what goes with
it (an analysis's settings, its reports) and a run it stops, which the
host asks before it sends ``mode.delete``. Over the wire as the host
speaks it, replaying the cube's recorded run (no OpenFOAM)."""

from __future__ import annotations

import os
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from test_main import CUBE_RECORDING, PART, Host, is_view, node, nodes, panel_controls  # noqa: E402


class DeleteAsks(unittest.TestCase):
    def setUp(self):
        self.data = tempfile.mkdtemp(prefix="flow delete ")
        self.host = Host(self.data)

    def tearDown(self):
        self.host.close()
        shutil.rmtree(self.data, ignore_errors=True)

    def call(self, method, **params):
        params["session"] = 1
        r = self.host.call(method, params)
        self.assertEqual(r["type"], "response", r)
        return r["result"]

    def open(self):
        return self.call("mode.open", mode="flow", part=PART, saved=None)

    def measured(self, view):
        """The view once the cube's frontal area has been measured (a run
        waits for it)."""
        def says(v):
            return any(c.get("id") == "area" and c.get("placeholder")
                       for c in panel_controls(v.get("settings")))
        if says(view):
            return view
        return self.host.pump(lambda e: is_view(e) and says(e[0]["params"]["view"]))[0]["params"]["view"]

    def test_every_row_that_deletes_says_what_goes(self):
        view = self.open()
        sim = node(view, kind="simulation")
        tunnel = node(view, kind="analysis")
        self.assertEqual(sim["delete_ask"]["title"], "Delete General Simulation 001?")
        self.assertEqual(sim["delete_ask"]["text"],
                         "The simulation's analyses and their settings will also be deleted. This cannot be undone.")
        self.assertNotIn("warning", sim["delete_ask"], "nothing runs")
        self.assertEqual(tunnel["delete_ask"]["title"], "Delete Wind Tunnel?")
        self.assertEqual(tunnel["delete_ask"]["text"], "The analysis's settings will also be deleted. This cannot be undone.")
        # every row that deletes asks; one that does not, does not
        for n in nodes(view):
            self.assertEqual("delete_ask" in n, bool(n.get("delete")), n["id"])

    @unittest.skipUnless(os.path.isdir(CUBE_RECORDING), "the cube's recording is not there")
    def test_reports_are_counted_and_a_run_is_named(self):
        view = self.open()
        tunnel = node(view, kind="analysis")["id"]
        self.measured(self.call("mode.select", node=tunnel))
        # a first run, to its report
        self.host.events.clear()
        self.call("mode.run", node=tunnel)
        done = self.host.pump(lambda e: is_view(e) and not e[0]["params"]["view"]["busy"]
                              and any(n["kind"] == "report" for n in nodes(e[0]["params"]["view"])),
                              timeout=120)
        view = done[0]["params"]["view"]
        report = node(view, kind="report")
        self.assertEqual(report["delete_ask"]["title"], "Delete %s?" % report["label"])
        self.assertIn("Run Wind Tunnel again to make new ones", report["delete_ask"]["text"])
        self.assertEqual(node(view, kind="simulation")["delete_ask"]["title"],
                         "Delete General Simulation 001 and its report?")
        self.assertEqual(node(view, kind="analysis")["delete_ask"]["title"],
                         "Delete Wind Tunnel and its report?")
        # a second run, held half way: Delete says it stops it
        self.host.call("extension.replay", {"pause_at": 0.5})
        r = self.call("mode.run", node=tunnel)
        sim_ask = node(r, kind="simulation")["delete_ask"]
        self.assertEqual(sim_ask["title"], "Delete General Simulation 001 and its report?")
        self.assertEqual(sim_ask["warning"], "Wind Tunnel is running, and will be stopped.")
        self.assertEqual(node(r, kind="analysis")["delete_ask"]["warning"],
                         "This is running, and will be stopped.")
        self.assertNotIn("warning", node(r, kind="report")["delete_ask"], "a report runs nothing")
        self.host.call("extension.replay", {"pause_at": None})
        self.host.events.clear()
        done = self.host.pump(lambda e: is_view(e) and not e[0]["params"]["view"]["busy"]
                              and len([n for n in nodes(e[0]["params"]["view"]) if n["kind"] == "report"]) == 2,
                              timeout=120)
        view = done[0]["params"]["view"]
        self.assertEqual(node(view, kind="simulation")["delete_ask"]["title"],
                         "Delete General Simulation 001 and its 2 reports?")
        self.assertNotIn("warning", node(view, kind="analysis")["delete_ask"])


if __name__ == "__main__":
    unittest.main()
