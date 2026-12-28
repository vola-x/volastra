"""The wind tunnel's layout and the case files, for each kind of setup."""

from __future__ import annotations

import os
import re
import tempfile
import unittest

import helpers  # noqa: F401  (puts the package on the path)

from flow.case import (
    FLUIDS,
    PROCESSORS_ENV,
    default_processors,
    MESH_LEVELS,
    Setup,
    inlet_turbulence,
    install_fields,
    layout,
    set_stop,
    slenderness,
    write_case,
)
from flow.geometry import box_mesh


def read(case, *parts):
    with open(os.path.join(case, *parts)) as f:
        return f.read()


def entry(text, key):
    m = re.search(r"^\s*%s\s+([^;]+);" % re.escape(key), text, re.M)
    return m.group(1).strip() if m else None


def block(text, name):
    """The body of the first ``name { ... }`` sub-dictionary (no nesting)."""
    m = re.search(r"(?:^|\s)%s\s*\{([^{}]*)\}" % re.escape(name), text)
    return m.group(1) if m else ""


class Layouts(unittest.TestCase):
    def setUp(self):
        self.cube = box_mesh([-50, -50, -50], [50, 50, 50])

    def test_tunnel_around_a_cube(self):
        s = Setup(20.0, "+x", ground=False, ref_area=0.01, ref_length=0.1)
        lay = layout(s, self.cube, processors=1)
        lo, hi = lay.domain.lo, lay.domain.hi
        self.assertAlmostEqual(lay.size, 0.1)
        # 3 D upstream, 7 D downstream, at least 4 D to each side
        self.assertLessEqual(lo[0], -0.05 - 0.3 + 1e-9)
        self.assertGreaterEqual(hi[0], 0.05 + 0.7 - 1e-9)
        for i in (1, 2):
            self.assertLessEqual(lo[i], -0.05 - 0.4 + 1e-9)
            self.assertGreaterEqual(hi[i], 0.05 + 0.4 - 1e-9)
        # blockage under 2%
        section = (hi[1] - lo[1]) * (hi[2] - lo[2])
        self.assertLess(0.01 / section, 0.02)
        # cubic background cells of D/2, whole cells
        for i in range(3):
            n = (hi[i] - lo[i]) / lay.cell
            self.assertAlmostEqual(n, lay.divisions[i], places=6)
        self.assertAlmostEqual(lay.cell, 0.05)

    def test_grid_is_off_the_part_faces(self):
        s = Setup(20.0, "+x", ref_area=0.01, ref_length=0.1)
        lay = layout(s, self.cube, processors=1)
        finest = lay.cell_at(max(lay.levels.surface[1], lay.levels.features))
        for i in range(3):
            for face in (lay.part.lo[i], lay.part.hi[i]):
                k = (face - lay.domain.lo[i]) / finest
                self.assertGreater(abs(k - round(k)), 0.1, "face on a cell face (axis %d)" % i)

    def test_location_is_in_the_air(self):
        for ground in (False, True):
            s = Setup(20.0, "+x", ground=ground, ref_area=0.01, ref_length=0.1)
            lay = layout(s, self.cube, processors=1)
            p = lay.location
            inside_part = all(lay.part.lo[i] <= p[i] <= lay.part.hi[i] for i in range(3))
            self.assertFalse(inside_part)
            for i in range(3):
                self.assertTrue(lay.domain.lo[i] < p[i] < lay.domain.hi[i])

    def test_ground_floor_just_above_the_bottom(self):
        s = Setup(20.0, "+x", ground=True, ref_area=0.01, ref_length=0.1)
        lay = layout(s, self.cube, processors=1)
        self.assertGreater(lay.floor, -0.05)
        self.assertLess(lay.floor, -0.05 + 0.001)
        self.assertAlmostEqual(lay.domain.lo[2], lay.floor)
        self.assertGreaterEqual(lay.domain.hi[2], 0.05 + 0.4 - 1e-9)

    def test_direction_turns_the_part(self):
        long_box = box_mesh([0, 0, 0], [100, 400, 50])  # long along y
        lay = layout(Setup(10.0, "+y", ref_area=0.005, ref_length=0.4), long_box, processors=1)
        # canonical X is the part's y: 400 mm along the flow
        self.assertAlmostEqual(lay.part.hi[0] - lay.part.lo[0], 0.4)
        self.assertAlmostEqual(lay.part.hi[1] - lay.part.lo[1], 0.1)
        lay = layout(Setup(10.0, "-y", ref_area=0.005, ref_length=0.4), long_box, processors=1)
        self.assertAlmostEqual(lay.part.lo[0], -0.4)
        self.assertAlmostEqual(lay.part.hi[0], 0.0)

    def test_slices_span_the_width_with_the_centre(self):
        lay = layout(Setup(20.0, "+x", ref_area=0.01, ref_length=0.1), self.cube, processors=1)
        self.assertEqual(len(lay.slice_y), 11)
        self.assertAlmostEqual(lay.slice_y[5], 0.0)
        self.assertGreater(lay.slice_y[0], -0.05)
        self.assertLess(lay.slice_y[-1], 0.05)

    def test_the_flow_is_kept_round_the_part_about_as_fine_as_its_mesh(self):
        lay = layout(Setup(20.0, "+x", ref_area=0.01, ref_length=0.1), self.cube, processors=1)
        near, far = lay.grids
        self.assertEqual((near.name, far.name), ("near", "far"))
        # about the points asked for, cubic, the near one finer
        self.assertTrue(200_000 < near.size < 320_000, near.size)
        self.assertTrue(120_000 < far.size < 200_000, far.size)
        self.assertLess(near.spacing, far.spacing)
        # the cube's surface cells are 1.6 to 3.1 mm: the near samples as fine
        self.assertTrue(0.0025 < near.spacing < 0.004, near.spacing)
        for g in lay.grids:
            hi = [g.origin[i] + g.spacing * (g.counts[i] - 1) for i in range(3)]
            for i in range(3):
                # round the part, inside the tunnel
                self.assertLess(g.origin[i], lay.part.lo[i])
                self.assertGreater(hi[i], lay.part.hi[i])
                self.assertGreaterEqual(g.origin[i], lay.domain.lo[i])
                self.assertLessEqual(hi[i], lay.domain.hi[i])
        # downstream reaches further than upstream: the wake
        self.assertGreater(far.origin[0] + far.spacing * (far.counts[0] - 1) - lay.part.hi[0],
                           2 * (lay.part.lo[0] - far.origin[0]))
        # on the ground, nothing below the floor
        lay = layout(Setup(20.0, "+x", ground=True, ref_area=0.01, ref_length=0.1), self.cube,
                     processors=1)
        for g in lay.grids:
            self.assertGreaterEqual(g.origin[2], lay.floor)
        # a flying wing: sized by its chord (the middle size), not its span
        wing = box_mesh([-450, -150, -10], [450, 150, 10])
        lay = layout(Setup(20.0, "+y", ref_area=0.01, ref_length=0.3), wing, processors=1)
        self.assertLess(lay.grids[0].spacing, 0.02)

    def test_long_and_flat_parts_get_more_levels(self):
        self.assertEqual(slenderness([0.1, 0.1, 0.1]), 0)
        self.assertEqual(slenderness([0.16, 0.4, 0.12]), 1)  # a long box
        self.assertEqual(slenderness([0.3, 0.9, 0.04]), 2)  # a flying wing
        self.assertEqual(slenderness([1.0, 0.02, 0.02]), 2)  # a rod: at most 2
        long_box = box_mesh([0, 0, 0], [160, 400, 120])
        lay = layout(Setup(30.0, "-y", ground=True, ref_area=0.0192, ref_length=0.4), long_box, processors=1)
        lv = MESH_LEVELS["coarse"]
        self.assertEqual(lay.levels.surface, (lv.surface[0] + 1, lv.surface[1] + 1))
        self.assertEqual(lay.levels.wake, lv.wake)

    def test_bad_setups(self):
        for bad in (
            Setup(0.0, "+x"),
            Setup(10.0, "+z"),
            Setup(10.0, "+x", fluid="honey"),
            Setup(10.0, "+x", mesh="huge"),
            Setup(10.0, "+x", ref_area=0.0),
        ):
            with self.assertRaises(ValueError):
                layout(bad, self.cube, processors=1)


class Processors(unittest.TestCase):
    def setUp(self):
        self.saved = os.environ.pop(PROCESSORS_ENV, None)

    def tearDown(self):
        os.environ.pop(PROCESSORS_ENV, None)
        if self.saved is not None:
            os.environ[PROCESSORS_ENV] = self.saved

    def test_half_the_machine_at_most_four(self):
        n = default_processors(4)
        self.assertGreaterEqual(n, 1)
        self.assertLessEqual(n, 4)
        self.assertLessEqual(n, max(1, (os.cpu_count() or 1) // 2))
        for lv in MESH_LEVELS.values():
            self.assertLessEqual(lv.processors, 4)

    def test_the_environment_decides(self):
        os.environ[PROCESSORS_ENV] = "1"
        self.assertEqual(default_processors(4), 1)
        os.environ[PROCESSORS_ENV] = "100000"
        self.assertEqual(default_processors(4), os.cpu_count())
        os.environ[PROCESSORS_ENV] = "nonsense"
        self.assertLessEqual(default_processors(4), 4)


class CaseFiles(unittest.TestCase):
    def write(self, **kw):
        args = dict(speed=20.0, direction="+x", fluid="air", ground=False, mesh="coarse", ref_area=0.01, ref_length=0.1)
        args.update(kw)
        s = Setup(**args)
        mesh = box_mesh([-50, -50, -50], [50, 50, 50])
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        case = os.path.join(self.tmp.name, "case")
        lay = layout(s, mesh, processors=kw.pop("processors", 4) if "processors" in kw else 4)
        write_case(case, s, mesh, lay)
        return case, s, lay

    def test_files_exist(self):
        case, _, _ = self.write()
        for p in (
            "system/controlDict",
            "system/functions",
            "system/blockMeshDict",
            "system/snappyHexMeshDict",
            "system/surfaceFeatureExtractDict",
            "system/fvSchemes",
            "system/fvSolution",
            "system/decomposeParDict",
            "system/meshQualityDict",
            "constant/transportProperties",
            "constant/turbulenceProperties",
            "constant/triSurface/part.obj",
            "0.orig/U",
            "0.orig/p",
            "0.orig/k",
            "0.orig/omega",
            "0.orig/nut",
        ):
            self.assertTrue(os.path.isfile(os.path.join(case, p)), p)

    def test_free_air_has_slip_walls_all_round(self):
        case, _, _ = self.write(ground=False)
        self.assertIn("floor\n    {\n        type patch;", read(case, "system", "blockMeshDict"))
        u = read(case, "0.orig", "U")
        self.assertEqual(entry(block(u, "floor"), "type"), "slip")
        self.assertEqual(entry(block(u, '"(sides|top)"'), "type"), "slip")
        self.assertEqual(entry(block(read(case, "0.orig", "k"), "floor"), "type"), "slip")

    def test_ground_is_a_moving_wall(self):
        case, _, _ = self.write(ground=True, speed=30.0)
        self.assertIn("floor\n    {\n        type wall;", read(case, "system", "blockMeshDict"))
        u = read(case, "0.orig", "U")
        fl = block(u, "floor")
        self.assertEqual(entry(fl, "type"), "fixedValue")
        self.assertEqual(entry(fl, "value"), "uniform (30 0 0)")
        self.assertEqual(entry(block(read(case, "0.orig", "k"), "floor"), "type"), "kqRWallFunction")
        self.assertEqual(entry(block(read(case, "0.orig", "omega"), "floor"), "type"), "omegaWallFunction")
        self.assertEqual(entry(block(read(case, "0.orig", "nut"), "floor"), "type"), "nutkWallFunction")

    def test_bodies_are_walls(self):
        case, _, _ = self.write()
        self.assertEqual(entry(block(read(case, "0.orig", "U"), "bodies"), "type"), "noSlip")
        self.assertEqual(entry(block(read(case, "0.orig", "nut"), "bodies"), "type"), "nutkWallFunction")
        snappy = read(case, "system", "snappyHexMeshDict")
        self.assertIn("inGroups (bodies);", snappy)
        self.assertIn("body0 { name body0; }", snappy)

    def test_the_flow_is_always_canonical_x(self):
        for d in ("+x", "-x", "+y", "-y"):
            case, _, _ = self.write(direction=d, speed=12.5)
            u = read(case, "0.orig", "U")
            self.assertEqual(entry(u, "internalField"), "uniform (12.5 0 0)", d)
            coeffs = read(case, "system", "functions")
            self.assertEqual(entry(coeffs, "dragDir"), "(1 0 0)")
            self.assertEqual(entry(coeffs, "liftDir"), "(0 0 1)")
            self.assertEqual(entry(coeffs, "magUInf"), "12.5")

    def test_fluids(self):
        for fluid, (rho, nu) in FLUIDS.items():
            case, s, _ = self.write(fluid=fluid)
            self.assertAlmostEqual(float(entry(read(case, "constant", "transportProperties"), "nu")), nu)
            fn = read(case, "system", "functions")
            self.assertAlmostEqual(float(entry(fn, "rhoInf")), rho)
            k, omega = inlet_turbulence(s)
            self.assertAlmostEqual(float(entry(read(case, "0.orig", "k"), "internalField").split()[1]), k, places=9)
            self.assertAlmostEqual(
                float(entry(read(case, "0.orig", "omega"), "internalField").split()[1]), omega, delta=omega * 1e-6
            )

    def test_reference_values(self):
        case, _, _ = self.write(ref_area=0.0123, ref_length=0.456)
        fn = read(case, "system", "functions")
        self.assertEqual(entry(fn, "Aref"), "0.0123")
        self.assertEqual(entry(fn, "lRef"), "0.456")

    def test_mesh_levels(self):
        for name, lv in MESH_LEVELS.items():
            case, _, _ = self.write(mesh=name)
            snappy = read(case, "system", "snappyHexMeshDict")
            self.assertIn("level (%d %d);" % lv.surface, snappy, name)
            self.assertIn("level %d;" % lv.features, snappy, name)
            self.assertIn("levels ((1E15 %d));" % lv.near, snappy, name)
            self.assertIn("levels ((1E15 %d));" % lv.wake, snappy, name)
            control = read(case, "system", "controlDict")
            self.assertEqual(entry(control, "endTime"), str(lv.max_iterations))
            self.assertEqual(entry(control, "writeInterval"), str(lv.max_iterations))

    def test_processors(self):
        case, _, lay = self.write()
        self.assertEqual(entry(read(case, "system", "decomposeParDict"), "numberOfSubdomains"), "4")
        install_fields(case, 4)
        for i in range(4):
            self.assertTrue(os.path.isfile(os.path.join(case, "processor%d" % i, "0", "U")))
        install_fields(case, 1)
        self.assertTrue(os.path.isfile(os.path.join(case, "0", "omega")))

    def test_slices_and_the_kept_flow(self):
        case, _, lay = self.write()
        fn = read(case, "system", "functions")
        self.assertEqual(len(re.findall(r"type\s+cuttingPlane;", fn)), 11)
        self.assertEqual(fn.count("legacy  true;"), 2)
        self.assertNotIn("streamLine", fn)
        # each lattice as OpenFOAM's array set: point i at origin + i span / (n + 1)
        for g in lay.grids:
            block = re.search(r"\b%s\s*\{(.*?)\n        \}" % g.name, fn, re.S).group(1)
            self.assertIn("type        array;", block)
            density = [int(v) for v in re.search(r"pointsDensity \(([^)]*)\)", block).group(1).split()]
            self.assertEqual(tuple(density), g.counts)
            origin = [float(v) for v in re.search(r"origin\s+\(([^)]*)\)", block).group(1).split()]
            span = [float(v) for v in re.search(r"spanBox\s+\(([^)]*)\)", block).group(1).split()]
            for i in range(3):
                first = origin[i] + span[i] / (density[i] + 1)
                self.assertAlmostEqual(first, g.origin[i], places=7)
                self.assertAlmostEqual(span[i] / (density[i] + 1), g.spacing, places=9)

    def test_stop_now(self):
        case, _, lay = self.write()
        self.assertEqual(entry(read(case, "system", "controlDict"), "stopAt"), "endTime")
        set_stop(case, lay, "writeNow")
        self.assertEqual(entry(read(case, "system", "controlDict"), "stopAt"), "writeNow")
        self.assertFalse(os.path.exists(os.path.join(case, "system", "controlDict.tmp")))


if __name__ == "__main__":
    unittest.main()
