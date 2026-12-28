"""Where streamlines start (``flow.seeds``)."""

from __future__ import annotations

import math
import unittest

import helpers  # noqa: F401

from flow import box_mesh
from flow.seeds import default_box, default_rake, near_part, on_rake


def distance_to_box(p, lo, hi):
    """How far a point outside a box is from it (0 inside)."""
    d = [max(lo[i] - p[i], 0.0, p[i] - hi[i]) for i in range(3)]
    return math.sqrt(sum(v * v for v in d))


class NearThePart(unittest.TestCase):
    def setUp(self):
        self.cube = box_mesh([-50, -50, -50], [50, 50, 50])

    def test_about_the_count_off_the_surface_evenly(self):
        pts = near_part(self.cube, 100, (2.0, 6.0))
        self.assertTrue(85 <= len(pts) <= 100, len(pts))
        for p in pts:
            # outside the cube (its triangles face out), 2 to 6 mm off
            self.assertTrue(2.0 - 1e-6 <= distance_to_box(p, [-50] * 3, [50] * 3) <= 6.0 + 1e-6, p)
        # every face gets its share (an even spread by area: about 16 each)
        for axis in range(3):
            for sign in (-1, 1):
                n = sum(1 for p in pts if sign * p[axis] > 50.0)
                self.assertTrue(8 <= n <= 26, (axis, sign, n))
        # none closer to another than the spread allows
        least = min(math.dist(a, b) for i, a in enumerate(pts) for b in pts[i + 1:])
        self.assertGreater(least, 5.0)

    def test_the_same_part_gives_the_same_seeds(self):
        self.assertEqual(near_part(self.cube, 40, (1.0, 3.0)), near_part(self.cube, 40, (1.0, 3.0)))

    def test_only_inside_the_box(self):
        box = ([-60, -60, 40], [60, 60, 60])  # round the top face only
        pts = near_part(self.cube, 50, (2.0, 2.0), box)
        self.assertTrue(pts)
        self.assertTrue(all(abs(p[2] - 52.0) < 1e-6 for p in pts))

    def test_a_point_not_in_the_air_goes_the_other_way_or_not_at_all(self):
        # a mesh wound inwards: the air is outside all the same
        inward = box_mesh([-50, -50, -50], [50, 50, 50])
        t = list(inward.triangles)
        for i in range(0, len(t), 3):
            t[i + 1], t[i + 2] = t[i + 2], t[i + 1]
        inward.triangles = t

        def outside(p):
            return distance_to_box(p, [-50] * 3, [50] * 3) > 0.0

        pts = near_part(inward, 30, (3.0, 3.0), in_air=outside)
        self.assertTrue(pts)
        self.assertTrue(all(outside(p) for p in pts))
        self.assertEqual(near_part(self.cube, 30, (3.0, 3.0), in_air=lambda p: False), [])


class Defaults(unittest.TestCase):
    def test_the_box_holds_the_part(self):
        lo, hi = default_box(box_mesh([0, 0, 0], [200, 100, 50]))
        self.assertEqual(lo, [-10.0, -10.0, -10.0])
        self.assertEqual(hi, [210.0, 110.0, 60.0])

    def test_the_rake_crosses_the_flow_upstream_at_mid_height(self):
        wing = box_mesh([-450, -150, -10], [450, 150, 30])
        a, b = default_rake(wing, (0.0, 1.0, 0.0))  # air from the front: along +y
        self.assertEqual(a[1], b[1])
        self.assertLess(a[1], -150.0)  # upstream of the front
        self.assertEqual((a[2], b[2]), (10.0, 10.0))
        self.assertLess(a[0], -450.0)
        self.assertGreater(b[0], 450.0)
        a, b = default_rake(wing, (-1.0, 0.0, 0.0))  # from the right
        self.assertEqual(a[0], b[0])
        self.assertGreater(a[0], 450.0)
        self.assertLess(a[1], -150.0)

    def test_along_a_rake(self):
        pts = on_rake([0, 0, 0], [90, 0, 9], 10)
        self.assertEqual(len(pts), 10)
        self.assertEqual(pts[0], (0.0, 0.0, 0.0))
        self.assertEqual(pts[-1], (90.0, 0.0, 9.0))
        self.assertAlmostEqual(pts[1][0], 10.0)
        self.assertEqual(on_rake([0, 0, 0], [2, 2, 2], 1), [(1.0, 1.0, 1.0)])


if __name__ == "__main__":
    unittest.main()
