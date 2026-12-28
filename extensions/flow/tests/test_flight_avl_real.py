"""AVL itself (skipped, saying so, when it is not installed): the
referee wing's derivatives, where a straight wing's roll from sideslip
comes from, the signs with a fin and the controls, the product of
inertia's convention, and the showcase's whole analysis with AVL for the
stability. Each AVL run is under a
second; the module about ten."""

from __future__ import annotations

import math
import os
import tempfile
import threading
import unittest

import flight_helpers  # noqa: F401  (the import path)
from flight_helpers import rectangular_wing, showcase_aircraft
from test_flight_lattice import AVL_REFEREE, referee_wing

from flight.analysis import Request, analyse
from flight.avl import AVL, parse_apparent_mass, parse_modes, parse_values, write_case
from flight.engine import PolarCase, StabilityCase
from flight.lattice import Lattice
from flight.model import Aircraft, Air, MassProperties, Station, Trim, Wing
from flight.modes import eigenvalues, lateral
from flight.planform import reference
from flight.sections import naca4

FOUND = AVL.locate()
NO_AVL = "AVL is not installed (web.mit.edu/drela/Public/web/avl), or CAD_AVL does not point to it"


@unittest.skipIf(FOUND is None, NO_AVL)
class RealAVL(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="cad-avl-")
        self.addCleanup(self.tmp.cleanup)

    def stability(self, ac, case=None):
        ac.reference = ac.reference or reference(ac)
        st = FOUND.run(ac, Air(), [case or StabilityCase("s", viscous=False)], self.tmp.name)["s"]
        self.assertEqual(st.error, "")
        return st

    def test_the_referee_wing(self):
        """The wing AVL was first run on by hand (its own NACA 0012 and a
        control for the reflex; here the reflexed airfoil's coordinates):
        the same derivatives within 7% (the cross terms grow with the
        lift, which comes out 3% higher here, 0.726)."""
        st = self.stability(referee_wing())
        self.assertAlmostEqual(st.trim.CL, 0.707, delta=0.03)
        for k, want in AVL_REFEREE.items():
            self.assertAlmostEqual(st.derivatives[k], want, delta=max(0.07 * abs(want), 0.001), msg=k)
        self.assertAlmostEqual(st.neutral_point, 0.0484, delta=0.0005)

    def test_roll_from_sideslip_comes_from_the_trailing_legs(self):
        """On a flat, unswept wing AVL's roll from sideslip is the force
        of the crossflow on the trailing vortices where they lie on the
        wing: with those forces off (its option T) there is none; with
        them, -CL (x_te - x_cp) / b in body axes, so it grows with the
        lift (x_cp at the quarter chord on a plain section)."""
        ac = rectangular_wing(6.0)  # NACA 0012, the CG at the quarter chord
        ac.reference = reference(ac)
        folder = os.path.join(self.tmp.name, "legs")
        write_case(StabilityCase("s"), ac, Air(), folder)
        off = "PLOP\nG\n\nLOAD aircraft.avl\nOPER\nO\nT\n\nA A 6\nX\nST\nst.txt\n\nQUIT\n"
        status, _ = FOUND._avl(folder, off, "off", threading.Event())
        self.assertEqual(status, 0)
        with open(os.path.join(folder, "st.txt")) as f:
            v = parse_values(f.read())
        self.assertAlmostEqual(v["Clb"], 0.0, delta=1e-5)
        # with them: from the roll moment at sideslip either way
        cases = [PolarCase(k, [2.0, 8.0], 12.0, beta=b, viscous=False) for k, b in (("+", 2.0), ("-", -2.0))]
        out = FOUND.run(ac, Air(), cases, self.tmp.name)
        for plus, minus in zip(out["+"].points, out["-"].points):
            clb = (plus.Cl - minus.Cl) / math.radians(4.0)
            body = -plus.CL * 0.75 * 0.2 / ac.reference.span
            self.assertAlmostEqual(clb, body * math.cos(math.radians(plus.alpha)), delta=0.04 * abs(body))

    def test_signs_with_a_fin(self):
        """A fin behind the CG: sideslip (the air from the right) pushes
        it left and turns the nose into the wind, in AVL and in the
        built-in lattice alike."""
        foil = naca4("0009")
        wing = rectangular_wing(6.0).wings[0]
        # cut at one height each (dihedral 90: the span runs up)
        stations = [Station((0.5, 0.0, 0.0), 0.15, 0.0, foil, 90.0), Station((0.55, 0.0, 0.18), 0.1, 0.0, foil, 90.0)]
        fin = Wing("Fin", stations, False, "fin")
        ac = Aircraft("finned", [wing, fin], mass=MassProperties(1.0, (0.05, 0, 0), (0.06, 0.01, 0.07, 0.0)))
        ac.reference = reference(ac)
        case = [PolarCase("p", [3.0], 12.0, beta=4.0, viscous=False)]
        for engine in (FOUND, Lattice(12, 6)):
            p = engine.run(ac, Air(), case, self.tmp.name)["p"].points[0]
            self.assertLess(p.CY, 0.0, engine.name)
            self.assertGreater(p.Cn, 0.0, engine.name)

    def test_signs_of_the_controls(self):
        ac = showcase_aircraft()
        ac.reference = reference(ac)
        inputs = (("0", {}), ("p", {"pitch": 5.0}), ("r", {"roll": 5.0}))
        out = FOUND.run(ac, Air(), [PolarCase(k, [2.0], 12.0, i, viscous=False) for k, i in inputs], self.tmp.name)
        base, pitch, roll = out["0"].points[0], out["p"].points[0], out["r"].points[0]
        self.assertGreater(pitch.CL, base.CL)  # trailing edges down: more lift
        self.assertLess(pitch.Cm, base.Cm)  # and nose down
        self.assertGreater(roll.Cl, 0.0)  # a right roll
        self.assertAlmostEqual(roll.CL, base.CL, delta=0.002)

    def test_product_of_inertia(self):
        """AVL's mass file takes Ixz as the integral of x z dm in its
        geometry axes (two point masses give the tensor one item with that
        Ixz gives), and its eigenvalues with a real Ixz are the app's
        lateral modes' with the same sign (and the air's apparent mass,
        which AVL adds), not with the other."""
        folder = os.path.join(self.tmp.name, "mass")
        write_case(StabilityCase("s"), rectangular_wing(6.0), Air(), folder)
        head = "Lunit = 1.0 m\nMunit = 1.0 kg\nTunit = 1.0 s\ng = 9.80665\nrho = 1.225\n"
        files = {
            "points": head + "0.5 0.13 0 0.05 0.03 0.002 0.032 0 0 0\n0.5 -0.07 0 -0.05 0.03 0.002 0.032 0 0 0\n",
            "one": head + "1.0 0.03 0 0 0.0625 0.0165 0.074 0 0.005 0\n",
        }
        printed = {}
        for name, text in files.items():
            with open(os.path.join(folder, name + ".mass"), "w") as f:
                f.write(text)
            commands = "PLOP\nG\n\nLOAD aircraft.avl\nMASS %s.mass\nQUIT\n" % name
            _, log = FOUND._avl(folder, commands, name, threading.Event())
            line = next(l for l in log.splitlines() if "Ixx -Ixy -Ixz" in l)
            printed[name] = [float(w) for w in line.split("|")[1].split()]
        self.assertEqual(printed["points"], printed["one"])
        self.assertAlmostEqual(printed["one"][2], -0.005)  # the tensor's entry is -Ixz

        ixz = 0.006
        ac = showcase_aircraft(inertia=(0.022, 0.008, 0.030, ixz))
        ac.reference = reference(ac)
        st = self.stability(ac, StabilityCase("s", {"pitch": -4.47}, speed=12.0))
        with open(os.path.join(self.tmp.name, "avl-s", "stability.log")) as f:
            log = f.read()
        mzz, ax, ay, az = parse_apparent_mass(log)
        _, theirs = parse_modes(log)
        trim = Trim(st.trim.alpha, st.trim.speed, st.trim.CL, st.trim.CD)

        def worst(sign):
            m = MassProperties(0.8, ac.mass.cg, (0.022 + ax, 0.008 + ay, 0.030 + az, sign * ixz))
            ours = eigenvalues(lateral(st.derivatives, m, ac.reference, Air(), trim))
            return max(min(abs(r - z) / abs(z) for r in ours) for z in theirs)

        self.assertLess(worst(+1), 0.03)
        self.assertGreater(worst(-1), 0.2)

    def test_the_showcase(self):
        """The whole analysis, polars on the built-in lattice and the
        stability on AVL: AVL's own eigenvalues against the app's modes
        from its derivatives (AVL's include the air's apparent mass, some
        5% on the roll and the short period)."""
        ac = showcase_aircraft()
        request = Request(alphas=[float(a) for a in range(0, 11, 2)], speed=12.0)
        r = analyse(Lattice(), ac, request, self.tmp.name, stability=FOUND)
        self.assertEqual(r.stability_engine, "AVL")
        self.assertIn("Stability and flight modes calculated by AVL", r.computed_by[1])
        self.assertEqual(r.rough_modes, {})
        self.assertAlmostEqual(r.stability_trim.speed, 12.0, delta=0.05)
        self.assertAlmostEqual(r.reference.percent_mac(r.engine_neutral_point), 27.5, delta=1.0)
        self.assertEqual(len(r.engine_eigenvalues), 8)
        theirs = r.engine_eigenvalues
        for m, tol in (("short period", 0.08), ("roll", 0.08), ("dutch roll", 0.15), ("spiral", 0.15)):
            mode = r.mode(m)
            z = complex(mode.real, mode.imag)
            self.assertLess(min(abs(t - z) for t in theirs), tol * abs(z), m)
        self.assertFalse(r.mode("dutch roll").stable)  # no fins in the model


if __name__ == "__main__":
    unittest.main()
