"""flow5 itself (skipped, saying so, when it is not installed): the
geometry it builds from the app's sections, lift slopes against theory
and the built-in lattice, and the showcase's whole analysis against the
research's numbers. A few seconds a
case; the whole module about half a minute."""

from __future__ import annotations

import math
import os
import re
import struct
import subprocess
import sys
import tempfile
import threading
import time
import unittest

import flight_helpers  # noqa: F401  (the import path)
from flight_helpers import NO_FLOW5_REASON, elliptic_wing, flow5_or_none, rectangular_wing, showcase_aircraft

from flight.analysis import Request, analyse
from flight.engine import PolarCase
from flight.flow5 import launcher, write_case
from flight.lattice import Lattice
from flight.model import Air, Aircraft, MassProperties, Station, Wing
from flight.sections import naca4
from flight.planform import reference

FLOW5 = flow5_or_none()


def read_stl(path):
    with open(path, "rb") as f:
        data = f.read()
    n = struct.unpack("<I", data[80:84])[0]
    pts = []
    for i in range(n):
        v = struct.unpack("<12f", data[84 + 50 * i : 84 + 50 * i + 48])
        pts += [v[3:6], v[6:9], v[9:12]]
    return pts


def flow5_running():
    out = subprocess.run(["/bin/ps", "-A", "-o", "command="], stdout=subprocess.PIPE).stdout.decode("utf-8", "replace")
    return [l for l in out.splitlines() if "flow5" in l and " -s " in l and "cad-flight" in l]


@unittest.skipIf(FLOW5 is None, NO_FLOW5_REASON)
class RealFlow5(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="cad-flight-")
        self.addCleanup(self.tmp.cleanup)

    def slope(self, ac):
        ac.reference = reference(ac)
        r = FLOW5.run(ac, Air(), [PolarCase("p", [0.0, 4.0], 15.0, viscous=False)], self.tmp.name)["p"]
        self.assertEqual(r.error, "")
        return (r.points[1].CL - r.points[0].CL) / math.radians(4.0)

    def test_the_geometry_it_builds(self):
        """flow5's own panels, exported: leading edges, chords, dihedral
        and a deflected elevon where the app's sections put them."""
        ac = showcase_aircraft()
        ac.reference = reference(ac)
        folder = os.path.join(self.tmp.name, "mesh")
        case = PolarCase("m", [2.0], 12.0, {"pitch": 10.0}, viscous=False)
        script = write_case(case, ac, Air(), folder, export_mesh=True)
        argv, outputs = FLOW5.command(script, folder)
        subprocess.run(argv, cwd=folder, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120)
        pts = read_stl(os.path.join(folder, "out", "run", "STL", "plane.stl"))
        for y in (0.0, 0.26):
            near = [p for p in pts if abs(p[1] - y) < 0.004]
            le = min(near, key=lambda p: p[0])
            s = y * 1000
            self.assertAlmostEqual(le[0], (-170 + s * math.tan(math.radians(35))) / 1000, delta=0.0005)
            self.assertAlmostEqual(le[2], s * math.tan(math.radians(3)) / 1000, delta=0.0005)
        # the elevon at y = 0.26 turned trailing edge down by about 9.3
        # degrees in the section (10 about a hinge swept 20 degrees)
        near = [p for p in pts if abs(p[1] - 0.26) < 0.004]
        le = min(near, key=lambda p: p[0])
        te = max(near, key=lambda p: p[0])
        chord = 0.2016
        drop = le[2] - te[2]
        self.assertAlmostEqual(math.degrees(math.asin(drop / (0.28 * chord))), 9.3, delta=0.6)
        ys = [p[1] for p in pts]
        self.assertAlmostEqual(max(ys), 0.45, delta=0.002)

    def test_twist_about_the_quarter_chord(self):
        """A twisted root and tip (washout) land where the stations say:
        flow5 twists a section about its quarter chord, from an untwisted
        leading edge (turned about the leading edge, this tip's would sit
        3.9 mm higher)."""
        foil = naca4("0012")
        root = Station((0.0, 0.0, 0.0), 0.3, 2.0, foil)
        tip = Station((0.15, 0.6, 0.05), 0.15, -6.0, foil)
        ac = Aircraft("twisted", [Wing("W", [root, tip])], mass=MassProperties(1.0, (0.08, 0, 0)))
        ac.reference = reference(ac)
        folder = os.path.join(self.tmp.name, "twist")
        script = write_case(PolarCase("t", [0.0], 12.0, viscous=False), ac, Air(), folder, export_mesh=True)
        argv, _ = FLOW5.command(script, folder)
        subprocess.run(argv, cwd=folder, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120)
        pts = read_stl(os.path.join(folder, "out", "run", "STL", "plane.stl"))
        for st in (root, tip):
            near = [p for p in pts if abs(p[1] - st.leading_edge[1]) < 0.003]
            le = min(near, key=lambda p: p[0])
            te = max(near, key=lambda p: p[0])
            for got, want in ((le, st.leading_edge), (te, st.trailing_edge)):
                self.assertAlmostEqual(got[0], want[0], delta=0.0005)
                self.assertAlmostEqual(got[2], want[2], delta=0.0005)
            self.assertAlmostEqual(math.degrees(math.atan2(le[2] - te[2], te[0] - le[0])), st.twist, delta=0.15)

    @unittest.skipUnless(sys.platform == "darwin" and os.path.exists("/usr/bin/lsappinfo"), "macOS's Dock only")
    def test_it_stays_out_of_the_dock(self):
        """Every flow5 a run starts is background only, as LaunchServices
        has it (``lsappinfo``): no Dock icon. Ones
        the user has open are not looked at."""
        app = FLOW5._bundle()
        self.assertIsNotNone(app)
        bundle = launcher(app)
        self.assertIsNotNone(bundle)
        seen = {}
        stop = threading.Event()

        def watch():
            while not stop.is_set():
                out = subprocess.run(["/usr/bin/lsappinfo", "list"], stdout=subprocess.PIPE).stdout
                for entry in re.split(r"\n\s*\d+\) ", "\n" + out.decode("utf-8", "replace")):
                    if 'bundle path="%s"' % bundle in entry:
                        pid = re.search(r"pid = (\d+)", entry)
                        kind = re.search(r'type="(\w+)"', entry)
                        if pid and kind:
                            seen.setdefault(pid.group(1), set()).add(kind.group(1))
                time.sleep(0.05)

        watcher = threading.Thread(target=watch, daemon=True)
        watcher.start()
        try:
            for _ in range(2):
                self.slope(rectangular_wing(6.0))
        finally:
            stop.set()
            watcher.join()
        self.assertGreater(len(seen), 0, "no flow5 was seen running")
        self.assertEqual(set().union(*seen.values()), {"BackgroundOnly"})

    def test_rectangular_wing_against_the_lattice(self):
        got = self.slope(rectangular_wing(6.0))
        case = PolarCase("p", [0.0, 4.0], 15.0, viscous=False)
        lattice = Lattice(20, 6).run(rectangular_wing(6.0), Air(), [case], "")["p"]
        ref = (lattice.points[1].CL - lattice.points[0].CL) / math.radians(4.0)
        self.assertAlmostEqual(got, ref, delta=0.02 * ref)

    def test_elliptic_wing_against_helmbold(self):
        got = self.slope(elliptic_wing(8.0))
        helmbold = 2 * math.pi * 8 / (2 + math.sqrt(68))
        self.assertAlmostEqual(got, helmbold, delta=0.03 * helmbold)

    def test_product_of_inertia(self):
        """flow5's CoG_Ixz is the app's Ixz, the integral of x z dm in
        aircraft axes (AVL's too, test_flight_avl_real): its own lateral
        eigenvalues with Ixz = +0.006 are the app's from its derivatives
        with the same sign, and far from them with the other."""
        from flight.engine import StabilityCase
        from flight.model import Trim
        from flight.modes import eigenvalues, lateral

        ixz = 0.006
        ac = showcase_aircraft(inertia=(0.022, 0.008, 0.030, ixz))
        ac.reference = reference(ac)
        st = FLOW5.run(ac, Air(), [StabilityCase("s", {"pitch": -4.47}, viscous=False)], self.tmp.name)["s"]
        self.assertEqual(st.error, "")
        theirs = st.eigenvalues[4:]  # lateral
        trim = Trim(st.trim.alpha, st.trim.speed, st.trim.CL, st.trim.CD)

        def worst(sign):
            m = MassProperties(0.8, ac.mass.cg, (0.022, 0.008, 0.030, sign * ixz))
            ours = eigenvalues(lateral(st.derivatives, m, ac.reference, Air(), trim))
            return max(min(abs(r - z) for r in ours) / max(abs(z), 0.01) for z in theirs)

        self.assertLess(worst(+1), 0.02)
        self.assertGreater(worst(-1), 0.1)

    def test_the_showcase(self):
        """The research's numbers: lift slope 3.65-3.72 /rad on the flat
        planform, neutral point 27.5% of the mean chord; and a whole
        analysis in seconds."""
        ac = showcase_aircraft()
        t = time.monotonic()
        r = analyse(FLOW5, ac, Request(alphas=[float(a) for a in range(0, 11, 2)], speed=12.0), self.tmp.name)
        took = time.monotonic() - t
        self.assertLess(took, 60.0)
        self.assertEqual(flow5_running(), [])
        pts = {p.alpha: p for p in r.polar}
        lift = (pts[4.0].CL - pts[0.0].CL) / math.radians(4.0)
        self.assertGreater(lift, 3.58)
        self.assertLess(lift, 3.72)
        self.assertAlmostEqual(r.reference.percent_mac(r.neutral_point), 27.5, delta=1.0)
        self.assertAlmostEqual(r.reference.percent_mac(r.engine_neutral_point), 27.5, delta=1.0)
        self.assertLess(r.control_power["pitch"].Cm, 0.0)
        self.assertGreater(r.control_power["roll"].Cl, 0.0)
        self.assertAlmostEqual(r.cruise.speed, 12.0, delta=0.3)
        self.assertLess(r.cruise.pitch, 0.0)
        self.assertEqual(len(r.engine_eigenvalues), 8)
        self.assertEqual(len(r.modes), 5)
        # profile drag at the sections' own Reynolds numbers (1e5 to 3e5)
        self.assertGreater(pts[4.0].CD_profile, 0.005)
        self.assertLess(pts[4.0].CD_profile, 0.02)
        loads = r.span_load[0]
        self.assertGreater(max(loads.reynolds), 2 * min(loads.reynolds))


if __name__ == "__main__":
    unittest.main()
