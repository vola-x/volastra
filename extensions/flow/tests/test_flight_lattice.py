"""The built-in vortex lattice (the stand-in engine) against theory and
against flow5's numbers for the same wings."""

from __future__ import annotations

import math
import unittest

import flight_helpers  # noqa: F401  (the import path)
from flight_helpers import elliptic_wing, rectangular_wing, showcase_aircraft, showcase_airfoil

from flight.engine import PolarCase, StabilityCase
from flight.lattice import Lattice
from flight.model import Air, Aircraft, MassProperties, Station, Wing
from flight.planform import reference
from flight.sections import deflect, naca4


def slope(engine, ac, a0=0.0, a1=4.0):
    ac.reference = reference(ac)
    r = engine.run(ac, Air(), [PolarCase("p", [a0, a1], 12.0, viscous=False)], "")["p"]
    return (r.points[1].CL - r.points[0].CL) / math.radians(a1 - a0), r.points[0]


class Lift(unittest.TestCase):
    def test_elliptic_wing_against_lifting_surface_theory(self):
        # Helmbold: 2 pi A / (2 + sqrt(A^2 + 4)) = 4.91 at A = 8; the
        # lifting line's 2 pi A / (A + 2) = 5.03 is an upper bound
        got, _ = slope(Lattice(16, 4), elliptic_wing(8.0))
        helmbold = 2 * math.pi * 8 / (2 + math.sqrt(68))
        self.assertAlmostEqual(got, helmbold, delta=0.03 * helmbold)
        self.assertLess(got, 2 * math.pi * 8 / 10)

    def test_rectangular_wing_against_flow5(self):
        # flow5 7.54, 400 panels: 4.277 /rad
        got, _ = slope(Lattice(16, 4), rectangular_wing(6.0))
        self.assertAlmostEqual(got, 4.277, delta=0.02 * 4.277)

    def test_showcase_against_flow5(self):
        # flow5: 3.643 /rad; DATCOM 3.72; the research's lattice 3.65-3.71
        got, _ = slope(Lattice(12, 6), showcase_aircraft())
        self.assertAlmostEqual(got, 3.643, delta=0.03 * 3.643)

    def test_thin_airfoil_theory_on_a_long_wing(self):
        # the showcase's section on an aspect ratio 30 wing: zero lift at
        # -0.114 degrees, Cm about the quarter chord 0.0133 (thin-airfoil
        # theory's integrals of its camber line)
        foil = showcase_airfoil()
        c, semi = 0.2, 3.0
        wing = Wing("W", [Station((0, 0, 0), c, 0, foil), Station((0, semi, 0), c, 0, foil)])
        ac = Aircraft("long", [wing], mass=MassProperties(1.0, (0.05, 0, 0)))
        cla, p0 = slope(Lattice(6, 12), ac)
        self.assertAlmostEqual(-math.degrees(p0.CL / cla), -0.114, delta=0.02)
        self.assertAlmostEqual(p0.Cm, 0.0133, delta=0.0008)


class Controls(unittest.TestCase):
    def test_signs(self):
        ac = showcase_aircraft()
        ac.reference = reference(ac)
        e = Lattice(10, 4)
        inputs = (("0", {}), ("p", {"pitch": 5.0}), ("r", {"roll": 5.0}))
        cases = [PolarCase(k, [2.0], 12.0, inp, viscous=False) for k, inp in inputs]
        out = e.run(ac, Air(), cases, "")
        base, pitch, roll = out["0"].points[0], out["p"].points[0], out["r"].points[0]
        self.assertGreater(pitch.CL, base.CL)  # trailing edges down: more lift
        self.assertLess(pitch.Cm, base.Cm)  # and nose down
        self.assertGreater(roll.Cl, 0.0)  # a right roll
        self.assertLess(roll.Cn, 0.0)  # with adverse yaw
        # equal and opposite, to first order (up and down differ a little
        # at the hinge: what folds is dropped, what opens is bridged)
        self.assertAlmostEqual(roll.CL, base.CL, delta=0.01 * base.CL)


def referee_wing() -> Aircraft:
    """AVL's referee: a rectangular wing, aspect ratio
    6, on a NACA 0012 reflexed 6 degrees at 75% chord, so that it trims
    at CL 0.7 with the CG at 15% chord."""
    foil = deflect(naca4("0012"), (0.75, 0.0), -6.0, "reflexed")
    ac = Aircraft(
        "r",
        [Wing("W", [Station((0, 0, 0), 0.2, 0, foil), Station((0, 0.6, 0), 0.2, 0, foil)])],
        mass=MassProperties(1.0, (0.03, 0, 0), (0.06, 0.004, 0.064, 0)),
    )
    ac.reference = reference(ac)
    return ac


# AVL 3.40 on the referee wing (24 x 12 per half), trimmed at CL 0.707,
# 13.3 degrees
AVL_REFEREE = {
    "CL_a": 4.062, "Cm_a": -0.374, "Cm_q": -1.179, "Cl_p": -0.423, "Cl_b": -0.0984, "Cn_b": 0.0233,
    "CY_p": 0.197, "CY_r": -0.0465, "Cl_r": 0.179, "Cn_p": -0.0554, "Cn_r": -0.0092,
}  # fmt: skip


class Stability(unittest.TestCase):
    def test_derivative_signs_and_strip_theory(self):
        # the referee wing (it trims): roll damping near flow5's (-0.446)
        # and AVL's, and the cross derivatives that flow5 7.54 gets wrong
        # (its Cl_r -0.023, Cn_p and Cn_r 0) with the right signs
        st = Lattice(12, 6).run(referee_wing(), Air(), [StabilityCase("s", viscous=False)], "")["s"]
        self.assertEqual(st.error, "")
        d = st.derivatives
        cl = st.trim.CL
        self.assertGreater(cl, 0.5)
        self.assertAlmostEqual(d["Cl_p"], -0.446, delta=0.03)
        self.assertGreater(d["Cl_r"], 0.15 * cl)  # strip theory CL/3; lifting surface less
        self.assertLess(d["Cn_p"], 0.0)
        self.assertLess(d["Cn_r"], 0.0)
        self.assertLess(d["Cm_q"], -1.0)
        self.assertGreater(d["CL_q"], 4.0)
        self.assertAlmostEqual(d["Cm_a"], -0.38, delta=0.03)  # flow5: -0.378

    def test_against_avl(self):
        # every derivative within 10% of AVL's (its 576 vortices to these
        # 144; the trims differ by 1% in lift), the small yaw ones within
        # 0.005
        st = Lattice(12, 6).run(referee_wing(), Air(), [StabilityCase("s", viscous=False)], "")["s"]
        for k, want in AVL_REFEREE.items():
            self.assertAlmostEqual(st.derivatives[k], want, delta=max(0.1 * abs(want), 0.005), msg=k)

    def test_roll_from_sideslip_on_a_straight_wing(self):
        """A flat, unswept wing at lift rolls away from sideslip: the
        crossflow on the trailing vortices' legs where they lie on the
        wing (bound vorticity, as AVL has it) lifts the windward tip,
        -CL (x_te - x_cp) / b in body axes; with the moment about the CG
        nil at the trim, x_cp is the CG. Without those forces it is nil,
        as AVL's is with them switched off."""
        ac = referee_wing()
        st = Lattice(12, 6).run(ac, Air(), [StabilityCase("s", viscous=False)], "")["s"]
        a = math.radians(st.trim.alpha)
        body = -st.trim.CL * (0.2 - 0.03) / 1.2
        self.assertAlmostEqual(st.derivatives["Cl_b"], body * math.cos(a), delta=0.03 * abs(body))
        self.assertAlmostEqual(st.derivatives["Cn_b"], -body * math.sin(a), delta=0.03 * abs(body))
        self.assertGreater(st.derivatives["CY_p"], 0.0)  # the same legs in a roll
        off = Lattice(12, 6, leg_forces=False).run(ac, Air(), [StabilityCase("s", viscous=False)], "")["s"]
        self.assertAlmostEqual(off.derivatives["Cl_b"], 0.0, delta=1e-6)
        self.assertAlmostEqual(off.derivatives["CY_p"], 0.0, delta=1e-6)
        # lift, moment and roll damping do not change
        self.assertAlmostEqual(off.trim.alpha, st.trim.alpha, places=9)
        self.assertAlmostEqual(off.derivatives["Cl_p"], st.derivatives["Cl_p"], places=9)

    def test_profile_drag_damps_yaw(self):
        """Profile drag along each strip's own wind: in a yaw, the faster
        wing drags more. Strip theory on a rectangular wing: Cn_r falls by
        cd / 3, and sideslip turns the drag sideways, CY_b by -cd."""
        ac = referee_wing()
        cd = 0.01
        drag = {"W": [(-0.6, cd), (0.6, cd)]}
        cases = [StabilityCase("0", viscous=False), StabilityCase("d", viscous=False, section_drag=drag)]
        out = Lattice(12, 6).run(ac, Air(), cases, "")
        d0, d1 = out["0"].derivatives, out["d"].derivatives
        self.assertAlmostEqual(d1["Cn_r"] - d0["Cn_r"], -cd / 3.0, delta=0.1 * cd / 3.0)
        self.assertAlmostEqual(d1["CY_b"] - d0["CY_b"], -cd, delta=0.05 * cd)
        self.assertAlmostEqual(d1["Cl_p"], d0["Cl_p"], delta=0.01 * abs(d0["Cl_p"]))

    def test_trims_at_a_speed(self):
        # the pitch input that flies level at 12 m/s, found by the engine
        ac = showcase_aircraft()
        ac.reference = reference(ac)
        st = Lattice(10, 6).run(ac, Air(), [StabilityCase("s", viscous=False, speed=12.0)], "")["s"]
        self.assertEqual(st.error, "")
        self.assertAlmostEqual(st.trim.speed, 12.0, delta=0.15)
        self.assertLess(st.trim.pitch, -2.0)  # elevons up to fly slow
        self.assertGreater(st.trim.pitch, -7.0)

    def test_trims_where_the_moment_is_zero(self):
        ac = showcase_aircraft(cg_x=0.0)
        ac.reference = reference(ac)
        st = Lattice(10, 6).run(ac, Air(), [StabilityCase("s")], "")["s"]
        self.assertEqual(st.error, "")
        speed = math.sqrt(2 * ac.mass.weight / (1.225 * ac.reference.area * st.trim.CL))
        self.assertAlmostEqual(st.trim.speed, speed, places=6)
        self.assertGreater(st.trim.CL, 0.0)

    def test_does_not_trim_at_positive_lift(self):
        # elevons well down: the moment at zero lift is nose down
        ac = showcase_aircraft()
        ac.reference = reference(ac)
        st = Lattice(8, 4).run(ac, Air(), [StabilityCase("s", {"pitch": 10.0})], "")["s"]
        self.assertIn("negative lift", st.error)


if __name__ == "__main__":
    unittest.main()
