"""The part's frames, its frontal area and length, and its OBJ."""

from __future__ import annotations

import math
import os
import tempfile
import time
import unittest
from array import array

from helpers import sphere_mesh, subdivided_box

from flow.geometry import (
    DIRECTIONS,
    Frame,
    PartMesh,
    box_mesh,
    frontal_area,
    length_along,
    write_obj,
)


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


class FrontalArea(unittest.TestCase):
    def test_cube_is_exact(self):
        cube = box_mesh([-5, -5, -5], [5, 5, 5])
        for d in DIRECTIONS:
            self.assertAlmostEqual(frontal_area(cube, d), 100.0, delta=1e-6, msg=d)

    def test_box_per_direction(self):
        box = box_mesh([0, 0, 0], [10, 20, 30])
        self.assertAlmostEqual(frontal_area(box, "+x"), 600.0, delta=600 * 0.002)
        self.assertAlmostEqual(frontal_area(box, "-x"), 600.0, delta=600 * 0.002)
        self.assertAlmostEqual(frontal_area(box, "+y"), 300.0, delta=300 * 0.002)
        self.assertAlmostEqual(frontal_area(box, "-y"), 300.0, delta=300 * 0.002)

    def test_union_not_sum(self):
        # Two bodies one behind the other: the second hides behind the first.
        a = box_mesh([0, 0, 0], [10, 10, 10])
        b = box_mesh([20, 2, 2], [30, 8, 8])
        mesh = PartMesh(
            array("f", list(a.positions) + list(b.positions)),
            array("I", list(a.triangles) + [i + 8 for i in b.triangles]),
            [0] * 12 + [1] * 12,
            ["A", "B"],
        )
        self.assertAlmostEqual(frontal_area(mesh, "+x"), 100.0, delta=0.2)
        # side on, they do not overlap
        self.assertAlmostEqual(frontal_area(mesh, "+y"), 100.0 + 60.0, delta=0.5)

    def test_oblique_edges(self):
        # A cube turned 45 degrees about the flow axis shows a diamond of
        # the same area: the raster's error on slanted edges.
        s = 10.0
        cube = box_mesh([-s / 2] * 3, [s / 2] * 3)
        c, sn = math.cos(math.pi / 4), math.sin(math.pi / 4)
        p = list(cube.positions)
        for i in range(0, len(p), 3):
            y, z = p[i + 1], p[i + 2]
            p[i + 1], p[i + 2] = c * y - sn * z, sn * y + c * z
        turned = PartMesh(array("f", p), cube.triangles, cube.body_of_triangle, cube.bodies)
        self.assertAlmostEqual(frontal_area(turned, "+x"), s * s, delta=s * s * 0.005)

    def test_sphere(self):
        r = 50.0
        sphere = sphere_mesh(r, 96, 48)
        # The tessellated silhouette is a 96-gon inside the circle: its area
        # is pi r^2 sin(2 pi / 96) 96 / (2 pi), 0.07% under pi r^2.
        polygon = 0.5 * 96 * r * r * math.sin(2 * math.pi / 96)
        area = frontal_area(sphere, "+x")
        self.assertAlmostEqual(area, polygon, delta=polygon * 0.003)
        self.assertAlmostEqual(area, math.pi * r * r, delta=math.pi * r * r * 0.01)

    def test_fast_enough_for_200k_triangles(self):
        sphere = sphere_mesh(400.0, 450, 225)  # ~202k triangles
        self.assertGreater(sphere.triangle_count, 200000)
        t = time.monotonic()
        area = frontal_area(sphere, "+y")
        took = time.monotonic() - t
        self.assertAlmostEqual(area, math.pi * 400.0 ** 2, delta=math.pi * 400.0 ** 2 * 0.005)
        self.assertLess(took, 10.0, "frontal area of 200k triangles took %.1f s" % took)


class LengthAlong(unittest.TestCase):
    def test_box(self):
        box = box_mesh([0, 0, 0], [10, 20, 30])
        self.assertEqual(length_along(box, "+x"), 10.0)
        self.assertEqual(length_along(box, "-x"), 10.0)
        self.assertEqual(length_along(box, "+y"), 20.0)
        self.assertEqual(length_along(box, "-y"), 20.0)


class Frames(unittest.TestCase):
    def test_flow_is_canonical_x(self):
        for d in DIRECTIONS:
            f = Frame(d)
            axis = {"+x": (1, 0, 0), "-x": (-1, 0, 0), "+y": (0, 1, 0), "-y": (0, -1, 0)}[d]
            self.assertEqual(f.vector_to_canonical(axis), (1, 0, 0), d)
            self.assertEqual(tuple(f.drag_axis), axis, d)

    def test_side_is_drag_cross_up(self):
        for d in DIRECTIONS:
            f = Frame(d)
            self.assertEqual(tuple(f.side_axis), cross(f.drag_axis, (0, 0, 1)), d)
        # to the right looking downstream: air along +x, right is -y
        self.assertEqual(tuple(Frame("+x").side_axis), (0, -1, 0))
        self.assertEqual(tuple(Frame("+y").side_axis), (1, 0, 0))

    def test_round_trip_is_exact(self):
        pts = array("d", [1.5, -2.25, 3.0, 0.0, 7.0, -1.0])
        for d in DIRECTIONS:
            f = Frame(d)
            back = f.points_to_part(f.points_to_canonical(pts))
            self.assertEqual(list(back), [float(v) for v in array("f", pts)], d)

    def test_metres_to_millimetres(self):
        f = Frame("+y")
        # canonical +X (the flow) is the part's +y
        self.assertEqual(list(f.points_to_part([1.0, 0.0, 0.5], 1000.0)), [0.0, 1000.0, 500.0])
        f = Frame("-x")
        self.assertEqual(list(f.points_to_part([1.0, 2.0, 0.0], 1000.0)), [-1000.0, -2000.0, 0.0])

    def test_rotation_keeps_handedness(self):
        for d in DIRECTIONS:
            f = Frame(d)
            x = f.vector_to_canonical((1, 0, 0))
            y = f.vector_to_canonical((0, 1, 0))
            self.assertEqual(cross(x, y), (0, 0, 1), d)

    def test_unknown_direction(self):
        with self.assertRaises(ValueError):
            Frame("+z")


class Obj(unittest.TestCase):
    def test_one_group_per_body_in_metres(self):
        a = box_mesh([0, 0, 0], [10, 10, 10])
        b = box_mesh([20, 0, 0], [30, 10, 10])
        mesh = PartMesh(
            array("f", list(a.positions) + list(b.positions) + [99, 99, 99]),  # one unused vertex
            array("I", list(a.triangles) + [i + 8 for i in b.triangles]),
            [0] * 12 + [1] * 12,
            ["Wing", "Pod"],
        )
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "part.obj")
            written = write_obj(mesh, path, Frame("+y"))
            self.assertEqual(written, [0, 1])
            with open(path) as f:
                lines = f.read().splitlines()
        groups = [l for l in lines if l.startswith("g ")]
        self.assertEqual(groups, ["g body0", "g body1"])
        verts = [tuple(map(float, l.split()[1:])) for l in lines if l.startswith("v ")]
        self.assertEqual(len(verts), 16)  # the unused one is not written
        faces = [l for l in lines if l.startswith("f ")]
        self.assertEqual(len(faces), 24)
        # +y flow: the part's x (0..30 mm) becomes canonical -Y, metres
        ys = [v[1] for v in verts]
        self.assertAlmostEqual(min(ys), -0.030)
        self.assertAlmostEqual(max(ys), 0.0)
        xs = [v[0] for v in verts]
        self.assertAlmostEqual(min(xs), 0.0)
        self.assertAlmostEqual(max(xs), 0.010)

    def test_repeated_points_are_welded_within_a_body(self):
        # each face its own four points, as a CAD tessellation gives them
        box = subdivided_box([0, 0, 0], [10, 10, 10], 1)
        pos = []
        tris = []
        for t in range(box.triangle_count):
            for k in range(3):
                v = box.triangles[3 * t + k]
                pos.extend(box.positions[3 * v : 3 * v + 3])
                tris.append(len(pos) // 3 - 1)
        two = PartMesh(
            array("f", pos + [p + (10.0 if i % 3 == 0 else 0.0) for i, p in enumerate(pos)]),
            array("I", tris + [i + len(pos) // 3 for i in tris]),
            [0] * 12 + [1] * 12,
            ["Left", "Right"],  # touching along x = 10
        )
        self.assertEqual(two.vertex_count, 72)
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "part.obj")
            write_obj(two, path, Frame("+x"))
            with open(path) as f:
                lines = f.read().splitlines()
        verts = [l for l in lines if l.startswith("v ")]
        self.assertEqual(len(verts), 16)  # 8 corners a body, not welded across
        self.assertEqual(len([l for l in lines if l.startswith("f ")]), 24)

    def test_subdivided_box_is_closed(self):
        box = subdivided_box([0, 0, 0], [10, 10, 10], 4)
        self.assertEqual(box.triangle_count, 6 * 2 * 16)
        self.assertEqual(box.vertex_count, 6 * 16 + 2)  # 98 points on a 4x4x4 box
        box.check()


if __name__ == "__main__":
    unittest.main()
