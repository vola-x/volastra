"""Replaying recorded studies: order, speed, pause_at, cancel, and the real
recording of the 10 mm cube onto other tessellations of it."""

from __future__ import annotations

import json
import os
import re
import tempfile
import threading
import time
import unittest

from helpers import RECORDINGS, subdivided_box
from test_store import sample_results

from flow import recording, store
from flow.foam import Cancelled
from flow.geometry import box_mesh
from flow.results import map_to_vertices

CUBE = os.path.join(RECORDINGS, "cube-10mm")

# OpenFOAM's own names, which the user never sees.
FORBIDDEN = re.compile(
    r"snappy|simpleFoam|blockMesh|potentialFoam|decomposePar|surfaceFeature|mpirun|"
    r"\bpatch|dict\b|Dict|foam",
    re.I,
)


def make_recording(d, n=50, total=100.0):
    events = []
    for i in range(n):
        f = i / float(n - 1)
        events.append([total * f, {"kind": "stage", "stage": "solve", "message": "step %d" % i, "fraction": f}])
    events.insert(10, [events[9][0], {"kind": "mesh", "cells": 1000}])
    with open(os.path.join(d, "events.json"), "w") as fh:
        json.dump(events, fh)
    store.save(sample_results(), os.path.join(d, "results"))
    return events


class Replay(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.events = make_recording(self.tmp.name)

    def test_plays_everything_in_order(self):
        got = []
        r = recording.replay(self.tmp.name, got.append, threading.Event(), speed=0)
        self.assertEqual(got, [e for _, e in self.events])
        self.assertEqual(r.coefficients, sample_results().coefficients)

    def test_default_speed_takes_a_second_or_two(self):
        t = time.monotonic()
        recording.replay(self.tmp.name, lambda e: None, threading.Event())
        took = time.monotonic() - t
        self.assertGreater(took, 1.0)
        self.assertLess(took, 4.0)

    def test_pause_at_then_resume(self):
        got = []
        out = {}
        cancel = threading.Event()
        rep = recording.Replay(self.tmp.name, got.append, cancel, pause_at=0.5, speed=0)

        def go():
            out["results"] = rep.run()

        th = threading.Thread(target=go)
        th.start()
        self.assertTrue(rep.paused.wait(5))
        played = list(got)
        self.assertTrue(played)
        self.assertTrue(all(e.get("fraction", 0) <= 0.5 for e in played))
        expected = [e for _, e in self.events]
        self.assertEqual(played, expected[: len(played)])
        self.assertGreater(expected[len(played)]["fraction"], 0.5)
        time.sleep(0.2)
        self.assertEqual(len(got), len(played))  # still waiting
        recording.resume()
        th.join(5)
        self.assertFalse(th.is_alive())
        self.assertEqual(got, expected)
        self.assertIn("results", out)

    def test_cancel_while_paused(self):
        cancel = threading.Event()
        rep = recording.Replay(self.tmp.name, lambda e: None, cancel, pause_at=0.3, speed=0)
        err = {}

        def go():
            try:
                rep.run()
            except Cancelled as e:
                err["e"] = e

        th = threading.Thread(target=go)
        th.start()
        self.assertTrue(rep.paused.wait(5))
        cancel.set()
        th.join(5)
        self.assertIn("e", err)

    def test_cancel_while_playing(self):
        cancel = threading.Event()
        seen = []

        def on(e):
            seen.append(e)
            if len(seen) == 5:
                cancel.set()

        with self.assertRaises(Cancelled):
            recording.replay(self.tmp.name, on, cancel, speed=1000.0)
        self.assertEqual(len(seen), 5)


@unittest.skipUnless(os.path.isdir(CUBE), "the cube's recording is not there (recordings/cube-10mm)")
class Matching(unittest.TestCase):
    def test_a_study_matches_give_or_take_the_solids_inside_another(self):
        """The showcase gained a battery inside its pod after its run was
        recorded: the air never reaches it, so the
        recording is still its run; a body outside is another part."""
        import main
        from flow.geometry import PartMesh

        ext = main.Extension.__new__(main.Extension)
        ext.recordings = main.Extension._recordings()
        wing = os.path.join(RECORDINGS, "flying-wing")
        with open(os.path.join(wing, "meta.json")) as f:
            meta = json.load(f)
        n = meta["triangles"]

        def mesh(bodies):
            return PartMesh([0.0] * 3, [0, 0, 0] * n, [0] * n, bodies)

        self.assertEqual(ext.recording_for(mesh(meta["bodies"])), wing)
        more = meta["bodies"] + ["Battery"]
        self.assertIsNone(ext.recording_for(mesh(more)), "a body more, outside: another part")
        self.assertEqual(ext.recording_for(mesh(more), ["Camera", "GPS", "Battery"]), wing)


class CubeRecording(unittest.TestCase):
    def test_events(self):
        events = recording.load_events(CUBE)
        kinds = [e["kind"] for _, e in events]
        self.assertEqual(kinds[0], "stage")
        self.assertIn("mesh", kinds)
        self.assertIn("iteration", kinds)
        times = [t for t, _ in events]
        self.assertEqual(times, sorted(times))
        fractions = [e["fraction"] for _, e in events if e["kind"] == "stage"]
        self.assertEqual(fractions, sorted(fractions))
        self.assertEqual(events[-1][1]["fraction"], 1.0)
        for _, e in events:
            if e["kind"] == "stage":
                self.assertIsNone(FORBIDDEN.search(e["message"]), e["message"])
            if e["kind"] == "iteration":
                self.assertEqual(set(e["residuals"]), {"Ux", "Uy", "Uz", "p", "k", "omega"})
                self.assertEqual(set(e["coefficients"]), {"Cd", "Cl", "Cs"})

    def test_results_colour_other_tessellations(self):
        r = recording.replay(CUBE, lambda e: None, threading.Event(), speed=0)
        self.assertEqual(r.setup["direction"], "+x")
        self.assertTrue(0.6 < r.coefficients["Cd"] < 1.5)
        for mesh in (box_mesh([-5, -5, -5], [5, 5, 5]), subdivided_box([-5, -5, -5], [5, 5, 5], 10)):
            cp = map_to_vertices(r.surface, mesh)
            self.assertEqual(len(cp), mesh.vertex_count)
            front = [cp[v] for v in range(mesh.vertex_count)
                     if mesh.positions[3 * v] == -5.0 and abs(mesh.positions[3 * v + 1]) < 1.5
                     and abs(mesh.positions[3 * v + 2]) < 1.5]
            if front:
                # the middle of the front face is near stagnation
                self.assertGreater(min(front), 0.6)
            back = [cp[v] for v in range(mesh.vertex_count) if mesh.positions[3 * v] == 5.0]
            self.assertLess(max(back), 0.0)  # the base is in suction

    def test_slices_and_the_kept_flow(self):
        r = store.load(os.path.join(CUBE, "results"))
        self.assertEqual(len(r.slices), 11)
        self.assertEqual([s.offset for s in r.slices], sorted(s.offset for s in r.slices))
        self.assertIn(0.0, [s.offset for s in r.slices])
        # the flow kept: every sample in the air has one, those in the cube none
        self.assertIsNotNone(r.flow)
        self.assertEqual(len(r.flow.lattices), 2)
        for lat in r.flow.lattices:
            box = 1.0
            for i in range(3):
                box *= lat.spacing * (lat.counts[i] - 1)
            self.assertAlmostEqual(1.0 - lat.coverage(), 1000.0 / box, delta=0.02)
        # upstream the air slows towards the cube's face, behind it comes back
        far, near = r.flow.sample(-14.0, 0.0, 0.0), r.flow.sample(-7.0, 0.0, 0.0)
        self.assertAlmostEqual(far[0], 20.0, delta=4.0)
        self.assertLess(near[0], far[0] - 3.0)
        self.assertGreater(near[3], far[3])  # and its pressure rises
        self.assertLess(r.flow.sample(7.0, 0.0, 0.0)[0], 0.0)
        size = sum(os.path.getsize(os.path.join(CUBE, "results", n)) for n in os.listdir(os.path.join(CUBE, "results")))
        self.assertLess(size, 4e6)


if __name__ == "__main__":
    unittest.main()
