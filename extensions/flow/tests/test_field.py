"""The flow kept after a run and the streamlines traced in it (``flow.field``):
on made-up fields whose streamlines are known, so the tracer is checked
against the answer, not against itself."""

from __future__ import annotations

import math
import os
import tempfile
import time
import unittest

import helpers  # noqa: F401

from flow import store
from flow.field import Field, Lattice, decode, encode, trace
from flow.results import Results

RECORDINGS = helpers.RECORDINGS


def made(fn, lo=(-100.0, -100.0, -100.0), spacing=5.0, counts=(41, 41, 41), solid=None,
         direction="+x", speed=10.0) -> Field:
    """A field sampled from ``fn(x, y, z) -> (ux, uy, uz, cp)`` on one
    lattice (canonical frame); ``solid(x, y, z)`` marks points with no sample."""
    lat = Lattice.empty(lo, spacing, counts)
    nx, ny, nz = counts
    for k in range(nz):
        for j in range(ny):
            for i in range(nx):
                x, y, z = lo[0] + i * spacing, lo[1] + j * spacing, lo[2] + k * spacing
                m = i + nx * (j + ny * k)
                if solid is not None and solid(x, y, z):
                    continue
                ux, uy, uz, cp = fn(x, y, z)
                lat.ux[m], lat.uy[m], lat.uz[m], lat.cp[m], lat.w[m] = ux, uy, uz, cp, 1.0
    return Field(direction=direction, speed=speed, lattices=[lat])


def points(line):
    p = line.positions
    return [(p[i], p[i + 1], p[i + 2]) for i in range(0, len(p), 3)]


class Sampling(unittest.TestCase):
    def test_a_linear_field_is_interpolated_exactly(self):
        f = made(lambda x, y, z: (10.0 + 0.01 * x, 0.02 * y, -0.03 * z, 0.001 * (x + y + z)))
        for p in [(1.3, 2.7, -4.4), (-87.5, 33.3, 91.0), (12.0, -45.6, 0.1)]:
            ux, uy, uz, cp, solid, h = f.sample(*p)
            self.assertAlmostEqual(ux, 10.0 + 0.01 * p[0], places=4)
            self.assertAlmostEqual(uy, 0.02 * p[1], places=4)
            self.assertAlmostEqual(uz, -0.03 * p[2], places=4)
            self.assertAlmostEqual(cp, 0.001 * sum(p), places=4)
            self.assertAlmostEqual(solid, 0.0)
            self.assertEqual(h, 5.0)
        self.assertIsNone(f.sample(101.0, 0.0, 0.0))
        self.assertIsNone(f.sample(0.0, -100.5, 0.0))

    def test_the_finest_lattice_answers_and_solid_samples_count_as_wall(self):
        coarse = made(lambda x, y, z: (1.0, 0.0, 0.0, 0.0), spacing=10.0, counts=(21, 21, 21))
        fine = made(lambda x, y, z: (2.0, 0.0, 0.0, 0.5), lo=(-10.0, -10.0, -10.0), spacing=1.0,
                    counts=(21, 21, 21), solid=lambda x, y, z: x >= 0.0)
        f = Field("+x", 10.0, [fine.lattices[0], coarse.lattices[0]])
        self.assertEqual(f.sample(-50.0, 0.0, 0.0)[0], 1.0)  # outside the fine one
        self.assertEqual(f.sample(-5.5, 0.0, 0.0)[0], 2.0)
        # half way to a solid sample: half the speed (the wall's zero), the
        # pressure from the air's samples only
        ux, _, _, cp, solid, _ = f.sample(-0.5, 0.0, 0.0)
        self.assertAlmostEqual(ux, 1.0)
        self.assertAlmostEqual(cp, 0.5)
        self.assertAlmostEqual(solid, 0.5)
        self.assertEqual(f.sample(5.0, 0.0, 0.0)[4], 1.0)  # inside

    def test_kept_compactly_to_a_hundredth_of_a_metre_a_second(self):
        f = made(lambda x, y, z: (10.0 + 0.05 * x, math.sin(0.03 * y), 0.0, -0.4 + 0.01 * z),
                 solid=lambda x, y, z: x * x + y * y + z * z < 400.0)
        meta, blob = encode(f)
        g = decode(meta, blob)
        a, b = f.lattices[0], g.lattices[0]
        self.assertEqual((b.origin, b.spacing, b.counts), (a.origin, a.spacing, a.counts))
        self.assertEqual(list(a.w), list(b.w))
        self.assertLess(max(abs(p - q) for p, q in zip(a.ux, b.ux)), 0.01)
        self.assertLess(max(abs(p - q) for p, q in zip(a.uy, b.uy)), 0.01)
        self.assertLess(max(abs(p - q) for p, q in zip(a.cp, b.cp)), 0.001)
        # 69k samples: well under their float32 size
        self.assertLess(len(blob), 0.2 * 16 * a.size)

    def test_saved_with_the_results_and_loaded_back(self):
        f = made(lambda x, y, z: (10.0, 0.0, 0.0, 0.0), counts=(5, 6, 7))
        with tempfile.TemporaryDirectory() as d:
            store.save(Results(flow=f), d)
            back = store.load(d)
        self.assertEqual(back.flow.lattices[0].counts, (5, 6, 7))
        self.assertEqual(back.flow.direction, "+x")
        with tempfile.TemporaryDirectory() as d:
            store.save(Results(), d)
            self.assertIsNone(store.load(d).flow)


class Tracing(unittest.TestCase):
    def test_a_uniform_stream_gives_straight_lines_through_the_seeds_both_ways(self):
        f = made(lambda x, y, z: (10.0, 0.0, 0.0, 0.0))
        lines = trace(f, [(0.0, 10.0, -20.0), (50.0, -30.0, 0.0)])
        self.assertEqual(len(lines), 2)
        for line, seed in zip(lines, [(0.0, 10.0, -20.0), (50.0, -30.0, 0.0)]):
            ps = points(line)
            self.assertTrue(all(abs(p[1] - seed[1]) < 1e-3 and abs(p[2] - seed[2]) < 1e-3 for p in ps))
            xs = [p[0] for p in ps]
            self.assertEqual(xs, sorted(xs))  # upstream to downstream
            self.assertLess(xs[0], -90.0)  # back to the lattice's ends
            self.assertGreater(xs[-1], 90.0)
            self.assertIn(seed[0], xs)
            self.assertTrue(all(abs(s - 10.0) < 1e-4 for s in line.speed))

    def test_lines_follow_a_turning_flow(self):
        """Solid rotation about Z: the streamlines are circles; the midpoint
        steps keep the radius to a fraction of a percent over a full turn."""
        f = made(lambda x, y, z: (-y, x, 0.0, 0.0), speed=60.0)
        line = trace(f, [(60.0, 0.0, 5.0)], max_steps=2000)[0]
        radii = [math.hypot(p[0], p[1]) for p in points(line)]
        self.assertLess(max(abs(r - 60.0) for r in radii), 0.6)
        angles = [math.atan2(p[1], p[0]) for p in points(line)]
        self.assertTrue(any(a > 2.5 for a in angles) and any(a < -2.5 for a in angles))

    def test_lines_go_round_a_solid_and_never_into_it(self):
        """Potential flow round a sphere of radius 30, its inside without
        samples: lines from upstream bend round it and stay out."""
        a, u = 30.0, 10.0

        def sphere(x, y, z):
            r2 = x * x + y * y + z * z
            r = math.sqrt(max(r2, 1e-9))
            # u = U [1 + a^3 / (2 r^3) (1 - 3 x^2 / r^2)], v = U a^3 / (2 r^3) (-3 x y / r^2)
            ux = u * (1.0 + a ** 3 / (2.0 * r ** 3) * (1.0 - 3.0 * x * x / r2))
            uy = u * a ** 3 / (2.0 * r ** 3) * (-3.0 * x * y / r2)
            uz = u * a ** 3 / (2.0 * r ** 3) * (-3.0 * x * z / r2)
            return ux, uy, uz, 1.0 - (ux * ux + uy * uy + uz * uz) / (u * u)

        f = made(sphere, spacing=2.5, counts=(81, 81, 81), solid=lambda x, y, z: x * x + y * y + z * z < a * a,
                 speed=u)
        lines = trace(f, [(-90.0, 0.0, h) for h in (3.0, 10.0, 20.0, 40.0)])
        self.assertEqual(len(lines), 4)
        for line in lines:
            ps = points(line)
            self.assertGreater(min(math.sqrt(p[0] ** 2 + p[1] ** 2 + p[2] ** 2) for p in ps), a - 1.0)
            above = [p[2] for p in ps if abs(p[0]) < 2.0]
            if above:
                self.assertGreater(above[0], a - 1.0)  # over the top, not through
        # near the axis the line is turned most; the stagnation pressure ahead
        self.assertGreater(max(lines[0].cp), 0.8)
        self.assertLess(min(lines[1].cp), -0.5)  # the suction over the top

    def test_seeds_out_of_the_air_give_no_line_and_the_frames_turn(self):
        f = made(lambda x, y, z: (10.0, 0.0, 0.0, 0.0), solid=lambda x, y, z: abs(x) < 20 and abs(y) < 20 and abs(z) < 20)
        self.assertEqual(trace(f, [(0.0, 0.0, 0.0), (500.0, 0.0, 0.0)]), [])
        # air from the part's front: the part's +y is the canonical +x
        g = Field("+y", 10.0, f.lattices)
        line = trace(g, [(-50.0, 0.0, 60.0)])[0]  # part frame
        ps = points(line)
        self.assertTrue(all(abs(p[0] + 50.0) < 1e-3 for p in ps))
        ys = [p[1] for p in ps]
        self.assertEqual(ys, sorted(ys))

    def test_a_hundred_lines_through_the_flying_wing_in_well_under_a_second(self):
        path = os.path.join(RECORDINGS, "flying-wing", "results")
        if not os.path.isfile(os.path.join(path, "field.bin")):
            self.skipTest("the flying wing's recording has no flow")
        f = store.load(path).flow
        seeds = [(-550.0 + 11.0 * k, -400.0, 40.0) for k in range(100)]
        t = time.monotonic()
        lines = trace(f, seeds)
        took = time.monotonic() - t
        self.assertEqual(len(lines), 100)
        self.assertLess(took, 1.0)
        # some pass over the wing and are turned: not all straight
        bent = [l for l in lines if max(l.positions[2::3]) - min(l.positions[2::3]) > 15.0]
        self.assertGreater(len(bent), 10)


if __name__ == "__main__":
    unittest.main()
