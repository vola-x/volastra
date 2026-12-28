"""The planform's reference values, the part's frame to aircraft axes,
and the wings as an engine sees them (control surfaces turned)."""

from __future__ import annotations

import json
import math
import unittest

import flight_helpers
from flight_helpers import ELEVON, showcase_aircraft

from flight.model import Air, Aircraft, ControlSurface, MassProperties, Station, Wing
from flight.planform import (CUT_MERGE, EDGE_GAP, aircraft_to_part, configure, deflections, part_to_aircraft,
                             reference)
from flight.sections import camber_line, naca4


class Reference(unittest.TestCase):
    def test_trapezoid_against_the_closed_forms(self):
        # the showcase's planform: MAC = 2/3 cr (1 + l + l^2)/(1 + l) at
        # y = b/6 (1 + 2l)/(1 + l)
        ref = reference(showcase_aircraft())
        cr, ct, b = 0.320, 0.115, 0.9
        lam = ct / cr
        self.assertAlmostEqual(ref.area, b * (cr + ct) / 2, places=9)
        self.assertAlmostEqual(ref.span, b, places=9)
        self.assertAlmostEqual(ref.chord, 2 / 3 * cr * (1 + lam + lam * lam) / (1 + lam), places=9)
        y_mac = b / 6 * (1 + 2 * lam) / (1 + lam)
        self.assertAlmostEqual(ref.mac_leading_edge[1], y_mac, places=9)
        self.assertAlmostEqual(ref.mac_leading_edge[0], -0.170 + y_mac * math.tan(math.radians(35.0)), places=9)
        self.assertAlmostEqual(ref.aspect_ratio, 4.138, places=3)
        # the research's: 0.196 m2, MAC 234 mm at 190 mm, its leading edge at -37 mm
        self.assertAlmostEqual(ref.chord * 1000, 234, delta=0.5)
        self.assertAlmostEqual(ref.mac_leading_edge[0] * 1000, -37, delta=0.5)
        self.assertAlmostEqual(ref.percent_mac(ref.mac_leading_edge[0] + 0.25 * ref.chord), 25.0, places=9)

    def test_elliptic_area(self):
        ac = flight_helpers.elliptic_wing(aspect=8.0, stations=60)
        ref = reference(ac)
        self.assertAlmostEqual(ref.aspect_ratio, 8.0, delta=0.05)


class Frames(unittest.TestCase):
    def test_showcase_nose_to_minus_y(self):
        # the air moves along the part's +Y: the nose is at -Y, the right
        # wing (the pilot's right, looking forward) at -X
        self.assertEqual(part_to_aircraft((0.0, -170.0, 0.0), "+y"), (-0.17, 0.0, 0.0))
        right = part_to_aircraft((-450.0, 0.0, 23.6), "+y")
        self.assertAlmostEqual(right[1], 0.45)
        self.assertAlmostEqual(right[2], 0.0236)
        for p in ((12.0, -40.0, 3.0), (-450.0, 145.0, 23.0)):
            for d in ("+x", "-x", "+y", "-y"):
                back = aircraft_to_part(part_to_aircraft(p, d), d)
                for a, b in zip(back, p):
                    self.assertAlmostEqual(a, b, places=9)


class Configure(unittest.TestCase):
    def test_inputs_through_the_mix(self):
        ac = showcase_aircraft()
        self.assertEqual(deflections(ac, {"pitch": 5.0}), {"Elevon R": 5.0, "Elevon L": 5.0})
        self.assertEqual(deflections(ac, {"roll": 5.0}), {"Elevon R": -5.0, "Elevon L": 5.0})
        self.assertEqual(deflections(ac, {"pitch": 2.0, "Elevon L": 1.0})["Elevon L"], 3.0)

    def test_stations_at_the_ends_of_the_elevons(self):
        ac = showcase_aircraft()
        (w,) = configure(ac)
        ys = [s.leading_edge[1] for s in w.right]
        g = EDGE_GAP * 0.45
        for edge in ELEVON:
            e = edge / 1000.0
            self.assertTrue(any(abs(y - (e - g / 2)) < 1e-9 for y in ys), ys)
            self.assertTrue(any(abs(y - (e + g / 2)) < 1e-9 for y in ys), ys)
        self.assertEqual([s.leading_edge[1] for s in w.left], [-y for y in ys])
        self.assertTrue(w.mirrored)
        # no inputs: every airfoil the wing's own
        self.assertTrue(all(s.airfoil.points == w.right[0].airfoil.points for s in w.right))

    def test_pitch_turns_both_inside_their_span_only(self):
        ac = showcase_aircraft()
        (w,) = configure(ac, {"pitch": 10.0})
        self.assertTrue(w.mirrored)
        for st, name in zip(w.right, w.surfaces_right):
            te = camber_line(st.airfoil, 0.99)
            if name:
                self.assertLess(te, -0.02, st.leading_edge)
            else:
                self.assertGreater(te, -0.005, st.leading_edge)

    def test_roll_turns_them_opposite_ways(self):
        ac = showcase_aircraft()
        (w,) = configure(ac, {"roll": 10.0})
        self.assertFalse(w.mirrored)
        inside = [i for i, n in enumerate(w.surfaces_right) if n]
        self.assertTrue(inside)
        i = inside[len(inside) // 2]
        # a right roll: right trailing edge up, left down
        self.assertGreater(camber_line(w.right[i].airfoil, 0.99), 0.01)
        self.assertLess(camber_line(w.left[i].airfoil, 0.99), -0.01)

    def test_an_edge_a_micrometre_off_on_one_side_makes_no_sliver(self):
        """A wing cut from its mesh is symmetric only to the mesh's f32: the elevons' ends a micrometre apart on the two
        sides made two cuts a micrometre apart, a strip of no width, and
        the lattice's pitch power -0.133 per degree for +0.026. They are
        one cut."""
        import aircraft

        ac = showcase_aircraft()
        c = ac.controls[0]
        off = math.copysign(1e-6, c.span[1])
        shifted = ControlSurface(c.name, c.wing, c.hinge, (c.span[0] + off, c.span[1] + off), c.mix)
        lopsided = Aircraft(ac.name, ac.wings, [shifted] + ac.controls[1:], ac.bodies, ac.mass)
        (w,) = configure(lopsided)
        ys = [s.leading_edge[1] for s in w.right]
        self.assertGreater(min(b - a for a, b in zip(ys, ys[1:])), CUT_MERGE * EDGE_GAP * 0.45)
        self.assertEqual(len(ys), len(configure(ac)[0].right))
        cg = ac.mass.cg
        even = aircraft.pitch_power(aircraft.Planform(ac.wing("Wing").stations), ac.controls, cg)
        odd = aircraft.pitch_power(aircraft.Planform(ac.wing("Wing").stations), lopsided.controls, cg)
        self.assertAlmostEqual(odd.CL, even.CL, delta=0.01 * abs(even.CL))
        self.assertAlmostEqual(odd.Cm, even.Cm, delta=0.01 * abs(even.Cm))

    def test_deflection_seen_in_the_section_is_smaller_on_a_swept_hinge(self):
        ac = showcase_aircraft()
        (w,) = configure(ac, {"pitch": 10.0})
        inside = [i for i, n in enumerate(w.surfaces_right) if n]
        st = w.right[inside[len(inside) // 2]]
        # trailing edge drop over the elevon's chord (28%)
        drop = camber_line(st.airfoil, 0.72) - camber_line(st.airfoil, 1.0)
        angle = math.degrees(math.asin(drop / 0.28))
        self.assertGreater(angle, 8.8)
        self.assertLess(angle, 9.9)  # the hinge is swept about 20 degrees


class Json(unittest.TestCase):
    def test_round_trip(self):
        ac = showcase_aircraft()
        ac.reference = reference(ac)
        again = Aircraft.from_json(json.loads(json.dumps(ac.to_json())))
        self.assertEqual(again.to_json(), json.loads(json.dumps(ac.to_json())))

    def test_checks(self):
        foil = naca4("0012")
        with self.assertRaises(ValueError):
            Wing("W", [Station((0, 0.5, 0), 0.2, 0, foil), Station((0, 0.1, 0), 0.2, 0, foil)]).check()
        with self.assertRaises(ValueError):
            Aircraft("A", []).check()
        with self.assertRaises(ValueError):
            MassProperties(0.0, (0, 0, 0)).check()

    def test_standard_air(self):
        self.assertAlmostEqual(Air.at(0.0).density, 1.225, delta=0.001)
        self.assertAlmostEqual(Air.at(0.0).viscosity, 1.46e-5, delta=0.02e-5)
        self.assertAlmostEqual(Air.at(1000.0).density, 1.112, delta=0.002)
        self.assertLess(Air.at(0.0, 35.0).density, 1.16)


if __name__ == "__main__":
    unittest.main()
