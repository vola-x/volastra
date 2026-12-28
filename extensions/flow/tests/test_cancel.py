"""Cancelling a real study: it stops within seconds, raises Cancelled, and
leaves no OpenFOAM program running (mpirun's ranks included). Skipped
when OpenFOAM is not installed, or another case is running (one at a
time). Runs on the engine's default ranks (half the cores, at most 4)."""

from __future__ import annotations

import os
import tempfile
import threading
import time
import unittest

from helpers import NO_FOAM_REASON, busy_reason, foam_or_none, foam_processes

from flow import Cancelled, Run, Setup, box_mesh

FOAM = foam_or_none()


@unittest.skipIf(FOAM is None, NO_FOAM_REASON)
class Cancel(unittest.TestCase):
    def setUp(self):
        busy = busy_reason()
        if busy:
            self.skipTest(busy)

    def cancel_when(self, condition, stage):
        mesh = box_mesh([-5, -5, -5], [5, 5, 5])
        setup = Setup(20.0, "+x", "air", False, "coarse", 1e-4, 0.01)
        cancel = threading.Event()
        before = set(foam_processes())
        stamp = {}

        def on_event(e):
            if not cancel.is_set() and condition(e):
                stamp["t"] = time.monotonic()
                cancel.set()

        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(Cancelled):
                Run(FOAM, setup, mesh, os.path.join(d, "case"), on_event, cancel).run()
            took = time.monotonic() - stamp["t"]
            self.assertLess(took, 8.0, "cancel took %.1f s in the %s stage" % (took, stage))
            deadline = time.monotonic() + 5
            left = {}
            while time.monotonic() < deadline:
                left = {p: c for p, c in foam_processes().items() if p not in before}
                if not left:
                    break
                time.sleep(0.2)
            self.assertEqual(left, {}, "left running after a cancel in the %s stage" % stage)

    def test_while_meshing(self):
        self.cancel_when(lambda e: e.get("message") == "Refining near the surface", "mesh")

    def test_while_solving(self):
        self.cancel_when(lambda e: e["kind"] == "iteration" and e["iteration"] >= 5, "solve")


if __name__ == "__main__":
    unittest.main()
