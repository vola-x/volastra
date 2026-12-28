"""The wind tunnel against the quick engine on the showcase's flying wing
("the tunnel's neutral point against the quick one's, within ~3% MAC"): the recorded sweep
(``recordings/flying-wing-sweep``) analysed at the quick engine's weight
and centre of gravity (800 g, 174 mm behind the root's leading edge),
against the built-in lattice and, when it is installed, flow5.

They see different aircraft: the tunnel the whole part (pod, canopy,
winglets, the wing's thickness and a turbulent boundary layer), the
quick engines the wing alone as a thin surface. Measured (2026-10-16):

| | tunnel | lattice | flow5 7.54 |
|---|---|---|---|
| lift slope, per radian | 3.81 | 3.65 (x1.04) | 3.60 (x1.06) |
| neutral point, % of the mean chord | 30.5 | 27.9 (+2.6) | 27.6 (+2.9) |
| moment at zero lift | 0.0045 | 0.013 | 0.011 |
| neutral trim | -0.5°, 50 m/s | 1.9°, 23 m/s | 1.9°, 23 m/s |

The tolerances below are those, with room for the mesher's noise: the
neutral points within 4% of the mean chord (the winglets, behind and
above, put the tunnel's further back), the lift slopes within 12%, the
trims within 3 degrees (the moment at zero lift is where they differ
most: the tunnel's reflex works less through a thick, turbulent
boundary layer than a thin section's camber line says)."""

from __future__ import annotations

import os
import tempfile
import unittest

import flight_helpers
from flight_helpers import NO_FLOW5_REASON, flow5_or_none, showcase_aircraft
from helpers import RECORDINGS

from flight import sweep_store
from flight.analysis import Request, analyse
from flight.lattice import Lattice
from flight.model import Air
from flight.tunnel import agreement, analyse_sweep

SWEEP = os.path.join(RECORDINGS, "flying-wing-sweep", "results")
NP_APART = 4.0  # % of the mean chord, the tunnel's behind
SLOPE = (0.95, 1.12)  # the tunnel's lift slope over the quick engine's
TRIM_APART = 3.0  # degrees


@unittest.skipUnless(os.path.isdir(SWEEP), "the sweep's recording is not there (recordings/flying-wing-sweep)")
class TunnelAgainstQuick(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.aircraft = showcase_aircraft()
        cls.sweep = sweep_store.load(SWEEP)
        cls.tmp = tempfile.TemporaryDirectory(prefix="cad-flight-")
        cls.quick = analyse(Lattice(), cls.aircraft, Request(stability=False), cls.tmp.name)
        cls.tunnel = analyse_sweep(cls.sweep, cls.aircraft.mass, Air(), pitch=cls.quick.control_power["pitch"])

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def check(self, quick):
        got = agreement(self.tunnel, quick)
        self.assertGreater(got["neutral_point"], 0.0)
        self.assertLess(got["neutral_point"], NP_APART)
        self.assertGreater(got["lift_slope"], SLOPE[0])
        self.assertLess(got["lift_slope"], SLOPE[1])
        self.assertLess(abs(got["trim_angle"]), TRIM_APART)
        return got

    def test_with_the_built_in_lattice(self):
        got = self.check(self.quick)
        self.assertAlmostEqual(got["neutral_point"], 2.6, delta=0.5)

    @unittest.skipIf(flow5_or_none() is None, NO_FLOW5_REASON)
    def test_with_flow5(self):
        flow5 = flow5_or_none()
        with tempfile.TemporaryDirectory(prefix="cad-flight-") as tmp:
            quick = analyse(flow5, self.aircraft, Request(stability=False), tmp)
        got = self.check(quick)
        self.assertAlmostEqual(got["neutral_point"], 2.9, delta=0.5)

    def test_the_tunnel_against_the_research(self):
        """§3's estimates for the showcase at 800 g: stall at 8.5-9.7 m/s
        (CL max 0.9-0.7), best glide about 1 : 11 with the pod (the
        research's illustration), the neutral point near 27.5%."""
        t = self.tunnel
        f = t.flight
        self.assertAlmostEqual(t.lift_slope, 3.8, delta=0.2)
        self.assertAlmostEqual(f.reference.percent_mac(f.neutral_point), 30.5, delta=1.0)
        self.assertAlmostEqual(t.zero_lift_angle, -0.9, delta=0.3)  # the research: about -0.9
        self.assertFalse(t.stall.peaked)  # still rising at 12°: a lower bound on CL max
        self.assertGreater(t.stall.CL, 0.7)
        self.assertLess(t.stall.speed, 9.7)
        self.assertGreater(t.stall.speed, 8.0)
        ratio = f.best_glide.CL / f.best_glide.CD
        self.assertAlmostEqual(ratio, 11.3, delta=1.0)
        self.assertAlmostEqual(f.best_glide.speed, 13.2, delta=1.0)
        sink = f.least_sink.speed * f.least_sink.CD / f.least_sink.CL
        self.assertAlmostEqual(sink, 1.08, delta=0.1)
        # trimming at 12 m/s takes the elevons up, more than the quick engine says
        cruise = analyse_sweep(self.sweep, self.aircraft.mass, Air(),
                               pitch=self.quick.control_power["pitch"], speed=12.0).flight.cruise
        self.assertLess(cruise.pitch, -4.5)
        self.assertGreater(cruise.pitch, -12.0)


def neutral_point_over(points, ref, cg_x, lo, hi):
    """A polar's neutral point (% of the mean chord) from its points
    between ``lo`` and ``hi`` degrees."""
    from flight.analysis import neutral_point

    return ref.percent_mac(neutral_point([p for p in points if lo <= p.alpha <= hi], ref, cg_x))


@unittest.skipUnless(os.path.isdir(SWEEP), "the sweep's recording is not there (recordings/flying-wing-sweep)")
class WithTheWinglets(unittest.TestCase):
    """The quick engines with the showcase's winglets
    against the same tunnel. Now the quick engines' neutral point is the
    one further back: 34.1% of the mean chord on the lattice, 33.8% on
    AVL, 33.5% on flow5, against the tunnel's 30.5%:

    - the tunnel's moment curve bends: its local static margin is 14.5%
      between 0 and 4 degrees, 10% between 6 and 8, 5% between 8 and 10
      (its boundary layer, at the tips' Reynolds numbers of 1e5); its 30.5%
      is a fit from -4 to 10 degrees, and over 0 to 4 it is 32.1%;
    - the pod, which the engines leave out, is the rest: the forces on
      each body show the wing outside it and the winglets lifting as the
      lattice's do (test_flight_fins) and the pod lifting less than the
      wing it hides, so it pulls the neutral point forward by a moment:
      slender-body theory's for a pod of its volume is worth 1.4 to 2%
      of the mean chord in free air, more in the wing's upwash.

    So the tunnel's neutral point over its straightest angles is within
    2.5% of the chord of the quick engines', 2 to 4.5% ahead over all of
    them; its lift slope 0.88 to 1.0 times theirs (it bends, they do not;
    with the pod's lift); its trims within 3 degrees of theirs, and the
    elevons to trim at 12 m/s within 3 degrees."""

    @classmethod
    def setUpClass(cls):
        cls.aircraft = showcase_aircraft(winglets=True)
        cls.sweep = sweep_store.load(SWEEP)
        cls.tmp = tempfile.TemporaryDirectory(prefix="cad-flight-")
        cls.quick = analyse(Lattice(), cls.aircraft, Request(speed=12.0, stability=False), cls.tmp.name)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def check(self, quick):
        tunnel = analyse_sweep(self.sweep, self.aircraft.mass, Air(), pitch=quick.control_power["pitch"], speed=12.0)
        got = agreement(tunnel, quick)
        self.assertGreater(got["neutral_point"], -4.5)
        self.assertLess(got["neutral_point"], -2.0)
        ref = quick.reference
        straight = neutral_point_over(self.sweep.points, ref, self.aircraft.mass.cg[0], 0.0, 4.0)
        self.assertAlmostEqual(straight, 32.1, delta=0.2)
        self.assertAlmostEqual(straight, ref.percent_mac(quick.neutral_point), delta=2.5)
        self.assertGreater(got["lift_slope"], 0.88)
        self.assertLess(got["lift_slope"], 1.0)
        self.assertLess(abs(got["trim_angle"]), TRIM_APART)
        self.assertAlmostEqual(tunnel.flight.cruise.pitch, quick.cruise.pitch, delta=3.0)
        return got

    def test_with_the_built_in_lattice(self):
        got = self.check(self.quick)
        self.assertAlmostEqual(got["neutral_point"], -3.5, delta=0.5)

    @unittest.skipIf(flow5_or_none() is None, NO_FLOW5_REASON)
    def test_with_flow5(self):
        flow5 = flow5_or_none()
        with tempfile.TemporaryDirectory(prefix="cad-flight-") as tmp:
            quick = analyse(flow5, self.aircraft, Request(speed=12.0, stability=False), tmp)
        got = self.check(quick)
        self.assertAlmostEqual(got["neutral_point"], -3.0, delta=0.5)


if __name__ == "__main__":
    unittest.main()
