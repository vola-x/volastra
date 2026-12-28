"""The part's changes reaching Flow, over the wire as
the app speaks it: ``main.py`` run as a process, the host played by
``test_flight_ui.ShowcaseHost``, an answer held back to make a change
come while Flow is still working on the one before.

Checks: a material changed while the part is weighed is weighed again
once that is done; a new shape while the wing is cut (from the part's
mesh) is cut again; a rename shows at once and a body
hidden or given a material keeps what Flow knows of the shape (no new
mesh asked), while the part is weighed again; the part is weighed once
after each change, not each time a Flight simulation is selected, and a
change made while a General simulation is selected is weighed once a
Flight simulation is.
"""

from __future__ import annotations

import copy
import shutil
import tempfile
import time
import unittest
from collections import Counter

import helpers  # noqa: F401

from test_flight_ui import BODIES, PART, ShowcaseHost, ident
from test_main import control, node

# every solid's ids, as Flow asks for the mesh its balance cuts
SOLIDS = sorted(ident(b) for b in BODIES)


class HoldingHost(ShowcaseHost):
    """The showcase's host, which can hold back its answer to the next
    request of one method (and, with ``hold_if``, those params) until
    told, and counts what it is asked: ``solids`` the mesh of every
    solid, which the wing is cut from."""

    def __init__(self, data_dir):
        super().__init__(data_dir)
        self.asks = Counter()
        self.hold = None
        self.hold_if = None
        self.held = None
        self.held_frame = None

    def answer(self, header):
        method = header["method"]
        self.asks[method] += 1
        if method == "part.mesh" and sorted(header["params"].get("bodies") or SOLIDS) == SOLIDS:
            self.asks["solids"] += 1
        if method == self.hold and self.held is None and (self.hold_if is None or self.hold_if(header["params"])):
            self.held = header
            # a mesh as the part was when it was asked for
            self.held_frame = self.mesh_frame(header) if method == "part.mesh" else None
            return
        super().answer(header)

    def release(self, answer=None):
        """Answers the request held, with `answer` (part.mass) or as it
        would have when asked."""
        held, self.held, self.hold = self.held, None, None
        if answer is not None:
            self.frame({"type": "response", "id": held["id"], "result": answer})
        elif self.held_frame is not None:
            self.frame(*self.held_frame)
        else:
            super().answer(held)


class PartChangeTests(unittest.TestCase):
    def setUp(self):
        self.data = tempfile.mkdtemp(prefix="flow part ")
        self.host = HoldingHost(self.data)

    def tearDown(self):
        self.host.close()
        shutil.rmtree(self.data, ignore_errors=True)

    def call(self, method, **params):
        params["session"] = 1
        r = self.host.call(method, params)
        self.assertEqual(r["type"], "response", r)
        return r["result"]

    def flight(self, hold=None, hold_if=None):
        """A Flight simulation made, `hold`'s first answer (whose params
        `hold_if` takes) held back; its id once Flow has asked for it."""
        self.host.hold, self.host.hold_if = hold, hold_if
        self.call("mode.open", mode="flow", part=PART, saved=None)
        v = self.call("mode.new", kind="flight")
        sim = node(v, label="Flight Simulation 001")["id"]
        if hold is not None:
            self.settle(sim, lambda v: self.host.held is not None, "the %s asked" % hold)
        return sim

    def settle(self, sim, done, what, timeout=20.0):
        """Asks Flow for its view (an input that changes nothing, so it
        sets nothing going), answering what it asks meanwhile, until
        `done(view)`."""
        deadline = time.time() + timeout
        while time.time() < deadline:
            v = self.call("mode.input", node=sim, id="aim", value="allround")
            if done(v):
                return v
            time.sleep(0.05)
        self.fail("never: %s" % what)

    def test_a_material_changed_while_the_part_is_weighed_is_weighed_again(self):
        sim = self.flight(hold="part.mass")
        before = copy.deepcopy(self.host.mass)
        # a material changed: the part says so, its shape the same
        self.host.mass = dict(before, mass=1.2)
        self.call("mode.part", part=PART)
        # the weight asked before the change comes back: Flow asks again
        self.host.release(before)
        v = self.settle(sim, lambda v: control(v, "weight").get("placeholder") == 1200.0,
                        "the new weight")
        self.assertEqual(self.host.asks["part.mass"], 2)
        self.assertNotIn("Weighing the part…", str(v["settings"]))

    def test_a_new_shape_while_the_wing_is_cut_is_cut_again(self):
        """The mesh the wing is cut from (every solid's)
        comes back after the shape changed: the wing is cut again from
        the new one, its neutral point the new shape's."""
        sim = self.flight(hold="part.mesh", hold_if=lambda p: sorted(p.get("bodies") or SOLIDS) == SOLIDS)
        self.assertEqual(self.host.asks["part.sections"], 0)
        # the new shape: the showcase a tenth bigger, its neutral point
        # 212 mm behind the root's leading edge then 234
        self.host.stretch = 1.1
        self.call("mode.part", part=dict(PART, revision=2))
        self.host.release()
        v = self.settle(sim, lambda v: "Neutral point 234 mm" in str(v["settings"]), "the wing cut again")
        self.assertIn("Static margin", str(v["settings"]))
        self.assertEqual(self.host.asks["part.sections"], 0, "cut in Flow, not by the engine")

    def test_the_part_is_weighed_once_after_each_change(self):
        """the engine weighs a real aircraft in 4 s, one
        thing at a time; weighed at every click in the tree, a pick in the
        part's tab waited behind it."""
        sim = self.flight()
        self.settle(sim, lambda v: control(v, "weight").get("placeholder") == 800.0
                    and "Finding the neutral point" not in str(v["settings"]), "weighed and balanced")
        self.assertEqual(self.host.asks["part.mass"], 1)
        tunnel = [c for c in node(self.call("mode.select", node=sim), id=sim)["children"]][0]["id"]
        for n in (tunnel, sim, tunnel, sim):
            self.call("mode.select", node=n)
        self.assertEqual(self.host.asks["part.mass"], 1, "selected again: not weighed again")
        # a material changed while a General simulation is selected: weighed
        # once a Flight simulation is selected, not before
        v = self.call("mode.new", kind="general")
        self.host.mass = dict(self.host.mass, mass=1.1)
        self.call("mode.part", part=PART)
        self.assertEqual(self.host.asks["part.mass"], 1)
        self.call("mode.select", node=sim)
        self.settle(sim, lambda v: control(v, "weight").get("placeholder") == 1100.0, "the new weight")
        self.assertEqual(self.host.asks["part.mass"], 2)
        self.call("mode.select", node=v["selected"])
        self.call("mode.select", node=sim)
        self.assertEqual(self.host.asks["part.mass"], 2)

    def test_a_rename_shows_at_once_and_what_does_not_change_the_shape_keeps_it(self):
        sim = self.flight()
        self.settle(sim, lambda v: control(v, "weight").get("placeholder") == 800.0
                    and "Finding the neutral point" not in str(v["settings"]), "weighed and balanced")
        meshes, weighs = self.host.asks["part.mesh"], self.host.asks["part.mass"]
        # renamed in the Outliner: the panel names it so in the answer
        renamed = copy.deepcopy(PART)
        for b in renamed["bodies"]:
            if b["id"] == ident("GPS"):
                b["name"] = "Receiver"
        v = self.call("mode.part", part=renamed)
        self.assertEqual(control(v, "role:" + ident("GPS"))["label"], "Receiver")
        # hidden, then a material: the same shape and names, its mesh kept,
        # the part weighed again
        hidden = copy.deepcopy(renamed)
        hidden["bodies"][0]["visible"] = False
        self.host.asks["part.mesh"] = 0
        self.call("mode.part", part=hidden)
        self.host.mass = dict(self.host.mass, mass=0.9)
        self.call("mode.part", part=hidden)
        self.settle(sim, lambda v: control(v, "weight").get("placeholder") == 900.0, "the new weight")
        self.assertEqual(self.host.asks["part.mesh"], 0, "the mesh kept")
        self.assertGreater(self.host.asks["part.mass"], weighs)
        self.assertGreaterEqual(meshes, 1)


if __name__ == "__main__":
    unittest.main()
