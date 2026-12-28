"""The real thing: a cube in OpenFOAM's wind tunnel, against the drag
coefficient measured for it.

A cube face-on to the flow has Cd = 1.05 (Hoerner, Fluid-Dynamic Drag,
1965; sharp edges fix where the flow separates, so it barely depends on
the Reynolds number above ~1e4). Here: a 100 mm cube in free
air at 20 m/s, Re = 1.3e5 on its side, the Coarse mesh.

Tolerance +-15%: Coarse is ~130k cells, 32 cells along an edge (64 at
the edges themselves), wall functions, steady RANS. Measured
(2026-10-16, 4 ranks): Coarse 1.109 (127k cells, settled at 675
iterations, 56 s), 1.114 (127k cells, 800 iterations); Medium 1.096 (692k
cells, settled at 850, 379 s). That is +4 to +6%; +-15% leaves room for
the mesher's run-to-run noise without letting a broken case through.

Slow (one to two minutes on the engine's default 4 ranks, iterations
capped at 800): skipped when OpenFOAM is not installed or another case is
running (one at a time).
"""

from __future__ import annotations

import json
import os
import re
import shutil
import sys
import tempfile
import threading
import time
import unittest

from helpers import NO_FOAM_REASON, busy_reason, foam_or_none

from flow import Run, Setup, box_mesh, case_folder, frontal_area, length_along, map_to_vertices
from flow.field import encode, trace
from flow.geometry import PartMesh

FOAM = foam_or_none()
HOERNER_CUBE_CD = 1.05
TOLERANCE = 0.15
# The Coarse level runs to 800 iterations; on the cube the coefficients
# settle by 600-750 (SIMPLE), so 800 bounds the test at a few minutes on 4 ranks.
MAX_ITERATIONS = 800
FORBIDDEN = re.compile(
    r"snappy|simpleFoam|blockMesh|potentialFoam|decomposePar|surfaceFeature|mpirun|\bpatch|dict\b|Dict|foam",
    re.I,
)


@unittest.skipIf(FOAM is None, NO_FOAM_REASON)
class CubeDrag(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        busy = busy_reason()
        if busy:
            raise unittest.SkipTest(busy)
        cls.tmp = tempfile.TemporaryDirectory()
        cls.mesh = box_mesh([-50, -50, -50], [50, 50, 50])
        cls.setup = Setup(
            speed=20.0,
            direction="+x",
            fluid="air",
            ground=False,
            mesh="coarse",
            ref_area=frontal_area(cls.mesh, "+x") * 1e-6,
            ref_length=length_along(cls.mesh, "+x") * 1e-3,
        )
        cls.events = []
        start = time.monotonic()

        def on_event(e):
            cls.events.append((time.monotonic() - start, e))

        # the study folder as the app's: in Application Support, whose
        # space OpenFOAM refuses
        cls.case = case_folder(os.path.join(cls.tmp.name, "Application Support", "case"), "test-cube")
        try:
            cls.results = Run(
                FOAM,
                cls.setup,
                cls.mesh,
                cls.case,
                on_event,
                threading.Event(),
                max_iterations=MAX_ITERATIONS,
            ).run()
        except Exception:
            cls.tmp.cleanup()
            shutil.rmtree(cls.case, ignore_errors=True)
            raise
        r = cls.results
        sys.stderr.write(
            "\n[flow] cube 100 mm, Coarse: Cd %.3f (Hoerner %.2f, %+.1f%%), Cl %.3f, Cs %.3f, "
            "%d cells, %d iterations, converged %s, %.0f s %s\n"
            % (
                r.coefficients["Cd"],
                HOERNER_CUBE_CD,
                100.0 * (r.coefficients["Cd"] / HOERNER_CUBE_CD - 1.0),
                r.coefficients["Cl"],
                r.coefficients["Cs"],
                r.cells,
                r.iterations,
                r.converged,
                r.elapsed,
                json.dumps(r.engine.get("seconds", {})),
            )
        )

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()
        shutil.rmtree(cls.case, ignore_errors=True)

    def test_drag_coefficient(self):
        r = self.results
        cd = r.coefficients["Cd"]
        # the measurement, for the log
        print(
            "\ncube: Cd %.3f against %.2f (%+.1f%%), Re %.3g, %d cells, %d iterations, %.0f s"
            % (cd, HOERNER_CUBE_CD, 100 * (cd / HOERNER_CUBE_CD - 1), r.reynolds, r.cells,
               r.iterations, r.elapsed),
            file=sys.stderr,
        )
        self.assertAlmostEqual(cd, HOERNER_CUBE_CD, delta=TOLERANCE * HOERNER_CUBE_CD)

    def test_symmetric_flow_has_little_lift_or_side_force(self):
        cd = self.results.coefficients["Cd"]
        self.assertLess(abs(self.results.coefficients["Cl"]), 0.1 * cd)
        self.assertLess(abs(self.results.coefficients["Cs"]), 0.1 * cd)

    def test_forces_in_newtons(self):
        r = self.results
        q = 0.5 * 1.225 * 20.0 ** 2
        self.assertAlmostEqual(r.forces["drag"], r.coefficients["Cd"] * q * 0.01, places=9)
        self.assertAlmostEqual(r.reynolds, 20.0 * 0.1 / 1.5e-5)
        self.assertEqual(len(r.by_body), 1)
        self.assertEqual(r.by_body[0]["body"], "Boss-Extrude1")
        self.assertAlmostEqual(r.by_body[0]["drag"], r.forces["drag"], delta=0.01 * r.forces["drag"])

    def test_a_run_of_minutes(self):
        self.assertGreater(self.results.cells, 50000)
        self.assertLess(self.results.cells, 400000)
        self.assertLessEqual(self.results.iterations, MAX_ITERATIONS + 2)
        self.assertLess(self.results.elapsed, 600)

    def test_events(self):
        kinds = [e["kind"] for _, e in self.events]
        self.assertIn("mesh", kinds)
        self.assertGreater(kinds.count("iteration"), 10)
        json.dumps([e for _, e in self.events], allow_nan=False)
        fractions = [e["fraction"] for _, e in self.events if "fraction" in e and e["kind"] == "stage"]
        self.assertEqual(fractions, sorted(fractions))
        self.assertEqual(self.events[-1][1], {"kind": "stage", "stage": "sample", "message": "Done", "fraction": 1.0})
        stages = [e["stage"] for _, e in self.events if e["kind"] == "stage"]
        self.assertEqual(stages[0], "mesh")
        self.assertIn("solve", stages)
        for _, e in self.events:
            if e["kind"] == "stage":
                self.assertIsNone(FORBIDDEN.search(e["message"]), e["message"])
            if e["kind"] == "iteration":
                self.assertEqual(set(e["residuals"]), {"Ux", "Uy", "Uz", "p", "k", "omega"})
                self.assertEqual(set(e["coefficients"]), {"Cd", "Cl", "Cs"})
                self.assertTrue(0.3 <= e["fraction"] <= 0.95)
        # throttled to ten a second
        times = [t for t, e in self.events if e["kind"] == "iteration"]
        if len(times) > 20:
            self.assertLess(len(times) / max(times[-1] - times[0], 1e-3), 12.0)

    def test_pressure_on_the_part(self):
        r = self.results
        self.assertGreater(r.surface.count, 1000)
        cp = map_to_vertices(r.surface, self.mesh)
        front = [cp[v] for v in range(8) if self.mesh.positions[3 * v] < 0]
        back = [cp[v] for v in range(8) if self.mesh.positions[3 * v] > 0]
        # a vertex is a corner: the front corners are past the peak, but positive
        # pressure is on the front face and suction on the base
        centre = PartMesh([-50.0, 0.0, 0.0], [], [], [])
        c = map_to_vertices(r.surface, centre)
        self.assertGreater(c[0], 0.8)  # the stagnation point
        # suction on the base, averaged over its samples: one point's
        # value moves with the mesher's run-to-run noise (-0.08 to -0.2
        # seen at the base's centre)
        sp = r.surface.positions
        base = [r.surface.cp[i] for i in range(r.surface.count) if sp[3 * i] > 49.0]
        self.assertGreater(len(base), 50)
        self.assertLess(sum(base) / len(base), -0.05)
        self.assertLess(max(back), 0.0)
        self.assertTrue(front)

    def test_slices(self):
        r = self.results
        self.assertEqual(len(r.slices), 11)
        offsets = [s.offset for s in r.slices]
        self.assertEqual(offsets, sorted(offsets))
        self.assertAlmostEqual(offsets[5], 0.0, places=6)
        for s in r.slices:
            self.assertGreater(len(s.triangles), 300)
            self.assertTrue(max(s.speed) > 20.0)  # the air speeds up round the cube
        self.assertEqual(r.tunnel["min"][0] < -50.0 < 50.0 < r.tunnel["max"][0], True)

    def test_the_flow_kept_traces_lines_round_the_cube(self):
        """The run keeps the flow round the cube: a
        sample in nearly every lattice point in the air, none in the cube,
        and streamlines traced in it go round the cube, never through it,
        and come back behind it (the wake turns over)."""
        r = self.results
        self.assertIsNotNone(r.flow)
        near = r.flow.lattices[0]
        box = 1.0
        for i in range(3):
            box *= near.spacing * (near.counts[i] - 1)
        self.assertAlmostEqual(1.0 - near.coverage(), 1e6 / box, delta=0.02)
        lines = trace(r.flow, [(-80.0, y, z) for y in (-30.0, 0.0, 30.0) for z in (-30.0, 3.0, 30.0)])
        self.assertEqual(len(lines), 9)
        past = 0
        for line in lines:
            p = line.positions
            for k in range(0, len(p), 3):
                # never more than half a sample's spacing into the cube
                inside = max(abs(p[k]), abs(p[k + 1]), abs(p[k + 2])) < 50.0 - 0.5 * near.spacing
                self.assertFalse(inside, (p[k], p[k + 1], p[k + 2]))
            xs = p[0::3]
            self.assertLess(min(xs), -90.0)  # from upstream
            past += max(xs) > 50.0
        # past the cube, but for the one into its face and any caught where
        # the flow leaves the front edges
        self.assertGreaterEqual(past, 5)
        # the one on the axis meets the face and is pushed aside: its
        # pressure peaks near stagnation
        self.assertGreater(max(lines[4].cp), 0.6)
        # behind the cube the air comes back towards it
        self.assertLess(r.flow.sample(75.0, 0.0, 0.0)[0], 0.0)
        # kept compactly
        meta, blob = encode(r.flow)
        self.assertLess(len(blob), 4e6)
        sys.stderr.write("[flow] the flow kept: %d samples, %.2f MB\n"
                         % (sum(l.size for l in r.flow.lattices), len(blob) / 1e6))


if __name__ == "__main__":
    unittest.main()
