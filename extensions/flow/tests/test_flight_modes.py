"""Flight modes from derivatives: the eigenvalues (against Nelson's
worked Navion), the equations (against flow5's own, which uses the same
derivatives), the names."""

from __future__ import annotations

import math
import unittest

import flight_helpers  # noqa: F401

from flight.model import Air, Derivatives, MassProperties, Mode, Reference, Trim
from flight.modes import (
    characteristic,
    eigenvalues,
    flight_modes,
    lanchester_period,
    lateral,
    longitudinal,
    name_modes,
    roots,
    stability_inertia,
)


def close(a: complex, b: complex, tol: float) -> bool:
    return abs(a - b) <= tol


class Eigen(unittest.TestCase):
    def test_polynomial(self):
        a = [[2.0, 0.0], [0.0, 3.0]]
        self.assertEqual(characteristic(a), [1.0, -5.0, 6.0])
        got = sorted(r.real for r in roots([1.0, -5.0, 6.0]))
        self.assertAlmostEqual(got[0], 2.0, places=12)
        self.assertAlmostEqual(got[1], 3.0, places=12)

    def test_navion_longitudinal(self):
        # Nelson, Flight Stability and Automatic Control, the Navion
        # (ft, s): short period -2.5 +- 2.59i, phugoid -0.017 +- 0.213i
        xu, xw, zu, zw, mu, mw, mwd, mq, u0, g = -0.045, 0.036, -0.369, -2.02, 0.0, -0.05, -0.0051, -2.053, 176.0, 32.2
        a = [[xu, xw, 0, -g], [zu, zw, u0, 0], [mu + mwd * zu, mw + mwd * zw, mq + mwd * u0, 0], [0, 0, 1, 0]]
        ev = eigenvalues(a)
        self.assertTrue(any(close(r, complex(-2.5, 2.59), 0.03) for r in ev), ev)
        self.assertTrue(any(close(r, complex(-0.017, 0.213), 0.002) for r in ev), ev)

    def test_navion_lateral(self):
        # the same, lateral: roll -8.435, spiral -0.0088, Dutch roll
        # -0.487 +- 2.335i (states beta, p, r, phi)
        yb, lb, lp, lr, nb, np_, nr, u0, g = -45.72, -15.98, -8.4, 2.19, 4.49, -0.35, -0.76, 176.0, 32.2
        a = [[yb / u0, 0, -1, g / u0], [lb, lp, lr, 0], [nb, np_, nr, 0], [0, 1, 0, 0]]
        ev = eigenvalues(a)
        self.assertTrue(any(close(r, -8.435, 0.01) for r in ev), ev)
        self.assertTrue(any(close(r, -0.0088, 0.0005) for r in ev), ev)
        self.assertTrue(any(close(r, complex(-0.487, 2.335), 0.005) for r in ev), ev)
        modes = name_modes([], ev)
        self.assertEqual([m.name for m in modes], ["roll", "spiral", "dutch roll"])
        self.assertAlmostEqual(modes[2].period, 2 * math.pi / 2.335, delta=0.01)


# flow5 7.54's stability derivatives for the showcase at 12 m/s, elevons
# 4.47 degrees up (its trim), and its eigenvalues (fixtures/flow5/stability)
SHOWCASE = Derivatives(
    {
        "CL_a": 3.5835, "Cm_a": -0.36515, "CL_q": 4.194, "Cm_q": -1.383,
        "CY_b": -0.0056897, "CY_p": -0.080467, "CY_r": 0.0040816,
        "Cl_b": -0.021366, "Cl_p": -0.32325, "Cl_r": -0.013051,
        "Cn_b": -2.2041e-07, "Cn_p": -0.0024952, "Cn_r": -0.00012946,
    }
)
REF = Reference(0.19575, 0.9, 0.23360153256704985)
MASS = MassProperties(0.8, (0.004, 0.0, 0.004), (0.022, 0.008, 0.030, 0.0))


class AgainstFlow5(unittest.TestCase):
    """flow5 builds its state matrices from the same derivatives; with
    its drag (its trim's, induced only) ours give its roots."""

    def test_short_period_and_lateral(self):
        trim = Trim(8.80133, 12.077, 0.451713, 0.0364, 0.0)
        lon = eigenvalues(longitudinal(SHOWCASE, MASS, REF, Air(), trim))
        lat = eigenvalues(lateral(SHOWCASE, MASS, REF, Air(), trim))
        self.assertTrue(any(close(r, complex(-6.683, 13.14), 0.1) for r in lon), lon)
        self.assertTrue(any(close(r, -8.661, 0.01) for r in lat), lat)
        self.assertTrue(any(close(r, -0.0024, 0.0002) for r in lat), lat)
        self.assertTrue(any(close(r, complex(0.05221, 1.228), 0.005) for r in lat), lat)

    def test_phugoid_period_and_drag_damping(self):
        trim = Trim(8.80133, 12.077, 0.451713, 0.0364, 0.0)
        modes = flight_modes(SHOWCASE, MASS, REF, Air(), trim)
        ph = [m for m in modes if m.name == "phugoid"][0]
        # Lanchester's pi sqrt(2) V/g = 5.47 s; the full equations a little more
        self.assertAlmostEqual(ph.period, lanchester_period(12.077), delta=0.6)
        # damped by drag, about CD / (sqrt 2 CL) (flow5's own is near 0:
        # its speed derivatives leave the profile drag out)
        self.assertGreater(ph.damping, 0.02)
        self.assertLess(ph.damping, 0.08)

    def test_all_five_named(self):
        trim = Trim(8.80133, 12.077, 0.451713, 0.0364, 0.0)
        modes = flight_modes(SHOWCASE, MASS, REF, Air(), trim)
        self.assertEqual([m.name for m in modes], ["short period", "phugoid", "roll", "spiral", "dutch roll"])
        dutch = modes[4]
        self.assertFalse(dutch.stable)  # no fins: it grows, slowly
        self.assertLess(dutch.half_time, 0.0)

    def test_no_inertia_no_modes(self):
        trim = Trim(8.8, 12.0, 0.45, 0.036, 0.0)
        self.assertIsNone(flight_modes(SHOWCASE, MassProperties(0.8, (0, 0, 0)), REF, Air(), trim))


class Inertia(unittest.TestCase):
    def test_rotation(self):
        m = MassProperties(1.0, (0, 0, 0), (2.0, 3.0, 4.0, 0.5))
        self.assertEqual(stability_inertia(m, 0.0), (2.0, 3.0, 4.0, 0.5))
        ix, iy, iz, ixz = stability_inertia(m, 90.0)
        self.assertAlmostEqual(ix, 4.0)
        self.assertAlmostEqual(iz, 2.0)
        self.assertAlmostEqual(ixz, -0.5)
        # the trace does not change
        a = stability_inertia(m, 7.0)
        self.assertAlmostEqual(a[0] + a[2], 6.0)


class Modes(unittest.TestCase):
    def test_properties(self):
        m = Mode("phugoid", -0.05, 1.0)
        self.assertAlmostEqual(m.period, 2 * math.pi)
        self.assertAlmostEqual(m.half_time, math.log(2) / 0.05)
        self.assertAlmostEqual(m.damping, 0.05 / math.hypot(0.05, 1.0))
        self.assertIsNone(Mode("roll", -8.0, 0.0).period)
        self.assertAlmostEqual(Mode("spiral", 0.01, 0.0).half_time, -math.log(2) / 0.01)


if __name__ == "__main__":
    unittest.main()
