"""Reading OpenFOAM's outputs (trimmed real files in fixtures/cube-case,
see fixtures/make_fixtures.py) into results in the part's frame, and
mapping the pressure onto a tessellation."""

from __future__ import annotations

import math
import os
import random
import tempfile
import time
import unittest
from array import array

from helpers import FIXTURES, sphere_mesh, subdivided_box

from flow.case import Setup
from flow.convergence import settled
from flow.geometry import Frame, PartMesh
from flow.results import (
    DatTail,
    Surface,
    coefficient_history,
    collect,
    downsample,
    map_to_vertices,
    read_dat,
    read_raw_surface,
    read_streamlines,
    read_vtk,
    residual_history,
)

CASE = os.path.join(FIXTURES, "cube-case")
SETUP = Setup(20.0, "+x", "air", False, "coarse", ref_area=0.01, ref_length=0.1)


class Tables(unittest.TestCase):
    def test_coefficients(self):
        names, rows = read_dat(os.path.join(CASE, "postProcessing", "coefficients", "0", "coefficient.dat"))
        self.assertEqual(names[:2], ["Time", "Cd"])
        self.assertIn("Cs", names)
        self.assertEqual(len(rows), 40)
        h = coefficient_history(CASE)
        self.assertEqual(h["iteration"][:3], [1, 2, 3])
        cs = names.index("Cs")
        # our side force is drag x up: OpenFOAM's +Y side force negated
        self.assertAlmostEqual(h["Cs"][0], -float(rows[0][cs]))
        self.assertAlmostEqual(h["Cd"][0], float(rows[0][1]))

    def test_residuals(self):
        r = residual_history(CASE)
        self.assertEqual(len(r["iteration"]), 40)
        for k in ("Ux", "Uy", "Uz", "p", "k", "omega"):
            self.assertEqual(len(r[k]), 40)
            self.assertTrue(all(0.0 <= v <= 1.0 for v in r[k]), k)
        self.assertAlmostEqual(r["p"][0], 1.0)  # the first pressure solve

    def test_tail_reads_complete_lines_only(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "coefficient.dat")
            tail = DatTail(path)
            self.assertEqual(tail.read(), [])
            with open(path, "w") as f:
                f.write("# Time\tCd\tCl\tCs\n1\t1.0\t0.1\t0.0\n2\t1.1")
            self.assertEqual(tail.read(), [["1", "1.0", "0.1", "0.0"]])
            self.assertEqual(tail.column("Cl"), 2)
            with open(path, "a") as f:
                f.write("\t0.2\t0.0\n")
            self.assertEqual(tail.read(), [["2", "1.1", "0.2", "0.0"]])


class Vtk(unittest.TestCase):
    def test_binary_slice(self):
        v = read_vtk(os.path.join(CASE, "postProcessing", "slices", "303", "slice5.vtk"))
        n = len(v.points) // 3
        self.assertGreater(n, 10)
        self.assertTrue(v.polygons)
        self.assertTrue(all(0 <= i < n for p in v.polygons for i in p))
        ncomp, u = v.point_data["U"]
        self.assertEqual((ncomp, len(u)), (3, 3 * n))
        # the centre plane: y = 0 everywhere, behind the cube
        self.assertTrue(all(abs(y) < 1e-5 for y in v.points[1::3]))
        self.assertTrue(all(0.04 < x < 0.2 for x in v.points[0::3]))

    def test_binary_streamlines(self):
        v = read_vtk(os.path.join(CASE, "postProcessing", "sets", "streamLines", "303", "track0.vtk"))
        self.assertEqual(len(v.lines), 3)
        lines = read_streamlines(CASE, Frame("+x"))
        self.assertEqual(len(lines), 3)
        past = 0
        for line in lines:
            xs = line.positions[0::3]
            self.assertLess(xs[0], -50.0)  # seeded upstream of the cube, mm
            self.assertGreaterEqual(max(xs), -50.0 - 1e-3)  # reaches it at least
            past += max(xs) > 50.0  # carried past it (one ends on the front face)
            self.assertTrue(all(0.0 <= s < 40.0 for s in line.speed))
            # seeded a quarter length ahead of the cube's face, where the
            # air has already slowed (this run's rake; it is further out now)
            self.assertTrue(5.0 < line.speed[0] < 21.0)
        self.assertGreaterEqual(past, 2)

    def test_ascii(self):
        text = """# vtk DataFile Version 2.0
tiny
ASCII
DATASET POLYDATA
POINTS 4 float
0 0 0 1 0 0
1 1 0 0 1 0
POLYGONS 1 5
4 0 1 2 3
POINT_DATA 4
FIELD FieldData 1
U 3 4 float
1 0 0 2 0 0 3 0 0 4 0 0
"""
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "t.vtk")
            with open(path, "w") as f:
                f.write(text)
            v = read_vtk(path)
        self.assertEqual(v.polygons, [[0, 1, 2, 3]])
        self.assertEqual(list(v.point_data["U"][1])[3:6], [2.0, 0.0, 0.0])


class Collect(unittest.TestCase):
    def results(self, direction="+x"):
        return collect(
            CASE,
            Setup(20.0, direction, "air", False, "coarse", 0.01, 0.1),
            Frame(direction),
            [(0, "Boss-Extrude1")],
            window=10,
            converged=True,
            cells=128731,
            elapsed=31.6,
            tunnel=([-0.35, -0.45, -0.45], [0.75, 0.45, 0.45]),
        )

    def test_coefficients_are_the_last_window_mean(self):
        r = self.results()
        h = coefficient_history(CASE)
        self.assertAlmostEqual(r.coefficients["Cd"], sum(h["Cd"][-10:]) / 10)
        self.assertAlmostEqual(r.coefficients["Cs"], sum(h["Cs"][-10:]) / 10)
        q = 0.5 * 1.225 * 20.0 ** 2
        self.assertAlmostEqual(r.forces["drag"], r.coefficients["Cd"] * q * 0.01)
        self.assertAlmostEqual(r.forces["side"], r.coefficients["Cs"] * q * 0.01)
        self.assertEqual(r.iterations, 40)
        self.assertEqual(r.window, 10)
        self.assertAlmostEqual(r.reynolds, 20.0 * 0.1 / 1.5e-5)

    def test_body_forces_match_the_coefficients(self):
        # one body: its force in N is the whole part's
        r = self.results()
        self.assertEqual(len(r.by_body), 1)
        b = r.by_body[0]
        self.assertEqual(b["body"], "Boss-Extrude1")
        self.assertAlmostEqual(b["drag"], r.forces["drag"], delta=abs(r.forces["drag"]) * 1e-5)
        self.assertAlmostEqual(b["lift"], r.forces["lift"], delta=1e-6)
        self.assertAlmostEqual(b["side"], r.forces["side"], delta=1e-6)

    def test_surface_cp(self):
        r = self.results()
        self.assertEqual(r.surface.count, 400)
        xyz, p = read_raw_surface(os.path.join(CASE, "postProcessing", "partPressure", "303", "p_part.raw"))
        self.assertAlmostEqual(r.surface.cp[0], p[0] / 200.0, places=5)
        self.assertAlmostEqual(r.surface.positions[0], xyz[0] * 1000.0, places=3)
        self.assertTrue(all(-3.0 < c < 1.2 for c in r.surface.cp))

    def test_slices_in_the_part_frame(self):
        r = self.results("+x")
        self.assertEqual([s.offset for s in r.slices], sorted(s.offset for s in r.slices))
        self.assertEqual(len(r.slices), 3)
        mid = [s for s in r.slices if s.offset == 0.0][0]
        self.assertTrue(mid.triangles)
        self.assertEqual(len(mid.speed), len(mid.positions) // 3)
        self.assertTrue(all(abs(y) < 0.01 for y in mid.positions[1::3]))
        self.assertEqual(r.lateral_axis, [0.0, -1.0, 0.0])
        self.assertEqual(r.tunnel, {"min": [-350.0, -450.0, -450.0], "max": [750.0, 450.0, 450.0]})

    def test_turned_back_for_other_directions(self):
        a = self.results("+x")
        for d in ("-x", "+y", "-y"):
            b = self.results(d)
            f = Frame(d)
            # the same canonical point, turned back into the part's frame
            for i in range(0, 30, 3):
                c = a.surface.positions[i : i + 3]  # canonical == part for +x
                want = f.vector_to_part(c)
                got = b.surface.positions[i : i + 3]
                for k in range(3):
                    self.assertAlmostEqual(got[k], want[k], places=3, msg=d)
            self.assertEqual(tuple(b.lateral_axis), tuple(float(v) for v in f.side_axis))
            # offsets are measured along that axis, so they do not change
            self.assertEqual([s.offset for s in b.slices], [s.offset for s in a.slices])
            # coefficients do not depend on the frame
            self.assertEqual(a.coefficients, b.coefficients)
        y = self.results("+y")
        # the tunnel's long side (canonical X) is the part's y for +y flow
        self.assertEqual(y.tunnel["min"][1], -350.0)
        self.assertEqual(y.tunnel["max"][1], 750.0)

    def test_downsample(self):
        self.assertEqual(downsample(5), [0, 1, 2, 3, 4])
        idx = downsample(1601, 500)
        self.assertLessEqual(len(idx), 500)
        self.assertEqual(idx[0], 0)
        self.assertEqual(idx[-1], 1600)
        self.assertEqual(idx, sorted(set(idx)))


class Mapping(unittest.TestCase):
    def test_nearest_sample(self):
        rng = random.Random(7)
        samples = [rng.uniform(-50, 50) for _ in range(3 * 500)]
        values = [rng.uniform(-1, 1) for _ in range(500)]
        surface = Surface(array("f", samples), array("f", values))
        verts = [rng.uniform(-60, 60) for _ in range(3 * 300)]
        mesh = PartMesh(array("f", verts), array("I"), [], [])
        got = map_to_vertices(surface, mesh)
        sp = surface.positions
        for v in range(300):
            x, y, z = mesh.positions[3 * v : 3 * v + 3]
            best = min(range(500), key=lambda s: (sp[3 * s] - x) ** 2 + (sp[3 * s + 1] - y) ** 2 + (sp[3 * s + 2] - z) ** 2)
            self.assertEqual(got[v], surface.cp[best])

    def test_far_vertices_still_find_a_sample(self):
        surface = Surface(array("f", [0, 0, 0, 1, 0, 0]), array("f", [0.25, -0.5]))
        mesh = PartMesh(array("f", [500, 0, 0, -400, 300, 0]), array("I"), [], [])
        self.assertEqual(list(map_to_vertices(surface, mesh)), [-0.5, 0.25])

    def test_a_different_tessellation(self):
        # The cube's samples coloured onto a finer tessellation of the cube.
        r = Collect().results()
        fine = subdivided_box([-50, -50, -50], [50, 50, 50], 8)
        cp = map_to_vertices(r.surface, fine)
        self.assertEqual(len(cp), fine.vertex_count)
        self.assertTrue(all(-3.0 < c < 1.2 for c in cp))

    def test_200k_vertices_in_a_couple_of_seconds(self):
        sphere = sphere_mesh(500.0, 450, 225)  # ~101k vertices of the target
        coarse = sphere_mesh(500.0, 160, 80)  # the samples: ~12.6k points
        values = array("f", [z / 500.0 for z in coarse.positions[2::3]])
        surface = Surface(coarse.positions, values)
        big = PartMesh(
            array("f", list(sphere.positions) + [v * 1.001 for v in sphere.positions]),
            array("I"),
            [],
            [],
        )
        self.assertGreater(big.vertex_count, 200000)
        t = time.monotonic()
        cp = map_to_vertices(surface, big)
        took = time.monotonic() - t
        self.assertLess(took, 8.0, "mapping 200k vertices took %.1f s" % took)
        # nearest of a fine sampling of z/r: close to the vertex's own z/r
        worst = max(abs(cp[v] - big.positions[3 * v + 2] / 500.0) for v in range(0, big.vertex_count, 97))
        self.assertLess(worst, 0.05)


class Convergence(unittest.TestCase):
    def test_flat_settles(self):
        h = {"Cd": [1.0] * 300, "Cl": [0.0] * 300, "Cs": [0.0] * 300}
        self.assertTrue(settled(h, 100))
        self.assertFalse(settled({k: v[:299] for k, v in h.items()}, 100))

    def test_oscillation_round_a_steady_mean_settles(self):
        n = 400
        h = {
            "Cd": [1.1 + 0.05 * math.sin(i * 0.7) for i in range(n)],
            "Cl": [0.02 * math.sin(i * 0.3) for i in range(n)],
            "Cs": [0.0] * n,
        }
        self.assertTrue(settled(h, 100))

    def test_drift_does_not(self):
        n = 400
        h = {"Cd": [1.0 + 0.001 * i for i in range(n)], "Cl": [0.0] * n, "Cs": [0.0] * n}
        self.assertFalse(settled(h, 100))
        # nor a drifting lift on a steady drag
        h = {"Cd": [1.0] * n, "Cl": [0.0005 * i for i in range(n)], "Cs": [0.0] * n}
        self.assertFalse(settled(h, 100))


if __name__ == "__main__":
    unittest.main()
