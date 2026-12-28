"""Bodies inside another (a Flight simulation's weight-only bodies):
a box in a box is inside; boxes side by side, or one in the other's box
but not in it, are not."""

from __future__ import annotations

import os
import sys
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if ROOT not in sys.path:
    sys.path.insert(0, ROOT)

import inside  # noqa: E402


def add_box(pos, tri, owner, body, lo, hi):
    base = len(pos) // 3
    for k in range(8):
        pos.extend([hi[0] if k & 1 else lo[0], hi[1] if k & 2 else lo[1], hi[2] if k & 4 else lo[2]])
    quads = [(0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4), (2, 6, 7, 3), (0, 4, 6, 2), (1, 3, 7, 5)]
    for a, b, c, d in quads:
        tri.extend([base + a, base + b, base + c, base + a, base + c, base + d])
        owner.extend([body, body])


class InsideTests(unittest.TestCase):
    def test_a_battery_in_a_pod_is_inside_and_a_wing_beside_it_is_not(self):
        pos, tri, owner = [], [], []
        add_box(pos, tri, owner, 0, [-100, -20, -20], [100, 20, 20])  # the pod
        add_box(pos, tri, owner, 1, [-30, -10, -10], [30, 10, 10])  # the battery in it
        add_box(pos, tri, owner, 2, [-20, -500, -2], [20, 500, 2])  # the wing through it
        add_box(pos, tri, owner, 3, [120, -5, -5], [140, 5, 5])  # a pitot ahead of it
        found = inside.inside_bodies(pos, tri, owner, 4)
        self.assertEqual(found, {1: 0})

    def test_a_body_in_a_hollow_ring_box_but_not_in_it_is_not_inside(self):
        # an elevon in the wing's box but beside the wing, not in it
        pos, tri, owner = [], [], []
        add_box(pos, tri, owner, 0, [0, 0, 0], [100, 100, 10])  # the wing
        add_box(pos, tri, owner, 1, [20, 20, 12], [40, 40, 14])  # above it, out of its box
        self.assertEqual(inside.inside_bodies(pos, tri, owner, 2), {})


if __name__ == "__main__":
    unittest.main()
