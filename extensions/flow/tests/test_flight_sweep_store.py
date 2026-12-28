"""Saving, loading, recording and replaying a wind tunnel sweep
(``flight.sweep_store``), on the recorded sweep of the showcase's flying
wing (``recordings/flying-wing-sweep``: Coarse, 12 m/s, -4 to 12 degrees,
the propeller left out)."""

from __future__ import annotations

import json
import os
import tempfile
import threading
import unittest

import flight_helpers  # noqa: F401  (the import path)
from helpers import RECORDINGS

from flight import sweep_store
from flight.sweep import SweepResults

SWEEP = os.path.join(RECORDINGS, "flying-wing-sweep")
STUDY = os.path.join(RECORDINGS, "flying-wing")


@unittest.skipUnless(os.path.isdir(SWEEP), "the sweep's recording is not there (recordings/flying-wing-sweep)")
class Recorded(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.sweep = sweep_store.load(os.path.join(SWEEP, "results"))

    def test_what_was_recorded(self):
        sw = self.sweep
        self.assertEqual([p.alpha for p in sw.points], [float(a) for a in range(-4, 13, 2)])
        setup = sw.sweep_setup
        self.assertEqual(setup.direction, "+y")
        self.assertEqual(setup.speed, 12.0)
        self.assertAlmostEqual(setup.reference.area, 0.19575, places=6)
        self.assertEqual(len(sw.angles), 9)
        self.assertGreater(sw.cells, 200000)
        self.assertTrue(all(r["converged"] for r in sw.runs))
        # lift rises with angle, drag is least near zero lift
        cls = [p.CL for p in sw.points]
        self.assertEqual(cls, sorted(cls))
        self.assertLess(min(p.CD for p in sw.points), 0.03)

    def test_each_angle_keeps_its_pressure_and_flow(self):
        for p, res in zip(self.sweep.points, self.sweep.angles):
            self.assertEqual(res.setup["angle"], p.alpha)
            self.assertGreater(res.surface.count, 1000)
            # one mesh: the pressure's sample points are the same at each angle
            self.assertEqual(len(res.surface.positions), 3 * res.surface.count)
            self.assertIsNotNone(res.flow)
            self.assertEqual({b["body"] for b in res.by_body} >= {"Wing", "Pod", "Elevon R"}, True)
            self.assertAlmostEqual(res.coefficients["Cl"], p.CL, places=9)
        # the air turned: the flow's direction at each angle (the nose to -Y, Z up)
        fx = self.sweep.at(8.0).flow_axis
        self.assertAlmostEqual(fx[1], 0.990268, places=5)
        self.assertAlmostEqual(fx[2], 0.139173, places=5)
        # and the flow kept turned with it: well upstream the air rises at 8°
        # (8.09°: a little upwash ahead of the lifting wing), at 0° level
        import math

        for alpha in (0.0, 8.0):
            ux, uy, uz, _, solid, _ = self.sweep.at(alpha).flow.sample(-1200.0, 0.0, 0.0)
            self.assertAlmostEqual(solid, 0.0, places=9)
            self.assertAlmostEqual(math.degrees(math.atan2(uz, ux)), alpha, delta=0.25)

    def test_saved_and_loaded_again(self):
        with tempfile.TemporaryDirectory() as tmp:
            sweep_store.save(self.sweep, tmp)
            back = sweep_store.load(tmp)
            with open(os.path.join(tmp, "sweep.json")) as f:
                d = json.load(f)
            self.assertEqual(d["shared_positions"], list(range(1, 9)))
            self.assertEqual(os.path.getsize(os.path.join(tmp, "angle-03", sweep_store.POSITIONS)), 0)
        self.assertEqual([p.to_json() for p in back.points], [p.to_json() for p in self.sweep.points])
        self.assertEqual(back.runs, self.sweep.runs)
        for a, b in zip(back.angles, self.sweep.angles):
            self.assertEqual(a.surface.positions, b.surface.positions)
            self.assertEqual(a.surface.cp, b.surface.cp)
            self.assertEqual(a.coefficients, b.coefficients)

    def test_replayed_as_it_ran(self):
        events = []
        got = sweep_store.replay(SWEEP, events.append, threading.Event(), speed=0)
        self.assertIsInstance(got, SweepResults)
        self.assertEqual(len(got.points), 9)
        angles = [e for e in events if e["kind"] == "angle"]
        self.assertEqual([e["angle"] for e in angles], [p.alpha for p in got.points])
        for e, p in zip(angles, got.points):
            self.assertAlmostEqual(e["point"]["CL"], p.CL, places=12)
        iterations = [e for e in events if e["kind"] == "iteration"]
        self.assertLessEqual(len(iterations), 9 * sweep_store.ITERATION_EVENTS)
        self.assertTrue(all("angle" in e for e in iterations))
        fractions = [e["fraction"] for e in events if "fraction" in e]
        self.assertEqual(fractions, sorted(fractions))
        self.assertEqual(events[-1]["message"], "Done")

    def test_a_sweep_is_not_a_study(self):
        self.assertTrue(sweep_store.is_sweep(SWEEP))
        self.assertFalse(sweep_store.is_sweep(STUDY))
        import main

        ext = main.Extension.__new__(main.Extension)
        ext.recordings = main.Extension._recordings()
        from flow.geometry import PartMesh

        with open(os.path.join(SWEEP, "meta.json")) as f:
            meta = json.load(f)
        mesh = PartMesh([0.0] * 3, [0, 0, 0] * meta["triangles"], [0] * meta["triangles"], meta["bodies"])
        self.assertIsNone(ext.recording_for(mesh))  # a study never replays a sweep


class Thinning(unittest.TestCase):
    def test_iteration_events_thinned_per_angle(self):
        events = []
        for a in (0.0, 2.0):
            events.append([0.0, {"kind": "stage", "message": "Solving at %g°" % a}])
            for i in range(500):
                events.append([0.0, {"kind": "iteration", "iteration": i, "angle": a}])
            events.append([0.0, {"kind": "angle", "angle": a}])
        thin = sweep_store.thin_events(events, 40)
        its = [e for _, e in thin if e["kind"] == "iteration"]
        self.assertEqual(len(its), 80)
        self.assertEqual([e for _, e in thin if e["kind"] != "iteration"],
                         [e for _, e in events if e["kind"] != "iteration"])
        last = [e["iteration"] for e in its if e["angle"] == 2.0][-1]
        self.assertEqual(last, 499)


if __name__ == "__main__":
    unittest.main()
