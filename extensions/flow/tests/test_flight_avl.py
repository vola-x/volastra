"""AVL as a flight engine, without AVL: the files and commands written
for it, its outputs read back (real AVL 3.40 outputs for the showcase,
fixtures/avl, made by make_fixtures.py), its signs against the built-in
lattice's (the app's own convention), its eigenvalues against the app's
modes, and the engine run against a stand-in that answers as AVL does
(fixtures/avl/fake_avl.py), cancel and timeout included."""

from __future__ import annotations

import math
import os
import stat
import sys
import tempfile
import threading
import time
import unittest

import flight_helpers
from flight_helpers import showcase_aircraft

from flow.foam import Cancelled
from flight.avl import (
    AVL,
    MISSING_MESSAGE,
    derivatives_from,
    mass_file,
    parse_apparent_mass,
    parse_eigen_file,
    parse_modes,
    parse_strips,
    parse_values,
    polar_commands,
    span_loads,
    stability_commands,
    trim_commands,
    used_inputs,
    write_case,
)
from flight.engine import EngineMissing, PolarCase, StabilityCase
from flight.lattice import Lattice
from flight.model import Air, Derivatives, MassProperties, Trim
from flight.modes import eigenvalues, lateral, longitudinal
from flight.planform import reference

FIXTURES = os.path.join(flight_helpers.HERE, "fixtures", "avl")
FAKE = os.path.join(FIXTURES, "fake_avl.py")
DRAG = 0.0097  # the uniform profile drag the fixtures were made with


def fixture(*path: str) -> str:
    with open(os.path.join(FIXTURES, *path), encoding="utf-8") as f:
        return f.read()


def surfaces(text: str):
    """An .avl's surfaces: (title, [sections]); each section a dict with
    its numbers and its CONTROL and CDCL lines."""
    lines = [l.strip() for l in text.splitlines()]
    out = []
    i = 0
    while i < len(lines):
        if lines[i] == "SURFACE":
            out.append((lines[i + 1], [], lines[i + 2:i + 5]))
            i += 2
        elif lines[i] == "SECTION":
            out[-1][1].append({"numbers": [float(w) for w in lines[i + 1].split()], "control": [], "cdcl": None})
            i += 1
        elif lines[i] == "CONTROL":
            out[-1][1][-1]["control"].append(lines[i + 1].split())
            i += 1
        elif lines[i] == "CDCL":
            out[-1][1][-1]["cdcl"] = [float(w) for w in lines[i + 1].split()]
            i += 1
        i += 1
    return out


class Writing(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.ac = showcase_aircraft()
        self.ac.reference = reference(self.ac)

    def write(self, case):
        folder = os.path.join(self.tmp.name, case.key)
        inputs, names = write_case(case, self.ac, Air(), folder)
        with open(os.path.join(folder, "aircraft.avl"), encoding="utf-8") as f:
            return inputs, names, f.read(), folder

    def test_the_wing_and_its_reference(self):
        inputs, names, text, _ = self.write(StabilityCase("s"))
        self.assertEqual(inputs, ["pitch", "roll"])  # AVL's D1, D2
        self.assertEqual(names, ["Wing", "Wing"])  # a surface per half
        head = text.splitlines()
        ref = self.ac.reference
        self.assertEqual([float(w) for w in head[3].split()], [ref.area, round(ref.chord, 9), ref.span])
        self.assertEqual([float(w) for w in head[4].split()], list(self.ac.mass.cg))  # about the CG
        (right, rs, rhead), (left, ls, lhead) = surfaces(text)
        # both halves one component, or they see each other through a
        # finite core (18% of the lift slope lost)
        self.assertEqual(rhead[1:], ["COMPONENT", "1"])
        self.assertEqual(lhead[1:], ["COMPONENT", "1"])
        # sections along +y on both: the left half from its tip to the root
        for sections in (rs, ls):
            ys = [s["numbers"][1] for s in sections]
            self.assertEqual(ys, sorted(ys))
        self.assertAlmostEqual(ls[0]["numbers"][1], -0.45)
        self.assertAlmostEqual(ls[-1]["numbers"][1], 0.0)
        # each section: leading edge, chord, twist, strips to the next
        root = rs[0]["numbers"]
        self.assertEqual(root[:5], [-0.17, 0.0, 0.0, 0.32, 0.0])
        self.assertIsNone(rs[0]["cdcl"])  # no profile drag given

    def test_controls_are_the_pilots_inputs(self):
        _, _, text, _ = self.write(StabilityCase("s"))
        (_, rs, _), (_, ls, _) = surfaces(text)
        for sections, roll_gain in ((rs, -1.0), (ls, 1.0)):
            on = [s for s in sections if s["control"]]
            # the elevon from 110 to 410 mm: its two inner stations; the
            # gap stations just outside have none
            self.assertEqual(len(on), 2)
            self.assertAlmostEqual(abs(on[0]["numbers"][1]) if roll_gain < 0 else abs(on[-1]["numbers"][1]), 0.1109, 4)
            for s in on:
                (p, r) = s["control"]
                self.assertEqual(p[0], "pitch")
                self.assertEqual(float(p[1]), 1.0)
                self.assertEqual(r[0], "roll")
                self.assertEqual(float(r[1]), roll_gain)  # a right roll lifts the right elevon
                self.assertAlmostEqual(float(p[2]), 0.72, places=6)  # where the hinge crosses
                hinge = [float(v) for v in p[3:6]]
                self.assertGreater(hinge[1], 0.0)  # +y on both halves: trailing edge down
                # the hinge swept 20 degrees, as the user picked it
                self.assertAlmostEqual(math.degrees(math.atan2(abs(hinge[0]), hinge[1])), 20.4, delta=0.3)

    def test_profile_drag_as_a_flat_polar(self):
        drag = {"Wing": [(-0.45, 0.012), (0.0, 0.008), (0.45, 0.012)]}
        _, _, text, _ = self.write(StabilityCase("s", section_drag=drag))
        (_, rs, _), (_, ls, _) = surfaces(text)
        self.assertEqual(rs[0]["cdcl"], [-2.0, 0.008, 0.0, 0.008, 2.0, 0.008])
        self.assertEqual(rs[-1]["cdcl"][1], 0.012)
        self.assertEqual(ls[0]["cdcl"][1], 0.012)

    def test_mass_file(self):
        self.ac.mass = MassProperties(0.8, (0.004, 0.0, 0.004), (0.022, 0.008, 0.03, 0.003))
        text = mass_file(self.ac, Air(1.1))
        self.assertIn("rho = 1.1", text)
        self.assertIn("g   = 9.80665", text)
        row = [float(w) for w in text.strip().splitlines()[-1].split()]
        # mass, CG, Ixx Iyy Izz, Ixy, Ixz (integral of x z dm), Iyz
        self.assertEqual(row, [0.8, 0.004, 0.0, 0.004, 0.022, 0.008, 0.03, 0.0, 0.003, 0.0])

    def test_commands(self):
        inputs = ["pitch", "roll"]
        polar = polar_commands(PolarCase("p", [0.0, 4.0], 12.0, {"roll": 5.0}, beta=2.0), inputs).splitlines()
        self.assertEqual(polar[:3], ["PLOP", "G", ""])  # graphics off before anything
        self.assertIn("D1 D1 0", polar)
        self.assertIn("D2 D2 5", polar)
        self.assertIn("B B 2", polar)
        at4 = polar.index("A A 4")
        self.assertEqual(polar[at4 + 1 : at4 + 6], ["X", "FT", "ft1.txt", "FS", "fs1.txt"])
        self.assertEqual(polar[-1], "QUIT")
        # trimmed at its inputs, or at a lift (a speed) by the pitch input
        self.assertIn("A PM 0", trim_commands(StabilityCase("s"), inputs).splitlines())
        at = trim_commands(StabilityCase("s", speed=12.0), inputs, 0.45).splitlines()
        self.assertEqual(at[at.index("A C 0.45") + 1], "D1 PM 0")
        # level flight for the eigenmodes: the body pitched by the angle
        st = stability_commands(StabilityCase("s"), inputs, 12.0, 8.7, True, {"pitch": -4.0}).splitlines()
        self.assertEqual(st[st.index("M") + 1 : st.index("M") + 3], ["V 12", "E 8.7"])
        self.assertIn("D1 D1 -4", st)
        self.assertEqual(st[st.index("MODE") + 1 : st.index("MODE") + 4], ["N", "W", "eigen.txt"])

    def test_used_inputs(self):
        self.ac.controls[0].mix = {"yaw": 0.5, "pitch": 1.0}
        self.assertEqual(used_inputs(self.ac), ["pitch", "roll", "yaw"])


def recorded_derivatives() -> Derivatives:
    return derivatives_from(parse_values(fixture("stability", "st.txt")), ["pitch", "roll"])


class Reading(unittest.TestCase):
    def test_derivatives(self):
        values = parse_values(fixture("stability", "st.txt"))
        d = derivatives_from(values, ["pitch", "roll"])
        # "Clb Cnr / Clr Cnb = 0.417" at the end is not Cn_b
        self.assertAlmostEqual(d["Cn_b"], 0.014508, places=6)
        self.assertAlmostEqual(d["CL_a"], values["CLa"])
        self.assertAlmostEqual(values["Xnp"], 0.02711)
        # control derivatives per radian of the input (AVL's per degree)
        self.assertAlmostEqual(d.controls["pitch"]["CL"], 0.022971 * 180 / math.pi, places=5)
        self.assertAlmostEqual(d.controls["roll"]["Cl"], 0.004911 * 180 / math.pi, places=5)

    def test_totals(self):
        v = parse_values(fixture("stability", "ft.txt"))
        self.assertAlmostEqual(v["Alpha"], 8.69638)
        self.assertAlmostEqual(v["pitch"], -3.97202)  # the input AVL trimmed with
        self.assertAlmostEqual(v["CDvis"], DRAG, delta=0.0002)  # the flat polar, along each strip
        self.assertIn("Cl'tot", v)  # stability axes

    def test_strips(self):
        strips = parse_strips(fixture("stability", "fs.txt"))
        self.assertEqual([s for s, _ in strips], [1, 2])
        (load,) = span_loads(fixture("stability", "fs.txt"), ["Wing", "Wing"], Air(), 12.0)
        self.assertEqual(load.wing, "Wing")
        self.assertEqual(load.y, sorted(load.y))
        self.assertLess(load.y[0], -0.44)
        self.assertGreater(load.y[-1], 0.44)
        self.assertTrue(all(abs(c - DRAG) < 1e-4 for c in load.cd_profile))
        self.assertGreater(min(load.cl), 0.0)
        self.assertAlmostEqual(max(load.chord), 0.32, delta=0.01)
        self.assertAlmostEqual(load.reynolds[0], 12.0 * load.chord[0] / Air().viscosity, delta=1.0)

    def test_eigenmodes(self):
        log = fixture("stability", "stability.log")
        lon, lat = parse_modes(log)
        self.assertEqual(len(lon), 4)
        self.assertEqual(len(lat), 4)
        self.assertTrue(any(abs(r - complex(-6.25007, 12.2346)) < 1e-3 for r in lon))
        self.assertTrue(any(abs(r - complex(-9.01568, 0)) < 1e-3 for r in lat))
        written = parse_eigen_file(fixture("stability", "eigen.txt"))
        self.assertEqual(len(written), 8)
        for z in written:  # the same roots, to the digits printed
            self.assertLess(min(abs(z - r) for r in lon + lat), 1e-4)
        mzz, ixx, iyy, izz = parse_apparent_mass(log)
        self.assertAlmostEqual(mzz, 0.03974)
        self.assertAlmostEqual(ixx, 0.001556)
        self.assertAlmostEqual(iyy, 0.000315)


class Signs(unittest.TestCase):
    """AVL's stability-axis derivatives need no flips: each has the sign
    of the built-in lattice's (whose axes are model.py's, built from
    their definition), on the showcase at the same flight condition
    (12 m/s, the same profile drag), and is near it."""

    def test_against_the_lattice(self):
        ac = showcase_aircraft()
        ac.reference = reference(ac)
        case = StabilityCase("s", {"pitch": -4.47}, True, "quick", {"Wing": [(-0.45, DRAG), (0.45, DRAG)]}, 12.0)
        mine = Lattice(12, 6).run(ac, Air(), [case], "")["s"].derivatives
        theirs = recorded_derivatives()
        names = ("CL_a", "Cm_a", "CL_q", "Cm_q", "CY_b", "Cl_b", "Cn_b", "CY_p", "Cl_p", "Cn_p", "CY_r", "Cl_r", "Cn_r")
        for k in names:
            self.assertGreater(mine[k] * theirs[k], 0.0, k)
            self.assertAlmostEqual(mine[k], theirs[k], delta=0.15 * abs(theirs[k]), msg=k)

    def test_controls(self):
        d = recorded_derivatives()
        self.assertGreater(d.controls["pitch"]["CL"], 0.0)  # trailing edges down: more lift
        self.assertLess(d.controls["pitch"]["Cm"], 0.0)  # and nose down
        self.assertGreater(d.controls["roll"]["Cl"], 0.0)  # a right roll


class AgainstAvlsModes(unittest.TestCase):
    """The app's modes from AVL's derivatives against AVL's own
    eigenvalues: the same once the air's apparent mass and inertia, which
    AVL adds and the app leaves out, are added here."""

    def setUp(self):
        v = parse_values(fixture("stability", "ft.txt"))
        self.d = recorded_derivatives()
        self.d.values["CD_a"] = 0.2  # AVL gives none; the phugoid barely minds
        self.trim = Trim(v["Alpha"], 12.0, v["CLtot"], v["CDtot"])
        self.ref = reference(showcase_aircraft())
        self.mass = MassProperties(0.8, (0.004, 0.0, 0.004), (0.022, 0.008, 0.030, 0.0))
        log = fixture("stability", "stability.log")
        self.apparent = parse_apparent_mass(log)
        lon, lat = parse_modes(log)
        self.avl_lon, self.avl_lat = lon, lat

    def roots(self, apparent: bool):
        m = self.mass
        if apparent:
            mzz, ixx, iyy, izz = self.apparent
            i = m.inertia
            m = MassProperties(m.mass, m.cg, (i[0] + ixx, i[1] + iyy, i[2] + izz, i[3]))
        a = longitudinal(self.d, m, self.ref, Air(), self.trim)
        if apparent:
            a[1] = [x * m.mass / (m.mass + mzz) for x in a[1]]  # heave against the air too
        return eigenvalues(a), eigenvalues(lateral(self.d, m, self.ref, Air(), self.trim))

    def near(self, roots, want, tol):
        return min(abs(r - want) for r in roots) <= tol * abs(want)

    def test_with_the_apparent_mass(self):
        lon, lat = self.roots(apparent=True)
        for r in self.avl_lat:
            tol = 0.1 if abs(r.imag) > 1 else 0.02  # the Dutch roll's growth within 10%
            self.assertTrue(self.near(lat, r, tol), (r, lat))
        sp = max(self.avl_lon, key=abs)
        self.assertTrue(self.near(lon, sp, 0.03), (sp, lon))
        ph = min((r for r in self.avl_lon if r.imag > 0), key=abs)
        self.assertTrue(any(abs(r.imag - ph.imag) < 0.02 * ph.imag for r in lon), (ph, lon))

    def test_without_it_roll_and_short_period_are_faster(self):
        lon, lat = self.roots(apparent=False)
        roll = min(r.real for r in lat)
        self.assertLess(roll, 1.03 * min(r.real for r in self.avl_lat))
        spiral = [r for r in lat if abs(r.imag) < 1e-9 and abs(r) < 1.0][0]
        self.assertAlmostEqual(spiral.real, [r for r in self.avl_lat if abs(r) < 1.0][0].real, delta=0.003)


def fake_binary(folder: str) -> str:
    path = os.path.join(folder, "avl")
    with open(path, "w") as f:
        f.write('#!/bin/sh\nexec "%s" -I "%s" "$@"\n' % (sys.executable, FAKE))
    os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)
    return path


class Locate(unittest.TestCase):
    def setUp(self):
        self.saved = os.environ.get("CAD_AVL")
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)

    def tearDown(self):
        if self.saved is None:
            os.environ.pop("CAD_AVL", None)
        else:
            os.environ["CAD_AVL"] = self.saved

    def test_override_and_version(self):
        path = fake_binary(self.tmp.name)
        os.environ["CAD_AVL"] = path
        found = AVL.locate()
        self.assertEqual(found.binary, path)
        self.assertEqual(found.version, "3.40")

    def test_default_engines(self):
        """AVL for the stability when it is here, else the lattice; the
        same lattice when it does both."""
        from flight.analysis import default_engines

        saved = os.environ.get("CAD_FLOW5")
        self.addCleanup(
            lambda: os.environ.pop("CAD_FLOW5") if saved is None else os.environ.update(CAD_FLOW5=saved)
        )
        os.environ["CAD_FLOW5"] = os.path.join(self.tmp.name, "no-flow5")
        os.environ["CAD_AVL"] = fake_binary(self.tmp.name)
        polars, stability = default_engines()
        self.assertEqual((polars.name, stability.name), ("lattice", "AVL"))
        os.environ["CAD_AVL"] = os.path.join(self.tmp.name, "no-avl")
        polars, stability = default_engines()
        self.assertIs(polars, stability)

    def test_a_wrong_override_is_not_replaced(self):
        os.environ["CAD_AVL"] = os.path.join(self.tmp.name, "nothing")
        self.assertIsNone(AVL.locate())
        with self.assertRaises(EngineMissing) as e:
            AVL.require()
        self.assertEqual(e.exception.message, MISSING_MESSAGE)


class Engine(unittest.TestCase):
    """The engine against the stand-in program."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.engine = AVL(fake_binary(self.tmp.name), "3.40")
        self.ac = showcase_aircraft()
        self.ac.reference = reference(self.ac)
        for k in ("FAKE_AVL_SLEEP", "FAKE_AVL_FAIL"):
            self.addCleanup(os.environ.pop, k, None)
        saved = os.environ.get("DISPLAY")
        os.environ["DISPLAY"] = ":0"
        self.addCleanup(lambda: os.environ.pop("DISPLAY") if saved is None else os.environ.update(DISPLAY=saved))
        self.work = os.path.join(self.tmp.name, "work")

    def test_polar_and_stability(self):
        cases = [
            PolarCase("lift", [0.0, 4.0, 8.0], 12.0, {"pitch": -4.0}, viscous=False),
            StabilityCase("stab", {"pitch": -4.47}, speed=12.0),
        ]
        out = self.engine.run(self.ac, Air(), cases, self.work)
        lift = out["lift"]
        self.assertEqual(lift.error, "")
        self.assertEqual([p.alpha for p in lift.points], [0.0, 4.0, 8.0])
        self.assertTrue(all(p.speed == 12.0 for p in lift.points))
        self.assertIn(4.0, lift.span_loads)
        st = out["stab"]
        self.assertEqual(st.error, "")
        self.assertAlmostEqual(st.trim.alpha, 8.69638, places=4)
        self.assertAlmostEqual(st.trim.pitch, -3.97202, places=4)  # what AVL trimmed with
        self.assertAlmostEqual(st.trim.speed, 12.0, delta=0.01)
        self.assertAlmostEqual(st.neutral_point, 0.02711, places=5)
        self.assertEqual(len(st.eigenvalues), 8)
        self.assertEqual(max(st.eigenvalues[:4], key=abs).imag != 0, True)  # longitudinal first
        self.assertEqual(len(st.span_loads), 1)
        # never a display: no plot can open a window
        with open(os.path.join(self.work, "avl-stab", "fake_avl_display")) as f:
            self.assertEqual(f.read(), "none")
        with open(os.path.join(self.work, "avl-stab", "stability.in")) as f:
            self.assertIn("D1 D1 -3.97202", f.read())  # the second run at the found input

    def test_level_flight_skips_negative_lift(self):
        out = self.engine.run(self.ac, Air(), [PolarCase("p", [0.0, 4.0], None)], self.work)
        self.assertEqual(out["p"].skipped, [0.0])  # the recorded CL -0.09 there
        p = out["p"].points[0]
        self.assertAlmostEqual(p.speed, math.sqrt(2 * 0.8 * 9.80665 / (1.225 * self.ac.reference.area * p.CL)))

    def test_a_failure_says_why(self):
        os.environ["FAKE_AVL_FAIL"] = "1"
        out = self.engine.run(self.ac, Air(), [StabilityCase("s")], self.work)
        self.assertIn("Error reading file", out["s"].error)

    def test_timeout(self):
        os.environ["FAKE_AVL_SLEEP"] = "30"
        engine = AVL(self.engine.binary, "3.40", timeout=1.0)
        t = time.monotonic()
        out = engine.run(self.ac, Air(), [PolarCase("p", [0.0], 12.0)], self.work)
        self.assertIn("did not calculate", out["p"].error)
        self.assertLess(time.monotonic() - t, 15.0)

    def test_cancel(self):
        os.environ["FAKE_AVL_SLEEP"] = "30"
        cancel = threading.Event()
        threading.Timer(0.5, cancel.set).start()
        t = time.monotonic()
        with self.assertRaises(Cancelled):
            self.engine.run(self.ac, Air(), [PolarCase("p", [0.0], 12.0)], self.work, cancel=cancel)
        self.assertLess(time.monotonic() - t, 10.0)


if __name__ == "__main__":
    unittest.main()
