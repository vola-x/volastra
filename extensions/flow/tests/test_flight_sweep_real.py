"""The real thing: a rectangular wing (240 x 600 mm, NACA 0012, aspect
ratio 2.5) in OpenFOAM's tunnel at 0, 4 and 8 degrees on one mesh, the
air turned, against the quick engine's lattice on the same wing.


Expected: no lift at 0° (a symmetric section); the lift slope near the
lattice's (thin-wing theory: the tunnel's thick, viscous section and
rounded tips give a little less); the neutral point near the lattice's,
a little behind a quarter of the chord. Measured (2026-10-16, Coarse, 4
ranks, 245k cells, 94 s): CL 0.003, 0.212, 0.416 and CD 0.011, 0.018,
0.042 at 0, 4, 8°; the lift slope 2.96 per radian, the lattice's times
1.02 (Helmbold's formula 3.02); the neutral point at 22.8% of the chord,
the lattice's +0.7. Before the cells were counted from the chord
(``flight_layout``) this wing lifted at 0°: CL 0.092.

Slow (two to three minutes on 4 ranks, iterations capped): skipped
when OpenFOAM is not installed or another case is running (one at a
time), as ``test_end_to_end``.
"""

from __future__ import annotations

import json
import math
import os
import shutil
import sys
import tempfile
import threading
import time
import unittest

import flight_helpers
from flight_helpers import rectangular_wing, wing_mesh
from helpers import NO_FOAM_REASON, busy_reason, foam_or_none
from test_run import FORBIDDEN

from flight.analysis import Request, analyse
from flight.lattice import Lattice
from flight.model import Air, MassProperties
from flight.planform import reference
from flight.sweep import SweepRun, SweepSetup
from flight.tunnel import agreement, analyse_sweep
from flow import case_folder

FOAM = foam_or_none()
CHORD, SPAN = 0.24, 0.6
ANGLES = [0.0, 4.0, 8.0]


@unittest.skipIf(FOAM is None, NO_FOAM_REASON)
class RectangularWing(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        busy = busy_reason()
        if busy:
            raise unittest.SkipTest(busy)
        cls.tmp = tempfile.TemporaryDirectory()
        cls.aircraft = rectangular_wing(aspect=SPAN / CHORD, chord=CHORD)
        cls.aircraft.mass = MassProperties(1.0, (0.25 * CHORD, 0.0, 0.0))
        ref = reference(cls.aircraft)
        cls.setup = SweepSetup(
            speed=20.0, direction="+x", reference=ref, cg=(0.25 * CHORD, 0.0, 0.0), angles=ANGLES,
            mesh="coarse", first_iterations=400, restart_iterations=200,
        )
        cls.events = []
        cls.case = case_folder(os.path.join(cls.tmp.name, "case"), "test-flight-sweep")
        start = time.monotonic()
        try:
            cls.sweep = SweepRun(FOAM, cls.setup, wing_mesh(CHORD * 1000.0, SPAN * 1000.0), cls.case,
                                 cls.events.append, threading.Event()).run()
        except Exception:
            cls.tmp.cleanup()
            shutil.rmtree(cls.case, ignore_errors=True)
            raise
        cls.seconds = time.monotonic() - start
        cls.tunnel = analyse_sweep(cls.sweep, cls.aircraft.mass, Air())
        with tempfile.TemporaryDirectory() as tmp:
            cls.quick = analyse(Lattice(), cls.aircraft, Request(alphas=ANGLES, level=False, speed=20.0,
                                                                  viscous=False, stability=False), tmp)
        cls.agree = agreement(cls.tunnel, cls.quick)
        sw = cls.sweep
        sys.stderr.write(
            "\n[flight] rectangular wing A %.1f, Coarse: %s; lift slope %.3f /rad (lattice x%.3f), "
            "neutral point %.1f%% MAC (lattice %+.2f), %d cells, %s, %.0f s %s\n"
            % (SPAN / CHORD,
               ", ".join("%g°: CL %.4f CD %.4f Cm %.4f" % (p.alpha, p.CL, p.CD, p.Cm) for p in sw.points),
               cls.tunnel.lift_slope, cls.agree["lift_slope"],
               ref.percent_mac(cls.tunnel.flight.neutral_point), cls.agree["neutral_point"],
               sw.cells, [(r["iterations"], r["converged"]) for r in sw.runs], cls.seconds,
               json.dumps(sw.engine.get("seconds", {})))
        )

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()
        shutil.rmtree(cls.case, ignore_errors=True)

    def test_no_lift_at_zero_on_a_symmetric_section(self):
        p0 = self.sweep.points[0]
        self.assertEqual(p0.alpha, 0.0)
        self.assertLess(abs(p0.CL), 0.02)
        self.assertLess(abs(p0.Cm), 0.01)  # about the quarter chord

    def test_lift_slope_against_the_lattice(self):
        # thin-wing theory over a thick, viscous section: a little less
        self.assertGreater(self.agree["lift_slope"], 0.85)
        self.assertLess(self.agree["lift_slope"], 1.08)

    def test_neutral_point_against_the_lattice(self):
        # % of the chord, the tunnel's minus the lattice's
        self.assertLess(abs(self.agree["neutral_point"]), 4.0)
        np_pct = self.tunnel.flight.reference.percent_mac(self.tunnel.flight.neutral_point)
        self.assertGreater(np_pct, 20.0)
        self.assertLess(np_pct, 32.0)

    def test_drag_rises_with_lift(self):
        cds = [p.CD for p in self.sweep.points]
        self.assertEqual(cds, sorted(cds))
        self.assertGreater(cds[0], 0.008)  # turbulent friction on both sides, and the tips
        self.assertLess(cds[0], 0.03)

    def test_each_angle_keeps_the_flow_turned(self):
        for p, res in zip(self.sweep.points, self.sweep.angles):
            self.assertGreater(res.surface.count, 500)
            self.assertIsNotNone(res.flow)
            lo, hi = res.flow.bounds()
            got = res.flow.sample(lo[0] + 0.05 * (hi[0] - lo[0]), 0.0, 0.0)
            self.assertIsNotNone(got)
            self.assertAlmostEqual(math.degrees(math.atan2(got[2], got[0])), p.alpha, delta=0.5)

    def test_a_run_of_minutes_in_plain_words(self):
        self.assertLess(self.sweep.cells, 600000)
        self.assertLess(self.seconds, 900)
        self.assertEqual([e["angle"] for e in self.events if e["kind"] == "angle"], ANGLES)
        for e in self.events:
            if e["kind"] == "stage":
                self.assertIsNone(FORBIDDEN.search(e["message"]), e["message"])
        fractions = [e["fraction"] for e in self.events if "fraction" in e]
        self.assertEqual(fractions, sorted(fractions))
        json.dumps(self.events, allow_nan=False)


if __name__ == "__main__":
    unittest.main()
