"""A Flight Analysis's elevon hinges: a row per
control surface, each an edge or an axis picked in the view (an ``axis`` control), the first still to pick
waiting for the click; a pick stored as the app sent it and saved with
the part; the hinges in the view, picked ones solid and those still to
pick dashed along the surface's front edge; a hinge on an axis follows
the axis. In the extension's own process, with a stand-in for the app
that answers ``part.mesh`` with a box per body.
"""

from __future__ import annotations

import os
import sys
import unittest
from array import array

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
if ROOT not in sys.path:
    sys.path.insert(0, ROOT)

import common  # noqa: E402
import flight_analysis  # noqa: E402
import sims  # noqa: E402
import tab as tabmod  # noqa: E402
import wire  # noqa: E402

# the showcase's Elevon L (the pilot's left: the part's +X, the nose at
# -Y), roughly: 110 to 410 mm out, its front edge swept
# back from y 103 to 215, 4 to 15 mm deep; Elevon R mirrored
ELEVON_L = ((110.0, 103.0, -1.0), (410.0, 215.0, 25.0))
ELEVON_R = ((-410.0, 103.0, -1.0), (-110.0, 215.0, 25.0))


def box(lo, hi, sweep=0.0):
    """A box's corners (flat x y z), its end further out in x swept back
    by ``sweep`` (mm along y), as an elevon's ends are."""
    out = []
    tip = max(lo[0], hi[0], key=abs)
    for x in (lo[0], hi[0]):
        back = sweep if x == tip else 0.0
        for y in (lo[1], lo[1] + 40.0):
            for z in (lo[2], hi[2]):
                out += [x, y + back, z]
    return out


class Peer:
    """The app's side, enough for these: ``part.mesh`` of one body."""

    def __init__(self, meshes):
        self.meshes = meshes
        self.asks = []

    def call(self, method, params, timeout=None):
        if method == "part.mass":
            raise wire.RpcError("no weighing here")
        assert method == "part.mesh", method
        bodies = [b for b in params["bodies"] if b in self.meshes]
        self.asks.append(tuple(bodies))
        pos, tri, owners = array("f"), array("I"), array("I")
        for i, body in enumerate(bodies):
            base = len(pos) // 3
            pos.extend(self.meshes[body])
            tri.extend([base, base + 1, base + 2])
            owners.append(i)
        return ({"revision": 1, "bodies": [{"id": b, "name": b, "triangles": 1} for b in bodies]},
                {"positions": pos.tobytes(), "triangles": tri.tobytes(),
                 "bodies": owners.tobytes()}, [])

    def notify(self, *a, **k):
        pass


class Ext:
    def __init__(self):
        self.peer = Peer({"EL": box(*ELEVON_L, sweep=112.0), "ER": box(*ELEVON_R, sweep=112.0)})

    def cancel_run(self, a):
        pass


PART = {"label": "Flying Wing", "revision": 1, "units": "mm",
        "bodies": [{"id": "W", "name": "Wing", "kind": "solid", "visible": True},
                   {"id": "EL", "name": "Elevon L", "kind": "solid", "visible": True},
                   {"id": "ER", "name": "Elevon R", "kind": "solid", "visible": True}],
        "bbox": [[-450, -170, -8], [450, 330, 60]],
        "axes": [{"name": "Axis001", "label": "Hinge Axis", "origin": [260, 160, 10],
                  "direction": [1, 0, 0]}]}

EDGE = {"from": [110.0, 102.84, 13.96], "to": [410.0, 214.51, 25.44], "edge": "Edge57",
        "body": "EL", "label": "Edge · 320 mm"}
AXIS = {"from": [220.0, 160.0, 10.0], "to": [300.0, 160.0, 10.0], "axis": "Axis001",
        "label": "Hinge Axis"}


def controls(view):
    return [c for s in (view.get("settings") or {}).get("sections", []) for c in s["controls"]]


def hinges(view):
    return [c for c in controls(view) if c["type"] == "axis"]


class FlightHingeTests(unittest.TestCase):
    def setUp(self):
        self.replay = common.REPLAY
        common.REPLAY = True
        self.layers = []
        self.t = tabmod.FlowTab(Ext(), 1, dict(PART), None)
        self.t.layer = lambda layer, arrays=(): self.layers.append((layer, arrays))
        self.t.send_view = lambda: None
        self.sim = self.t.new("flight")
        self.t.add(flight_analysis.KIND, self.sim.id)
        self.fa = self.sim.analyses[-1]

    def tearDown(self):
        common.REPLAY = self.replay

    def sent(self, lid):
        """The last lines sent for a layer: its points, in pairs."""
        for layer, arrays in reversed(self.layers):
            if layer["id"] == lid:
                if layer["kind"] == "none":
                    return None
                pos = dict((a[0], a[3]) for a in arrays)["positions"]
                pts = [list(pos[i:i + 3]) for i in range(0, len(pos), 3)]
                return [pts[i:i + 2] for i in range(0, len(pts), 2)]
        return None

    def wait_guesses(self, n):
        import time

        for _ in range(500):
            if not self.fa.guessing and len(self.sent("hinges_to_pick") or []) == n:
                return
            time.sleep(0.01)
        self.fail("the guesses never came")

    def test_a_row_per_control_surface_the_first_waiting(self):
        view = self.t.view()
        self.assertEqual(view["selected"], self.fa.id)
        rows = hinges(view)
        self.assertEqual([(r["id"], r["label"]) for r in rows],
                         [("hinge:EL", "Elevon L"), ("hinge:ER", "Elevon R")])
        self.assertEqual([r["waiting"] for r in rows], [True, False])
        self.assertEqual(rows[0]["empty"], "Select a hinge")
        self.assertIsNone(rows[0]["value"])
        self.assertEqual(rows[0]["picks"], ["edge", "axis"])
        self.assertIn("Elevon L", rows[0]["hint"])
        # the wing is no control surface: no row; with none, a note says why
        self.sim.input("role:ER", "wing")
        self.sim.input("role:EL", "wing")
        notes = [c["text"] for c in controls(self.t.view()) if c["type"] == "note"]
        self.assertIn("No body has the Control surface role", notes[0])

    def test_a_pick_is_kept_and_the_next_waits(self):
        self.t.input(self.fa.id, "hinge:EL", dict(EDGE, extra="dropped"))
        rows = hinges(self.t.view())
        self.assertEqual(rows[0]["value"]["label"], "Edge · 320 mm")
        self.assertEqual(rows[0]["value"]["edge"], "Edge57")
        self.assertNotIn("extra", rows[0]["value"])
        self.assertEqual([r["waiting"] for r in rows], [False, True])
        self.t.input(self.fa.id, "hinge:ER", AXIS)
        self.assertEqual([r["waiting"] for r in hinges(self.t.view())], [False, False])
        # what is not a line is refused, in plain words
        for bad in ({"from": [0, 0, 0], "to": [0, 0, 0]}, {"from": [0, 0]}, "Edge3"):
            with self.assertRaises(wire.RpcError):
                self.t.input(self.fa.id, "hinge:EL", bad)
        # picked again: the new one; cleared: waiting again
        self.t.input(self.fa.id, "hinge:EL", AXIS)
        self.assertEqual(hinges(self.t.view())[0]["value"]["axis"], "Axis001")
        self.t.input(self.fa.id, "hinge:EL", None)
        self.assertTrue(hinges(self.t.view())[0]["waiting"])

    def test_a_hinge_off_its_surface_is_refused(self):
        """each elevon picked with the other's edge
        turned about the other's hinge and floated off the wing. A hinge
        must run along its surface (its box, from its mesh): on it, ahead
        of it by a hinge gap, or through it; else it is refused in words
        and the row still waits."""
        self.t.send_layers()
        self.wait_guesses(2)
        self.assertEqual(sorted(self.fa.boxes), ["EL", "ER"])
        with self.assertRaises(wire.RpcError) as e:
            self.t.input(self.fa.id, "hinge:ER", EDGE)
        self.assertRegex(str(e.exception), r"^The selected line is \d+ mm from Elevon R\. Select the edge or axis "
                                            r"Elevon R rotates about\.$")
        self.assertNotIn("ER", self.fa.hinges)
        # the origin's X axis runs well ahead of it: not its hinge either
        x_axis = {"from": [-517.5, 0.0, 0.0], "to": [517.5, 0.0, 0.0], "axis": "X_Axis", "label": "X Axis"}
        with self.assertRaises(wire.RpcError):
            self.t.input(self.fa.id, "hinge:ER", x_axis)
        # its own edge, mirrored, is; so is the bay's edge 3 mm ahead
        mine = dict(EDGE, **{"from": [-110.0, 102.84, 13.96], "to": [-410.0, 214.51, 25.44]})
        self.t.input(self.fa.id, "hinge:ER", mine)
        bay = dict(EDGE, **{"from": [110.0, 99.84, 13.96], "to": [410.0, 211.51, 25.44]})
        self.t.input(self.fa.id, "hinge:EL", bay)
        self.assertEqual(sorted(self.fa.hinges), ["EL", "ER"])

    def test_an_elevon_at_trim_turns_about_its_picked_hinge(self):
        """the report's elevons at their trim are the
        body's mesh turned about the picked hinge in the part's frame: its
        hinge edge stays on the hinge line, its trailing edge goes up for
        a negative trim (trailing edge down positive), whichever way the
        edge was picked and whichever wing."""
        import math
        import time

        from report import Report

        for body, hinge in (("EL", EDGE), ("ER", {"from": [-410.0, 214.51, 25.44],
                                                   "to": [-110.0, 102.84, 13.96]})):
            a, b = hinge["from"], hinge["to"]
            # the elevon: its front edge the hinge, its trailing edge 60 mm
            # behind (+Y, the air's way), a little lower
            front = [a, b]
            back = [[p[0], p[1] + 60.0, p[2] - 4.0] for p in front]
            pts = [v for p in front + back for v in p]
            self.t.ext.peer.meshes[body] = pts
            self.t.meshes.clear()
            r = Report.new("2026-10-17 08:00", {
                "results": {"cruise": {"pitch": -6.5}},
                "view": {"direction": "+y", "surfaces": {body: {"name": body, "from": a, "to": b,
                                                                "mix": {"pitch": 1.0}}}}})
            self.fa.trimmed.clear()
            self.fa.trim_soon(r)
            for _ in range(500):
                if (r.id, body) in self.fa.trimmed:
                    break
                time.sleep(0.01)
            got, _ = self.fa.trimmed[(r.id, body)]
            got = [list(got[i:i + 3]) for i in range(0, len(got), 3)]
            u = [b[i] - a[i] for i in range(3)]
            n = math.sqrt(sum(v * v for v in u))
            u = [v / n for v in u]

            def off_line(p):
                v = [p[i] - a[i] for i in range(3)]
                t = sum(v[i] * u[i] for i in range(3))
                return math.dist(p, [a[i] + u[i] * t for i in range(3)])

            for p in got[:2]:
                self.assertLess(off_line(p), 1e-3, "%s: the hinge edge on the hinge line" % body)
            for was, now in zip(back, got[2:]):
                self.assertAlmostEqual(off_line(now), off_line(was), places=3)
                self.assertGreater(now[2] - was[2], 5.0, "%s: the trailing edge up" % body)
                turned = 2.0 * math.degrees(math.asin(math.dist(now, was) / 2.0 / off_line(was)))
                self.assertAlmostEqual(turned, 6.5, places=3)

    def test_hinges_save_with_the_part_and_reopen(self):
        self.t.input(self.fa.id, "hinge:EL", EDGE)
        state = self.t.state()
        saved = state["simulations"][1]["analyses"][1]
        self.assertEqual(saved["kind"], flight_analysis.KIND)
        self.assertEqual(saved["settings"]["hinges"]["EL"]["from"], EDGE["from"])
        # the part's file opened again
        t = tabmod.FlowTab(Ext(), 2, dict(PART), state)
        t.layer = lambda *a, **k: None
        view = t.view()
        rows = hinges(view)
        self.assertEqual(rows[0]["value"]["label"], EDGE["label"])
        self.assertEqual([r["waiting"] for r in rows], [False, True])
        self.assertEqual(t.state(), state)

    def test_the_view_draws_picked_hinges_and_dashes_those_to_pick(self):
        self.t.send_layers()
        self.wait_guesses(2)
        meta = {l["id"]: l for l in self.t.view()["layers"]}
        self.assertFalse(meta["hinges"].get("dash"))
        self.assertTrue(meta["hinges_to_pick"]["dash"])
        # nothing picked: both dashed, along each surface's front edge
        self.assertIsNone(self.sent("hinges"))
        dashed = self.sent("hinges_to_pick")
        self.assertEqual(len(dashed), 2)
        (a, b) = dashed[0]
        self.assertEqual((round(a[0]), round(b[0])), (110, 410))
        # the front: the box's front face, swept back at its far end; the
        # middle of its depth
        self.assertAlmostEqual(a[1], 103.0, places=3)
        self.assertAlmostEqual(b[1], 215.0, places=3)
        self.assertAlmostEqual(a[2], 12.0, places=3)
        # one picked: solid; the other still dashed
        self.t.input(self.fa.id, "hinge:EL", EDGE)
        self.t.send_layers()
        self.assertEqual(len(self.sent("hinges")), 1)
        self.assertAlmostEqual(self.sent("hinges")[0][0][1], 102.84, places=2)
        self.assertEqual(len(self.sent("hinges_to_pick")), 1)
        self.assertLess(self.sent("hinges_to_pick")[0][0][0], 0, "Elevon R, on the pilot's right")
        # another selection: the hinges go from the view
        self.t.select(self.sim.id)
        self.t.send_layers()
        self.assertIsNone(self.sent("hinges"))
        self.assertIsNone(self.sent("hinges_to_pick"))
        self.assertNotIn("hinges", [l["id"] for l in self.t.view()["layers"]])

    def test_a_hinge_on_an_axis_follows_it(self):
        self.t.input(self.fa.id, "hinge:ER", AXIS)
        moved = dict(PART, revision=2, axes=[dict(PART["axes"][0], origin=[-260, 150, 12],
                                                  direction=[0, 2, 0])])
        self.t.part_changed(moved)
        self.t.send_layers()
        h = self.fa.hinges["ER"]
        self.assertEqual([round(v, 6) for v in h["from"]], [-260, 110, 12])
        self.assertEqual([round(v, 6) for v in h["to"]], [-260, 190, 12])
        # an edge's stays as picked
        self.t.input(self.fa.id, "hinge:EL", EDGE)
        self.t.part_changed(dict(moved, revision=3))
        self.t.send_layers()
        self.assertEqual(self.fa.hinges["EL"]["from"], EDGE["from"])


class AddingTests(unittest.TestCase):
    def test_a_users_flow_adds_the_analysis_once_built(self):
        """the Flight Analysis is built, so a user's
        Flow (no replay) offers it in the bar and Add takes it; it waits
        for its hinges, its Run saying which to pick."""
        replay = common.REPLAY
        try:
            common.REPLAY = False
            self.assertTrue(sims.FLIGHT_ANALYSIS_BUILT and sims.flight_analysis_addable())
            t = tabmod.FlowTab(Ext(), 1, dict(PART), None)
            t.layer = lambda *a, **k: None
            sim = t.new("flight")
            bar = t.view()["bar"]["tabs"][1]
            item = [a for a in bar["add"] if a["kind"] == flight_analysis.KIND][0]
            self.assertFalse(item["disabled"])
            self.assertEqual(item["tip"], "Adds a Flight Analysis to %s" % sim.name)
            t.add(flight_analysis.KIND, sim.id)
            fa = sim.analyses[-1]
            self.assertEqual(fa.kind, flight_analysis.KIND)
            self.assertEqual(fa.can_run(), "Select the hinges of Elevon L and Elevon R first")
            with self.assertRaises(wire.RpcError):
                t.run(fa.id)
        finally:
            common.REPLAY = replay


class FrontEdgeTests(unittest.TestCase):
    def test_the_front_edge_of_a_swept_box(self):
        line = flight_analysis.front_edge(box(*ELEVON_L, sweep=112.0), (0.0, 1.0, 0.0))
        (a, b) = line
        self.assertEqual([round(v, 6) for v in a], [110.0, 103.0, 12.0])
        self.assertEqual([round(v, 6) for v in b], [410.0, 215.0, 12.0])
        # the air along x: the span runs along y
        line = flight_analysis.front_edge(box((0, 0, 0), (10, 100, 4)), (1.0, 0.0, 0.0))
        self.assertEqual(sorted(round(p[1]) for p in line), [0, 40])
        self.assertIsNone(flight_analysis.front_edge([1.0, 2.0, 3.0], (0.0, 1.0, 0.0)))


if __name__ == "__main__":
    unittest.main()
