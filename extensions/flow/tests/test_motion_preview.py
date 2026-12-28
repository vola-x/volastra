"""The showcase's recorded flight motion shown in a Flow tab for
the app's tests (``motion_preview``), over the
wire as the host speaks it: the action sends the track's ``motion``
layers and lists them in the view, every view after lists them too, the
elevons' bodies are named by the part's bodies, and the host's word
that the bar closed takes them away."""

from __future__ import annotations

import shutil
import tempfile
import unittest

from test_main import PART, Host


def motion_events(host):
    return [(h, b) for h, b in host.events
            if h["event"] == "mode.layer" and h["params"]["layer"].get("kind") == "motion"]


class MotionPreview(unittest.TestCase):
    def setUp(self):
        self.data = tempfile.mkdtemp(prefix="flow motion ")
        self.host = Host(self.data)
        part = dict(PART, bodies=PART["bodies"] + [
            {"id": "Loft001", "name": "Elevon L", "kind": "solid", "visible": True}])
        r = self.host.call("mode.open", {"session": 1, "mode": "flow", "part": part, "saved": None})
        self.assertEqual(r["type"], "response", r)

    def tearDown(self):
        self.host.close()
        shutil.rmtree(self.data, ignore_errors=True)

    def call(self, method, **params):
        params["session"] = 1
        r = self.host.call(method, params)
        self.assertEqual(r["type"], "response", r)
        return r["result"]

    def layer_ids(self, view):
        return [layer["id"] for layer in view["layers"]]

    def test_a_gust_shows_its_two_runs_until_the_bar_closes(self):
        view = self.call("mode.action", action="motion_preview", args={"track": "side_gust"})
        self.assertEqual([i for i in self.layer_ids(view) if i.startswith("motion")], ["motion", "motion.1"])
        self.assertTrue(all(layer["input"] == "motion" for layer in view["layers"]
                            if layer["id"].startswith("motion")))
        sent = motion_events(self.host)
        self.assertEqual([h["params"]["layer"]["id"] for h, _ in sent], ["motion", "motion.1"])
        meta = sent[0][0]["params"]["layer"]["motion"]
        self.assertEqual((meta["group"], meta["camera"], meta["lane"]["index"]), ("motion", "behind", 0))
        self.assertEqual([s["bodies"] for s in meta["surfaces"]], [["Loft001"], []])
        names = [m["name"] for m in sent[0][0]["attachments"]]
        self.assertEqual(names[:3], ["t", "positions", "attitudes"])
        self.assertIn("wind", names)
        # any later view lists them still
        view = self.call("mode.select", node=view["tree"]["nodes"][0]["id"])
        self.assertIn("motion", self.layer_ids(view))
        # a scrub let go is kept; the bar closed takes them away
        self.call("mode.input", id="motion", value={"at": 1.5, "done": True})
        self.host.events.clear()
        view = self.call("mode.input", id="motion", value={"closed": True})
        self.assertNotIn("motion", self.layer_ids(view))
        gone = [h["params"]["layer"] for h, _ in self.host.events if h["event"] == "mode.layer"]
        self.assertIn({"id": "motion", "kind": "none"}, gone)

    def test_a_fast_mode_carries_its_own_rates_and_the_scrubber_waits(self):
        self.call("mode.action", action="motion_preview",
                  args={"track": "short_period", "playback": {"rate": 0.25, "rates": [0.25, 0.5, 1]}})
        meta = motion_events(self.host)[-1][0]["params"]["layer"]["motion"]
        self.assertEqual(meta["playback"]["rates"], [0.25, 0.5, 1])
        self.assertEqual(meta["exaggerated"], {"factor": 5})
        self.call("mode.action", action="motion_preview", args={"track": "speeds"})
        meta = motion_events(self.host)[-1][0]["params"]["layer"]["motion"]
        self.assertFalse(meta["playback"]["play"])
        self.assertEqual(meta["axis"]["quantity"], "speed")
        r = self.host.call("mode.action", {"session": 1, "action": "motion_preview", "args": {"track": "nope"}})
        self.assertEqual(r["type"], "error")


if __name__ == "__main__":
    unittest.main()
