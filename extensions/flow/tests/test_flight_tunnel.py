"""The wind tunnel's flight report (``flight.tunnel``) on sweeps made up
from linear aerodynamics, against the closed forms: the lift slope and
zero-lift angle, the neutral point and static margin, trim and its
speed, best glide and slowest sink of a parabolic polar, the stall; and
the moments moved to another centre of gravity (``sweep.transfer``)."""

from __future__ import annotations

import json
import math
import unittest

import flight_helpers  # noqa: F401  (puts extensions/flow on the path)

from flight.analysis import ControlPower, FlightResults
from flight.model import Air, MassProperties, PolarPoint, Reference, Trim
from flight.sweep import SweepResults, SweepSetup, transfer
from flight.tunnel import agreement, analyse_sweep, densify, linear_range, pchip

REF = Reference(0.2, 0.9, 0.23, (-0.04, 0.19, 0.0))
A = 4.0  # lift slope per radian
ALPHA0 = -1.0  # degrees
CD0, K = 0.02, 0.1  # CD = CD0 + K CL^2: best glide at CL 0.45 (5.4°), slowest sink at 0.77 (10.1°)
NP = 0.03  # neutral point, x (m)
CM0 = 0.012  # moment at zero lift


def lift(alpha):
    return A * math.radians(alpha - ALPHA0)


def sweep_about(cg, angles=None, stall=None):
    """A sweep at 12 m/s with moments about ``cg``: CL linear (or rising
    to a peak at ``stall`` degrees and falling after), the parabolic
    polar, Cm = CM0 + (x_cg - x_np)/c CL (no drag in the moment)."""
    angles = angles or [float(a) for a in range(-4, 13, 2)]
    pts = []
    for a in angles:
        cl = lift(a)
        if stall is not None and a > stall:
            cl = lift(stall) - 0.04 * (a - stall) ** 2 - 0.02 * (a - stall)
        cm = CM0 + (cg[0] - NP) / REF.chord * cl
        pts.append(PolarPoint(alpha=a, speed=12.0, CL=cl, CD=CD0 + K * cl * cl, Cm=cm))
    setup = SweepSetup(speed=12.0, direction="+y", reference=REF, cg=tuple(cg), angles=angles)
    runs = [{"angle": a, "iterations": 200, "converged": True, "seconds": 20.0} for a in angles]
    return SweepResults(setup=setup.to_json(), points=pts, runs=runs, engine={"openfoam": "v2606"})


class Interpolation(unittest.TestCase):
    def test_monotone_cubic_never_overshoots(self):
        xs = [0.0, 2.0, 4.0, 6.0, 8.0]
        ys = [0.0, 1.0, 1.9, 2.0, 2.0]  # flattening, as a lift curve at stall
        for i in range(81):
            x = 0.1 * i
            y = pchip(xs, ys, x)
            self.assertLessEqual(y, 2.0 + 1e-12)
            self.assertGreaterEqual(y, -1e-12)
        for x, y in zip(xs, ys):
            self.assertAlmostEqual(pchip(xs, ys, x), y, places=12)

    def test_a_line_and_a_parabola(self):
        xs = [float(a) for a in range(-4, 13, 2)]
        for x in (-3.3, 0.7, 5.25, 11.9):
            self.assertAlmostEqual(pchip(xs, [2 * v + 1 for v in xs], x), 2 * x + 1, places=12)
            # a quadratic: within a few thousandths of its range
            self.assertAlmostEqual(pchip(xs, [v * v for v in xs], x), x * x, delta=0.2)

    def test_densified_polar_keeps_the_measured_points(self):
        sw = sweep_about((0.004, 0.0, 0.0))
        dense = densify(sw.points)
        self.assertEqual(len(dense), 16 * 4 + 1)
        measured = {p.alpha: p for p in sw.points}
        for p in dense:
            if p.alpha in measured:
                self.assertAlmostEqual(p.CL, measured[p.alpha].CL, places=12)


class Transfer(unittest.TestCase):
    def test_lift_alone_moved_aft_pitches_nose_up(self):
        p = PolarPoint(alpha=0.0, speed=10.0, CL=1.0, CD=0.0, Cm=0.0)
        q, = transfer([p], REF, (0.0, 0.0, 0.0), (0.1 * REF.chord, 0.0, 0.0))
        # the lift now acts 0.1 c ahead of the centre: nose up
        self.assertAlmostEqual(q.Cm, 0.1, places=12)

    def test_drag_above_the_centre_pitches_nose_up(self):
        # drag (back, +x) acting 0.1 c above the new centre pushes the top
        # back: (0, 0, h) x (1, 0, 0) = (0, h, 0), nose up
        p = PolarPoint(alpha=0.0, speed=10.0, CL=0.0, CD=1.0, Cm=0.0)
        q, = transfer([p], REF, (0.0, 0.0, 0.0), (0.0, 0.0, -0.1 * REF.chord))
        self.assertAlmostEqual(q.Cm, 0.1, places=12)

    def test_at_an_angle_the_force_is_turned(self):
        a = 10.0
        p = PolarPoint(alpha=a, speed=10.0, CL=1.0, CD=0.1, Cm=0.0)
        dx = 0.05
        q, = transfer([p], REF, (0.0, 0.0, 0.0), (dx, 0.0, 0.0))
        normal = 1.0 * math.cos(math.radians(a)) + 0.1 * math.sin(math.radians(a))
        self.assertAlmostEqual(q.Cm, dx * normal / REF.chord, places=12)

    def test_side_force_off_the_centre_rolls_and_yaws(self):
        # a side force to the right acting behind the centre pushes the tail
        # right: the nose yaws left (negative)
        p = PolarPoint(alpha=0.0, speed=10.0, CL=0.0, CD=0.0, Cm=0.0, CY=1.0)
        q, = transfer([p], REF, (0.0, 0.0, 0.0), (-0.1, 0.0, 0.0))
        self.assertLess(q.Cn, 0.0)
        self.assertAlmostEqual(q.Cn, -0.1 / REF.span, places=12)
        # acting below the centre it pushes the bottom right: the right wing
        # rises, a roll to the left (negative)
        q, = transfer([p], REF, (0.0, 0.0, 0.0), (0.0, 0.0, 0.1))
        self.assertAlmostEqual(q.Cl, -0.1 / REF.span, places=12)

    def test_there_and_back(self):
        sw = sweep_about((0.004, 0.0, 0.002))
        there = transfer(sw.points, REF, (0.004, 0.0, 0.002), (0.02, 0.0, -0.01))
        back = transfer(there, REF, (0.02, 0.0, -0.01), (0.004, 0.0, 0.002))
        for a, b in zip(sw.points, back):
            self.assertAlmostEqual(a.Cm, b.Cm, places=12)


class Report(unittest.TestCase):
    cg = (0.004, 0.0, 0.0)
    mass = MassProperties(0.8, cg)
    air = Air()

    def report(self, **kw):
        return analyse_sweep(sweep_about(self.cg, **kw), self.mass, self.air)

    def test_lift_slope_and_zero_lift(self):
        r = self.report()
        self.assertAlmostEqual(r.lift_slope, A, places=9)
        self.assertAlmostEqual(r.zero_lift_angle, ALPHA0, places=9)
        self.assertAlmostEqual(r.moment_at_zero_lift, CM0, places=9)

    def test_neutral_point_and_margin(self):
        r = self.report()
        self.assertAlmostEqual(r.flight.neutral_point, NP, places=9)
        self.assertAlmostEqual(r.flight.static_margin, (NP - self.cg[0]) / REF.chord, places=9)

    def test_another_centre_of_gravity_without_a_new_run(self):
        """Moving the CG after the run: the neutral point stays, the margin
        follows (the moments moved, drag included, as the transfer does)."""
        sw = sweep_about(self.cg)
        cg2 = (0.012, 0.0, 0.0)
        r = analyse_sweep(sw, MassProperties(0.8, cg2), self.air)
        # the moved moments carry the angle's cosine and the drag, which the
        # made-up ones leave out: 0.01% of the chord here
        self.assertAlmostEqual(r.flight.neutral_point, NP, delta=5e-4 * REF.chord)
        self.assertAlmostEqual(r.flight.static_margin, (NP - cg2[0]) / REF.chord, delta=5e-4)

    def test_trim_and_its_speed(self):
        r = self.report()
        sm = (NP - self.cg[0]) / REF.chord
        cl = CM0 / sm  # Cm = CM0 - sm CL = 0
        alpha = ALPHA0 + math.degrees(cl / A)
        t = r.flight.trim_neutral
        self.assertAlmostEqual(t.CL, cl, places=6)
        self.assertAlmostEqual(t.alpha, alpha, places=4)
        v = math.sqrt(2 * 0.8 * 9.80665 / (1.225 * REF.area * cl))
        self.assertAlmostEqual(t.speed, v, delta=1e-3 * v)
        self.assertEqual(r.flight.cruise, t)

    def test_best_glide_and_slowest_sink_of_a_parabolic_polar(self):
        r = self.report()
        best = r.flight.best_glide
        ld = 1.0 / (2.0 * math.sqrt(CD0 * K))  # at CL = sqrt(CD0/K)
        self.assertAlmostEqual(best.CL / best.CD, ld, delta=0.002 * ld)
        cl = math.sqrt(CD0 / K)
        v = math.sqrt(2 * 0.8 * 9.80665 / (1.225 * REF.area * cl))
        self.assertAlmostEqual(best.speed, v, delta=0.02 * v)
        sink = r.flight.least_sink
        cl = math.sqrt(3 * CD0 / K)  # the greatest CL^1.5 / CD
        v = math.sqrt(2 * 0.8 * 9.80665 / (1.225 * REF.area * cl))
        w = v * (CD0 + K * cl * cl) / cl
        self.assertAlmostEqual(sink.speed * sink.CD / sink.CL, w, delta=0.002 * w)
        self.assertAlmostEqual(sink.speed, v, delta=0.02 * v)
        # the glide polar's curves for the charts: sink against speed
        curve = r.curves["sink"]
        self.assertAlmostEqual(min(s for _, s in curve), w, delta=0.002 * w)
        self.assertFalse(any("edge" in w for w in r.flight.warnings))

    def test_stall_is_rough_and_flagged(self):
        r = self.report(stall=8.0)
        self.assertTrue(r.stall.peaked)
        self.assertEqual(r.stall.alpha, 8.0)
        self.assertAlmostEqual(r.stall.CL, lift(8.0), places=12)
        v = math.sqrt(2 * 0.8 * 9.80665 / (1.225 * REF.area * lift(8.0)))
        self.assertAlmostEqual(r.stall.speed, v, places=9)
        self.assertTrue(r.stall.to_json()["rough"])
        self.assertEqual(r.linear, [-4.0, -2.0, 0.0, 2.0, 4.0, 6.0, 8.0])
        # the lift still rising at the last angle: a lower bound, said so
        r = self.report()
        self.assertFalse(r.stall.peaked)
        self.assertTrue(any("still rising" in w for w in r.flight.warnings))

    def test_the_linear_range_stops_at_the_stall(self):
        pts = sweep_about(self.cg, stall=6.0).points
        self.assertEqual([p.alpha for p in linear_range(pts)], [-4.0, -2.0, 0.0, 2.0, 4.0, 6.0])

    def test_pitch_input_to_trim_against_speed(self):
        pitch = ControlPower(CL=0.01, Cm=-0.008)  # per degree, trailing edges down
        r = analyse_sweep(sweep_about(self.cg), self.mass, self.air, pitch=pitch, speed=12.0)
        self.assertTrue(r.flight.trim_curve)
        for t in r.flight.trim_curve:
            # each point flies level and has no moment about the CG
            cl = lift(t.alpha) + pitch.CL * t.pitch
            self.assertAlmostEqual(cl, t.CL, delta=1e-4)
            sm = (NP - self.cg[0]) / REF.chord
            self.assertAlmostEqual(CM0 - sm * lift(t.alpha) + pitch.Cm * t.pitch, 0.0, delta=1e-4)
        # slower than the neutral trim needs the trailing edges up
        self.assertLess(r.flight.cruise.pitch, 0.0)
        self.assertEqual(r.flight.cruise.speed, 12.0)

    def test_warnings_in_plain_words_and_json(self):
        r = self.report()
        text = json.dumps(r.to_json(), allow_nan=False)
        for word in ("OpenFOAM", "RANS", "VLM", "Cm", "CofR"):
            for w in r.flight.warnings:
                self.assertNotIn(word, w)
        self.assertIn("turbulent", " ".join(r.flight.warnings))
        back = FlightResults.from_json(json.loads(text)["flight"])
        self.assertAlmostEqual(back.neutral_point, r.flight.neutral_point)
        self.assertEqual(back.engine, "OpenFOAM")

    def test_a_cruise_speed_without_the_elevons_power_says_so(self):
        r = analyse_sweep(sweep_about(self.cg), self.mass, self.air, speed=12.0)
        self.assertIsNone(r.flight.cruise)
        self.assertTrue(any("elevon power" in w for w in r.flight.warnings))

    def test_an_unsettled_angle_is_named(self):
        sw = sweep_about(self.cg)
        sw.runs[3]["converged"] = False
        r = analyse_sweep(sw, self.mass, self.air)
        self.assertTrue(any("2°" in w and "settled" in w for w in r.flight.warnings))

    def test_agreement_with_the_quick_engine(self):
        r = self.report()
        quick = FlightResults("lattice", "1", REF, True, polar=[
            PolarPoint(alpha=a, speed=12.0, CL=0.9 * lift(a), CD=0.02, Cm=0.0) for a in (0.0, 4.0, 8.0)
        ])
        quick.neutral_point = NP - 0.02 * REF.chord
        quick.trim_neutral = Trim(r.flight.trim_neutral.alpha - 0.5, 20.0, 0.1, 0.02)
        got = agreement(r, quick)
        self.assertAlmostEqual(got["neutral_point"], 2.0, places=6)
        self.assertAlmostEqual(got["lift_slope"], 1.0 / 0.9, places=6)
        self.assertAlmostEqual(got["trim_angle"], 0.5, places=9)


if __name__ == "__main__":
    unittest.main()
