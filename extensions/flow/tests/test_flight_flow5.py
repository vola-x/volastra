"""flow5 as a flight engine, without flow5: the files written for it,
its outputs read back (real flow5 7.54 outputs, fixtures/flow5), and the
engine run against a stand-in program that answers as flow5 does
(fixtures/flow5/fake_flow5.py), cancel included."""

from __future__ import annotations

import math
import os
import plistlib
import stat
import sys
import tempfile
import threading
import time
import unittest
import xml.etree.ElementTree as ET
from unittest import mock

import flight_helpers
from flight_helpers import showcase_aircraft

import flight.flow5 as flow5_module
import wire

from flow.foam import Cancelled
from flight.engine import EngineMissing, PolarCase, StabilityCase
from flight.flow5 import (
    MISSING_MESSAGE,
    Flow5,
    NO_TRANSFORM,
    _ranges,
    derivatives_from,
    launcher,
    parse_eigenvalues,
    parse_operating_point,
    parse_polar,
    write_case,
)
from flight.model import Air
from flight.planform import reference

FIXTURES = os.path.join(flight_helpers.HERE, "fixtures", "flow5")
FAKE = os.path.join(FIXTURES, "fake_flow5.py")


def tag(root, path):
    node = root
    for name in path.split("/"):
        node = next(c for c in node if c.tag.lower() == name.lower())
    return (node.text or "").strip()


class Writing(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.ac = showcase_aircraft()
        self.ac.reference = reference(self.ac)

    def test_a_level_polar_case(self):
        folder = os.path.join(self.tmp.name, "polar")
        script = write_case(PolarCase("polar", [-2.0, 0.0, 2.0, 4.0], None), self.ac, Air(), folder)
        root = ET.parse(script).getroot()
        self.assertEqual(root.tag, "xflscript")
        self.assertEqual(tag(root, "Plane_Analysis/Plane_Analysis_Data/T12_Range"), "-2, 4, 2")
        self.assertEqual(tag(root, "Metadata/project_file_name"), "run")
        polar = ET.parse(os.path.join(folder, "polar.xml")).getroot()
        self.assertEqual(polar.tag, "xflPlanePolar")  # case and all
        self.assertEqual(tag(polar, "Polar/Type"), "FIXEDLIFTPOLAR")
        self.assertEqual(tag(polar, "Polar/Reference_Dimensions/Reference_Dimensions"), "CUSTOM")
        self.assertAlmostEqual(float(tag(polar, "Polar/Reference_Dimensions/Reference_Area")), 0.19575)
        self.assertEqual(tag(polar, "Polar/Inertia/Mass"), "0.8")
        self.assertEqual(tag(polar, "Polar/Use_plane_inertia"), "false")
        self.assertEqual(tag(polar, "Polar/Viscous_Analysis/XFoil_OnTheFly"), "true")

    def test_the_plane_from_its_sections(self):
        folder = os.path.join(self.tmp.name, "p")
        write_case(PolarCase("p", [0.0], 12.0, {"pitch": 5.0}), self.ac, Air(), folder)
        plane = ET.parse(os.path.join(folder, "plane.xml")).getroot()
        self.assertEqual(plane.tag, "xflplane")
        wing = next(c for c in plane.find("Plane") if c.tag == "wing")
        self.assertEqual(tag(wing, "Type"), "MAINWING")
        self.assertEqual(tag(wing, "symmetric"), "true")  # pitch: both alike
        sections = list(wing.find("Sections"))
        # root, the elevons' two ends (two stations each), tip
        self.assertEqual(len(sections), 6)
        ys = [float(tag(s, "y_position")) for s in sections]
        # span along the wing (3 degrees of dihedral), not projected
        self.assertAlmostEqual(ys[-1], 0.45 / math.cos(math.radians(3.0)), places=6)
        self.assertAlmostEqual(float(tag(sections[0], "Dihedral")), 3.0, places=6)
        # the leading edge's sweep, from the wing's root
        self.assertAlmostEqual(float(tag(sections[-1], "xOffset")), 0.45 * math.tan(math.radians(35.0)), places=6)
        self.assertEqual(tag(sections[0], "x_number_of_panels"), "40")
        # deflected airfoils inside the elevons, the plain one outside
        foils = [tag(s, "Right_Side_FoilName") for s in sections]
        self.assertEqual(foils[0], foils[1])
        self.assertNotEqual(foils[1], foils[2])
        self.assertEqual(foils[2], foils[3])
        self.assertEqual(foils[4], foils[0])
        for name in set(foils):
            with open(os.path.join(folder, name + ".dat")) as f:
                self.assertEqual(f.readline().strip(), name)

    def test_roll_makes_the_halves_differ(self):
        folder = os.path.join(self.tmp.name, "r")
        write_case(PolarCase("r", [0.0], 12.0, {"roll": 5.0}), self.ac, Air(), folder)
        wing = next(c for c in ET.parse(os.path.join(folder, "plane.xml")).getroot().find("Plane") if c.tag == "wing")
        self.assertEqual(tag(wing, "symmetric"), "false")
        mid = list(wing.find("Sections"))[2]
        self.assertNotEqual(tag(mid, "Left_Side_FoilName"), tag(mid, "Right_Side_FoilName"))

    def test_stability_case(self):
        folder = os.path.join(self.tmp.name, "s")
        script = write_case(StabilityCase("s"), self.ac, Air(), folder)
        root = ET.parse(script).getroot()
        self.assertEqual(tag(root, "Plane_Analysis/Plane_Analysis_Data/T7_Range"), "0, 0, 1")
        polar = ET.parse(os.path.join(folder, "polar.xml")).getroot()
        self.assertEqual(tag(polar, "Polar/Type"), "STABILITYPOLAR")
        self.assertEqual(tag(polar, "Polar/Inertia/CoG_Ixx"), "0.022")

    def test_careful_doubles_the_strips(self):
        def strips(detail):
            folder = os.path.join(self.tmp.name, detail)
            write_case(PolarCase("p", [0.0], 12.0, detail=detail), self.ac, Air(), folder)
            plane = ET.parse(os.path.join(folder, "plane.xml")).getroot().find("Plane")
            wing = next(c for c in plane if c.tag == "wing")
            return sum(int(tag(s, "y_number_of_panels")) for s in list(wing.find("Sections"))[:-1])

        self.assertGreaterEqual(strips("careful"), 2 * strips("quick") - 4)

    def test_level_flight_needs_a_mass(self):
        self.ac.mass = None
        with self.assertRaises(ValueError):
            write_case(PolarCase("p", [0.0], None), self.ac, Air(), os.path.join(self.tmp.name, "x"))

    def test_ranges(self):
        self.assertEqual(_ranges([0, 2, 4, 6]), [(0, 6, 2)])
        self.assertEqual(_ranges([1.0]), [(1.0, 1.0, 1.0)])
        self.assertEqual(_ranges([0, 1, 5]), [(0, 0, 1.0), (1, 1, 1.0), (5, 5, 1.0)])


class Reading(unittest.TestCase):
    def test_a_polar(self):
        rows = parse_polar(os.path.join(FIXTURES, "fixed", "polar.csv"))
        self.assertEqual([r["α (°)"] for r in rows], [0.0, 4.0, 8.0])
        self.assertIn("Extra drag (N)", rows[0])  # a header with a space in it
        slope = (rows[1]["CL"] - rows[0]["CL"]) / math.radians(4.0)
        self.assertAlmostEqual(slope, 3.64, delta=0.02)

    def test_a_level_polar(self):
        rows = parse_polar(os.path.join(FIXTURES, "level", "polar.csv"))
        self.assertEqual(len(rows), 13)  # -2 and -1 refused: negative lift
        speeds = [r["V (m/s)"] for r in rows]
        self.assertEqual(speeds, sorted(speeds, reverse=True))

    def test_an_operating_point(self):
        opp = parse_operating_point(os.path.join(FIXTURES, "fixed", "opp-4.csv"))
        v = opp["values"]
        self.assertEqual(v["α"], 4.0)
        self.assertEqual(v["VInf(m/s)"], 12.0)
        self.assertIn("CL", v)
        (wing,) = opp["tables"]
        rows = opp["tables"][wing]
        self.assertEqual(len(rows), 64)  # both halves' strips
        self.assertIn("Re", rows[0])
        self.assertLess(rows[0]["y(m)"], 0.0)

    def test_stability(self):
        opp = parse_operating_point(os.path.join(FIXTURES, "stability", "opp.csv"))
        d = derivatives_from(opp["values"])
        # flow5's "CLa" is along its Z: minus the lift slope
        self.assertAlmostEqual(d["CL_a"], 3.5835, places=4)
        self.assertAlmostEqual(d["CL_q"], 4.194, places=3)
        self.assertLess(d["Cm_a"], 0.0)
        self.assertLess(d["Cl_p"], 0.0)
        with open(os.path.join(FIXTURES, "stability", "log.txt"), encoding="utf-8") as f:
            ev = parse_eigenvalues(f.read())
        self.assertEqual(len(ev), 8)
        self.assertAlmostEqual(ev[0], complex(-6.683, -13.14))
        self.assertAlmostEqual(ev[4], complex(-8.661, 0.0))


def fake_binary(folder: str) -> str:
    """An executable that runs the fake flow5 with this interpreter."""
    path = os.path.join(folder, "flow5")
    with open(path, "w") as f:
        f.write('#!/bin/sh\nexec "%s" -I "%s" "$@"\n' % (sys.executable, FAKE))
    os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)
    return path


class Locate(unittest.TestCase):
    def setUp(self):
        self.saved = os.environ.get("CAD_FLOW5")
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)

    def tearDown(self):
        if self.saved is None:
            os.environ.pop("CAD_FLOW5", None)
        else:
            os.environ["CAD_FLOW5"] = self.saved

    def test_override(self):
        path = fake_binary(self.tmp.name)
        os.environ["CAD_FLOW5"] = path
        found = Flow5.locate()
        self.assertIsNotNone(found)
        self.assertEqual(found.binary, path)
        self.assertIsNone(found._bundle())  # not an app: run directly

    def test_a_wrong_override_is_not_replaced(self):
        os.environ["CAD_FLOW5"] = os.path.join(self.tmp.name, "nothing")
        self.assertIsNone(Flow5.locate())
        with self.assertRaises(EngineMissing) as e:
            Flow5.require()
        self.assertEqual(e.exception.message, MISSING_MESSAGE)

    def test_an_app_is_started_hidden(self):
        app = os.path.join(self.tmp.name, "flow5.app", "Contents", "MacOS")
        os.makedirs(app)
        binary = fake_binary(app)
        f5 = Flow5(binary, "7.54")
        argv, outputs = f5.command("/x/script.xml", "/x")
        if sys.platform == "darwin":
            self.assertEqual(argv[:6], ["/usr/bin/open", "-g", "-j", "-n", "-W", "-o"])
            self.assertIn(os.path.realpath(os.path.join(self.tmp.name, "flow5.app")), argv)
            self.assertEqual(argv[-3:], ["-p", "-s", "/x/script.xml"])
            self.assertEqual(len(outputs), 2)
        else:
            self.assertEqual(argv, [binary, "-p", "-s", "/x/script.xml"])


def fake_app(folder: str, version: str = "7.54") -> str:
    """A flow5.app as the real one is laid out: its Info.plist (documents
    and all), the binary, frameworks, resources and its signature."""
    app = os.path.join(folder, "flow5.app")
    contents = os.path.join(app, "Contents")
    for d in ("MacOS", "Frameworks", "PlugIns", "Resources", "_CodeSignature"):
        os.makedirs(os.path.join(contents, d), exist_ok=True)
    fake_binary(os.path.join(contents, "MacOS"))
    info = {
        "CFBundleExecutable": "flow5",
        "CFBundleIdentifier": "tech.cere-aero.flow5",
        "CFBundleName": "flow5",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version,
        "CFBundleDocumentTypes": [{"CFBundleTypeExtensions": ["fl5"], "CFBundleTypeRole": "Editor"}],
        "UTExportedTypeDeclarations": [{"UTTypeIdentifier": "fl5.cere-aero.tech"}],
    }
    with open(os.path.join(contents, "Info.plist"), "wb") as f:
        plistlib.dump(info, f)
    with open(os.path.join(contents, "PkgInfo"), "w") as f:
        f.write("APPLflow5")
    return app


def snapshot(app: str):
    """Every path in ``app`` with what could change: size, mtime, links."""
    out = {}
    for root, dirs, files in os.walk(app):
        for name in dirs + files:
            st = os.lstat(os.path.join(root, name))
            out[os.path.join(root, name)] = (st.st_size, st.st_mtime_ns, st.st_nlink, st.st_ino)
    return out


class Launcher(unittest.TestCase):
    """The background-only bundle flow5 is launched through on macOS, so
    it never shows in the Dock."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.app = fake_app(os.path.join(self.tmp.name, "Applications"))
        self.cache = os.path.join(self.tmp.name, "Caches", "CAD")

    def info(self, bundle):
        with open(os.path.join(bundle, "Contents", "Info.plist"), "rb") as f:
            return plistlib.load(f)

    def test_background_only_and_flow5_itself(self):
        before = snapshot(self.app)
        bundle = launcher(self.app, self.cache)
        self.assertIsNotNone(bundle)
        self.assertTrue(bundle.startswith(os.path.join(self.cache, "flow5") + os.sep))
        self.assertTrue(bundle.endswith("flow5.app"))
        info = self.info(bundle)
        self.assertIs(info["LSBackgroundOnly"], True)
        self.assertEqual(info["CFBundleIdentifier"], "tech.cere-aero.flow5." + wire.APP.lower())
        self.assertEqual(info["CFBundleShortVersionString"], "7.54")
        # a project double-clicked opens in flow5, not here
        self.assertNotIn("CFBundleDocumentTypes", info)
        self.assertNotIn("UTExportedTypeDeclarations", info)
        real = os.path.realpath(self.app)
        exe = os.path.join(bundle, "Contents", "MacOS", "flow5")
        self.assertTrue(os.path.islink(exe))
        self.assertEqual(os.readlink(exe), os.path.join(real, "Contents", "MacOS", "flow5"))
        for name in ("Frameworks", "PlugIns", "Resources", "PkgInfo"):
            self.assertEqual(os.readlink(os.path.join(bundle, "Contents", name)), os.path.join(real, "Contents", name))
        self.assertFalse(os.path.lexists(os.path.join(bundle, "Contents", "_CodeSignature")))
        # nothing in flow5.app written, hard-linked or copied
        self.assertEqual(snapshot(self.app), before)
        self.assertEqual(os.listdir(os.path.dirname(bundle)), ["flow5.app"])

    def test_kept_and_made_anew_when_flow5_changes(self):
        bundle = launcher(self.app, self.cache)
        plist = os.path.join(bundle, "Contents", "Info.plist")
        ino = os.stat(plist).st_ino
        self.assertEqual(launcher(self.app, self.cache), bundle)
        self.assertEqual(os.stat(plist).st_ino, ino)
        fake_app(os.path.join(self.tmp.name, "Applications"), version="7.60")
        self.assertEqual(launcher(self.app, self.cache), bundle)
        self.assertEqual(self.info(bundle)["CFBundleShortVersionString"], "7.60")
        self.assertEqual(os.listdir(os.path.dirname(bundle)), ["flow5.app"])

    def test_an_info_plist_without_its_executable(self):
        """flow5 7.54's names none: the bundle's name is the executable's."""
        path = os.path.join(self.app, "Contents", "Info.plist")
        with open(path, "rb") as f:
            info = plistlib.load(f)
        del info["CFBundleExecutable"]
        with open(path, "wb") as f:
            plistlib.dump(info, f)
        bundle = launcher(self.app, self.cache)
        self.assertIsNotNone(bundle)
        self.assertNotIn("CFBundleExecutable", self.info(bundle))
        self.assertTrue(os.path.islink(os.path.join(bundle, "Contents", "MacOS", "flow5")))

    def test_one_per_flow5(self):
        other = fake_app(os.path.join(self.tmp.name, "Elsewhere"))
        self.assertNotEqual(launcher(self.app, self.cache), launcher(other, self.cache))

    def test_made_once_by_many_at_once(self):
        got = []
        threads = [threading.Thread(target=lambda: got.append(launcher(self.app, self.cache))) for _ in range(8)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        self.assertEqual(len(set(got)), 1)
        self.assertIsNotNone(got[0])
        self.assertEqual(os.listdir(os.path.dirname(got[0])), ["flow5.app"])

    def test_none_when_it_cannot_be_made(self):
        os.makedirs(os.path.dirname(self.cache))
        with open(self.cache, "w") as f:
            f.write("a file where the folder would go")
        self.assertIsNone(launcher(self.app, self.cache))
        os.remove(os.path.join(self.app, "Contents", "Info.plist"))
        self.assertIsNone(launcher(self.app, os.path.join(self.tmp.name, "cache2")))

    def test_the_command_launches_through_it(self):
        binary = os.path.join(self.app, "Contents", "MacOS", "flow5")
        with mock.patch.object(flow5_module, "CACHE_DIR", self.cache):
            argv, outputs = Flow5(binary, "7.54").command("/x/script.xml", "/x")
        if sys.platform != "darwin":
            self.assertEqual(argv, [binary, "-p", "-s", "/x/script.xml"])
            return
        self.assertEqual(argv[:6], ["/usr/bin/open", "-g", "-j", "-n", "-W", "-o"])
        self.assertEqual(argv[argv.index("--env") + 1], NO_TRANSFORM + "=1")
        self.assertEqual(argv[argv.index("-a") + 1], launcher(self.app, self.cache))
        self.assertEqual(argv[-3:], ["-p", "-s", "/x/script.xml"])
        self.assertEqual(len(outputs), 2)


class Engine(unittest.TestCase):
    """The engine against the stand-in program."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.engine = Flow5(fake_binary(self.tmp.name), "7.54")
        self.ac = showcase_aircraft()
        self.ac.reference = reference(self.ac)
        for k in ("FAKE_FLOW5_SLEEP", "FAKE_FLOW5_FAIL", "FAKE_FLOW5_LOSE_LOG"):
            self.addCleanup(os.environ.pop, k, None)

    def test_polar_and_stability(self):
        cases = [PolarCase("lift", [0.0, 4.0, 8.0], 12.0, {}, viscous=False), StabilityCase("stab", {"pitch": -4.47})]
        out = self.engine.run(self.ac, Air(), cases, os.path.join(self.tmp.name, "work"))
        lift = out["lift"]
        self.assertEqual(lift.error, "")
        self.assertEqual([p.alpha for p in lift.points], [0.0, 4.0, 8.0])
        self.assertEqual(lift.skipped, [])
        self.assertIn(4.0, lift.span_loads)
        self.assertAlmostEqual(lift.points[1].speed, 12.0)
        st = out["stab"]
        self.assertEqual(st.error, "")
        self.assertAlmostEqual(st.trim.speed, 12.077, places=3)
        self.assertAlmostEqual(st.trim.alpha, 8.80133, places=4)
        self.assertAlmostEqual(st.neutral_point, 0.027803, places=5)
        self.assertEqual(len(st.eigenvalues), 8)
        self.assertAlmostEqual(st.derivatives["CL_a"], 3.5835, places=4)

    def test_angles_it_refuses_are_skipped(self):
        case = PolarCase("p", [float(a) for a in range(-2, 13)], None)
        out = self.engine.run(self.ac, Air(), [case], os.path.join(self.tmp.name, "w"))
        self.assertEqual(out["p"].skipped, [-2.0, -1.0])

    def test_a_lost_log_is_run_again(self):
        """flow5 can drop the end of its log, the eigenvalues with it: the stability run is run again, twice at
        most."""
        case = StabilityCase("stab", {"pitch": -4.47})
        os.environ["FAKE_FLOW5_LOSE_LOG"] = "2"
        st = self.engine.run(self.ac, Air(), [case], os.path.join(self.tmp.name, "twice"))["stab"]
        self.assertEqual(len(st.eigenvalues), 8)
        folder = os.path.join(self.tmp.name, "twice", "stab")
        with open(folder + ".fake_lost") as f:
            self.assertEqual(f.read(), "2")
        with open(os.path.join(folder, "flow5.log"), encoding="utf-8") as f:
            # the last run's alone: each run's starts with "$ <command>"
            self.assertEqual(sum(1 for line in f if line.startswith("$ " + self.engine.binary)), 1)
        os.environ["FAKE_FLOW5_LOSE_LOG"] = "3"
        st = self.engine.run(self.ac, Air(), [case], os.path.join(self.tmp.name, "thrice"))["stab"]
        self.assertEqual(st.eigenvalues, [])
        self.assertIsNotNone(st.derivatives)
        self.assertEqual(st.error, "")

    def test_a_refused_polar_says_why(self):
        os.environ["FAKE_FLOW5_FAIL"] = "1"
        out = self.engine.run(self.ac, Air(), [PolarCase("p", [0.0], 12.0)], os.path.join(self.tmp.name, "w"))
        self.assertIn("reference area", out["p"].error)

    def test_cancel(self):
        os.environ["FAKE_FLOW5_SLEEP"] = "30"
        cancel = threading.Event()
        threading.Timer(0.5, cancel.set).start()
        t = time.monotonic()
        with self.assertRaises(Cancelled):
            case = PolarCase("p", [0.0], 12.0)
            self.engine.run(self.ac, Air(), [case], os.path.join(self.tmp.name, "w"), cancel=cancel)
        self.assertLess(time.monotonic() - t, 10.0)


if __name__ == "__main__":
    unittest.main()
