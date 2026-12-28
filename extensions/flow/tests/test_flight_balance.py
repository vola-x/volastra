"""Weight and balance (``flight.balance``): part.mass turned into
aircraft axes, the static margin's band and verdict, the centre of
gravity to aim for (Cautious, All-round, Lively), and the showcase's
against the research (the CG 162 to 185 mm behind the root's leading edge for a 15% to 5% static margin)."""

from __future__ import annotations

import json
import math
import time
import unittest

import flight_helpers
from flight_helpers import showcase_aircraft

from flight.balance import (
    AIMS,
    Balance,
    band,
    mass_properties,
    quick_balance,
    quick_neutral_point,
    root_leading_edge,
)
from flight.model import Reference
from mass import parse

# part.mass as the host sends it: the part's frame,
# mm, kg, kg m^2 with products as -integral x y dm
PART_MASS = {
    "revision": 3,
    "bodies": [],
    "mass": 0.8,
    "centre": [1.5, 4.0, 6.0],
    "inertia": [[0.030, -0.001, -0.002], [-0.001, 0.010, -0.003], [-0.002, -0.003, 0.035]],
    "unweighed": [],
}


class Mass(unittest.TestCase):
    def test_the_part_in_aircraft_axes(self):
        """Air along the part's +Y: aircraft x is the part's y, y is minus
        the part's x, z is z; so roll inertia is the part's Iyy, pitch its
        Ixx, and Ixz (integral x z dm) minus the part's yz product."""
        m = mass_properties(parse(PART_MASS), "+y")
        self.assertEqual(m.mass, 0.8)
        for got, want in zip(m.cg, (0.004, -0.0015, 0.006)):
            self.assertAlmostEqual(got, want, places=12)
        ixx, iyy, izz, ixz = m.inertia
        self.assertAlmostEqual(ixx, 0.010, places=12)
        self.assertAlmostEqual(iyy, 0.030, places=12)
        self.assertAlmostEqual(izz, 0.035, places=12)
        self.assertAlmostEqual(ixz, 0.003, places=12)
        # along +x the axes are the part's
        m = mass_properties(parse(PART_MASS), "+x")
        self.assertEqual(tuple(round(v, 12) for v in m.inertia), (0.030, 0.010, 0.035, 0.002))

    def test_typed_weight_and_cg_win(self):
        m = mass_properties(parse(PART_MASS), "+y", mass=1.2, cg=[0.0, 10.0, 0.0])
        self.assertEqual(m.mass, 1.2)
        self.assertAlmostEqual(m.cg[0], 0.010, places=12)
        self.assertAlmostEqual(m.inertia[0], 0.010 * 1.5, places=12)  # scaled with the weight

    def test_nothing_weighs(self):
        empty = parse({"revision": 1, "bodies": [], "mass": 0.0, "centre": None, "inertia": None})
        with self.assertRaises(ValueError):
            mass_properties(empty, "+y")
        m = mass_properties(empty, "+y", mass=0.5, cg=[0.0, 0.0, 0.0])
        self.assertEqual(m.inertia, (0.0, 0.0, 0.0, 0.0))


REF = Reference(0.2, 0.9, 0.2, (-0.04, 0.19, 0.0))


def balance(cg_x):
    return Balance("+y", REF, (-0.17, 0.0, 0.0), 0.02, (cg_x, 0.0, 0.004), 0.8, 3.7)


class Margin(unittest.TestCase):
    def test_margin_and_aims(self):
        b = balance(0.0)
        self.assertAlmostEqual(b.static_margin, 0.1, places=12)
        for key, label, m in AIMS:
            self.assertAlmostEqual(b.with_cg((b.cg_for(m), 0.0, 0.0)).static_margin, m, places=12)
        d = b.to_json()
        self.assertEqual([a["id"] for a in d["aims"]], ["cautious", "allround", "lively"])
        self.assertEqual([a["margin"] for a in d["aims"]], [0.15, 0.10, 0.05])
        # 0.02 - 0.15 * 0.2 = -0.01 m, 160 mm behind the root's leading edge at -0.17
        self.assertAlmostEqual(d["aims"][0]["behind_root_le"], 160.0, places=9)
        self.assertAlmostEqual(d["range"][0], 160.0, places=9)
        self.assertAlmostEqual(d["range"][1], 180.0, places=9)
        self.assertAlmostEqual(d["neutral_point"]["behind_root_le"], 190.0, places=9)
        self.assertAlmostEqual(d["neutral_point"]["mac_percent"], 30.0, places=9)
        self.assertAlmostEqual(d["cg"]["mac_percent"], 20.0, places=9)
        # points on the part (nose to -Y): the neutral point 20 mm behind the origin
        self.assertEqual([round(v, 9) for v in d["neutral_point"]["point"]], [0.0, 20.0, 4.0])
        self.assertAlmostEqual(d["wing_loading"], 40.0, places=9)  # g/dm^2
        json.dumps(d, allow_nan=False)

    def test_bands_and_verdicts(self):
        self.assertEqual([band(m) for m in (-0.01, 0.0, 0.02, 0.05, 0.1, 0.15, 0.2)],
                         ["unstable", "unstable", "low", "good", "good", "good", "high"])
        self.assertEqual(band(None), "unknown")
        self.assertEqual(balance(0.03).to_json()["band"], "unstable")
        self.assertEqual(balance(0.0).to_json()["verdict"], "Stable")

    def test_the_cg_dragged_moves_the_margin_at_once(self):
        b = balance(0.0)
        t = time.monotonic()
        for k in range(200):
            b2 = b.with_part_cg([0.0, -5.0 + 0.05 * k, 4.0])
            b2.to_json()
        self.assertLess(time.monotonic() - t, 0.5)
        self.assertAlmostEqual(b.with_part_cg([0.0, 10.0, 0.0]).static_margin, 0.05, places=12)


class Showcase(unittest.TestCase):
    """The showcase's flying wing, its neutral point from the quick
    engine's lattice: the research's prototype lattice gave 3.65-3.71 per
    radian and 27.4-28.2% of the mean chord (§3), DATCOM 3.72."""

    @classmethod
    def setUpClass(cls):
        cls.aircraft = showcase_aircraft()
        t = time.monotonic()
        cls.balance = quick_balance(cls.aircraft, "+y")
        cls.seconds = time.monotonic() - t

    def test_neutral_point_and_lift_slope(self):
        d = self.balance.to_json()
        self.assertAlmostEqual(d["lift_slope"], 3.68, delta=0.05)
        self.assertAlmostEqual(d["neutral_point"]["mac_percent"], 27.8, delta=0.6)
        self.assertAlmostEqual(d["neutral_point"]["behind_root_le"], 197.0, delta=2.0)
        self.assertLess(self.seconds, 3.0)

    def test_cg_range_against_the_research(self):
        lo, hi = self.balance.to_json()["range"]
        self.assertAlmostEqual(lo, 162.0, delta=2.0)
        self.assertAlmostEqual(hi, 185.0, delta=2.0)
        self.assertEqual(root_leading_edge(self.aircraft), (-0.17, 0.0, 0.0))
        # the mean chord bar: 234 mm, 190 mm out, its leading edge at y = -37 in the part
        mc = self.balance.to_json()["mean_chord"]
        self.assertAlmostEqual(mc["length"], 233.6, delta=0.1)
        self.assertAlmostEqual(mc["offset"], 189.7, delta=0.1)
        self.assertAlmostEqual(mc["le"][1], -37.2, delta=0.1)

    def test_the_centre_of_gravity_barely_moves_the_neutral_point(self):
        import dataclasses

        from flight.model import MassProperties

        moved = dataclasses.replace(self.aircraft, mass=MassProperties(0.8, (0.05, 0.0, 0.0)))
        np_x, _ = quick_neutral_point(moved)
        # 46 mm further back and 4 mm lower: 0.6 mm (drag and heights in the moments)
        self.assertAlmostEqual(np_x, self.balance.neutral_point, delta=0.005 * self.balance.reference.chord)


if __name__ == "__main__":
    unittest.main()
