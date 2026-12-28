"""The analysis: which cases, and what they mean. Exactly, against an
engine whose aerodynamics are linear and known; and as a whole, on the
built-in lattice and the showcase."""

from __future__ import annotations

import json
import math
import tempfile
import threading
import unittest

import flight_helpers  # noqa: F401  (the import path)
from flight_helpers import showcase_aircraft

from flow.foam import Cancelled
from flight.analysis import FlightResults, Request, analyse, drag_at_lift, level_speed, section_drag, trim_at
from flight.engine import Engine, PolarCase, PolarResult, StabilityResult
from flight.lattice import Lattice
from flight.model import Air, Derivatives, PolarPoint, SpanLoad, Trim
from flight.planform import reference

# per degree: lift and pitching moment about the CG, and what a degree
# of pitch or roll input adds
CL_A, CM_0, CM_A = 0.064, 0.012, -0.0064
CL_P, CM_P = 0.024, -0.0098
CL_R = 0.0052
CL_P_DAMP = -0.32


class Linear(Engine):
    """CL = CL_A a + CL_P pitch, Cm = CM_0 + CM_A a + CM_P pitch, Cl =
    CL_R roll; CD = 0.01 + CL^2 / 13; stability derivatives fixed."""

    name = "linear"
    version = "1"

    def __init__(self):
        self.calls = []

    def point(self, aircraft, ref, air, a, speed, inputs):
        p = inputs.get("pitch", 0.0)
        cl = CL_A * a + CL_P * p
        if speed is None:
            if cl <= 0:
                return None
            speed = level_speed(aircraft, ref, air, cl)
        cm = CM_0 + CM_A * a + CM_P * p
        return PolarPoint(a, speed, cl, 0.01 + cl * cl / 13.0, cm, Cl=CL_R * inputs.get("roll", 0.0))

    def run(self, aircraft, air, cases, workdir, on_event=None, cancel=None):
        self.calls.append([c.key for c in cases])
        self.details = sorted(set(c.detail for c in cases))
        ref = aircraft.reference
        out = {}
        for c in cases:
            if cancel is not None and cancel.is_set():
                raise Cancelled()
            if isinstance(c, PolarCase):
                r = PolarResult(c.key)
                for a in c.alphas:
                    p = self.point(aircraft, ref, air, a, c.speed, c.inputs)
                    if p is None:
                        r.skipped.append(a)
                    else:
                        r.points.append(p)
                out[c.key] = r
            else:
                p = c.inputs.get("pitch", 0.0)
                a = -(CM_0 + CM_P * p) / CM_A
                cl = CL_A * a + CL_P * p
                d = Derivatives(
                    {
                        "CL_a": CL_A * 180 / math.pi, "Cm_a": CM_A * 180 / math.pi, "Cm_q": -1.4, "CL_q": 4.2,
                        "Cl_p": CL_P_DAMP, "Cl_b": -0.03, "Cn_b": 0.01, "Cn_r": -0.01, "CY_b": -0.1,
                    }
                )
                trim = Trim(a, level_speed(aircraft, ref, air, cl), cl, 0.01 + cl * cl / 13.0)
                out[c.key] = StabilityResult(c.key, trim, d, [complex(-1, 2)], 0.03)
        return out


class Exact(unittest.TestCase):
    def setUp(self):
        self.ac = showcase_aircraft()
        self.ac.reference = reference(self.ac)
        self.ref = self.ac.reference
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)

    def test_neutral_point_and_static_margin(self):
        r = analyse(Linear(), self.ac, Request(stability=False), self.tmp.name)
        # dCm/dCL = CM_A / CL_A = (x_cg - x_np) / c
        np_ = self.ac.mass.cg[0] - CM_A / CL_A * self.ref.chord
        self.assertAlmostEqual(r.neutral_point, np_, places=9)
        self.assertAlmostEqual(r.static_margin, 0.1, places=9)

    def test_trim_with_controls_neutral(self):
        r = analyse(Linear(), self.ac, Request(stability=False), self.tmp.name)
        a = -CM_0 / CM_A
        self.assertAlmostEqual(r.trim_neutral.alpha, a, places=9)
        self.assertAlmostEqual(r.trim_neutral.CL, CL_A * a, places=9)
        self.assertAlmostEqual(r.trim_neutral.speed, level_speed(self.ac, self.ref, Air(), CL_A * a), places=6)

    def test_control_power_and_the_pitch_to_trim(self):
        r = analyse(Linear(), self.ac, Request(stability=False), self.tmp.name)
        self.assertAlmostEqual(r.control_power["pitch"].CL, CL_P, places=9)
        self.assertAlmostEqual(r.control_power["pitch"].Cm, CM_P, places=9)
        self.assertAlmostEqual(r.control_power["roll"].Cl, CL_R, places=9)
        self.assertTrue(r.trim_curve)
        for t in r.trim_curve:
            cl = 2 * self.ac.mass.weight / (1.225 * self.ref.area * t.speed ** 2)
            self.assertAlmostEqual(CL_A * t.alpha + CL_P * t.pitch, cl, places=6)
            self.assertAlmostEqual(CM_0 + CM_A * t.alpha + CM_P * t.pitch, 0.0, places=6)
        # slower needs more up elevon
        pitches = [t.pitch for t in r.trim_curve]
        self.assertEqual(pitches, sorted(pitches))

    def test_cruise_stability_and_roll_rate(self):
        e = Linear()
        r = analyse(e, self.ac, Request(speed=12.0, travel=15.0), self.tmp.name)
        self.assertEqual(e.calls[0], ["polar", "lift", "pitch+", "pitch-", "roll+", "roll-"])
        self.assertEqual(e.calls[1], ["stability"])
        self.assertAlmostEqual(r.cruise.speed, 12.0, delta=1e-6)
        self.assertLess(r.cruise.pitch, 0.0)  # elevons up to fly slow
        self.assertEqual(r.engine_eigenvalues, [complex(-1, 2)])
        self.assertAlmostEqual(r.engine_neutral_point, 0.03)
        expect = math.degrees(-CL_R * 15.0 / CL_P_DAMP * 2 * 12.0 / self.ref.span)
        self.assertAlmostEqual(r.roll_rate, expect, places=6)
        self.assertEqual([m.name for m in r.modes], ["short period", "phugoid", "roll", "spiral", "dutch roll"])
        self.assertAlmostEqual(r.derivatives.controls["pitch"]["Cm"], CM_P * 180 / math.pi, places=9)

    def test_top_speed_and_detail(self):
        e = Linear()
        # (faster than the polar's lowest angle can fly is left out)
        r = analyse(e, self.ac, Request(stability=False, top_speed=20.0, detail="careful"), self.tmp.name)
        self.assertAlmostEqual(r.trim_curve[-1].speed, 20.0, places=9)
        self.assertEqual(e.details, ["careful"])
        with self.assertRaises(ValueError):
            analyse(Linear(), self.ac, Request(detail="sloppy"), self.tmp.name)

    def test_unstable_says_so(self):
        # the moment about the CG grows with angle: the CG is behind the
        # neutral point
        r = analyse(UnstableLinear(), self.ac, Request(stability=False), self.tmp.name)
        self.assertLess(r.static_margin, 0.0)
        self.assertTrue(any("Unstable in pitch" in w for w in r.warnings), r.warnings)

    def test_without_a_weight(self):
        self.ac.mass = None
        r = analyse(Linear(), self.ac, Request(speed=15.0), self.tmp.name)
        self.assertFalse(r.level)
        self.assertTrue(all(p.speed == 15.0 for p in r.polar))
        self.assertIsNone(r.neutral_point)
        self.assertTrue(any("weight" in w for w in r.warnings))

    def test_cancel(self):
        cancel = threading.Event()
        cancel.set()
        with self.assertRaises(Cancelled):
            analyse(Linear(), self.ac, Request(), self.tmp.name, cancel=cancel)

    def test_one_angle_solved_says_so(self):
        """flow5 drops every angle where XFoil fails on
        one strip, so on a real wing a polar of one angle came back, and the
        analysis fell over trimming on it (IndexError) instead of saying
        what is missing."""

        class OneAngle(Linear):
            def point(self, aircraft, ref, air, a, speed, inputs):
                if speed is None and a != 4:
                    return None
                return super().point(aircraft, ref, air, a, speed, inputs)

        r = analyse(OneAngle(), self.ac, Request(speed=12.0), self.tmp.name)
        self.assertEqual(len(r.polar), 1)
        self.assertIsNone(r.cruise)
        self.assertEqual(r.trim_curve, [])
        self.assertTrue(any("Only one angle" in w for w in r.warnings), r.warnings)
        self.assertIn("pitch", r.control_power, "control power is at one speed, every angle solved")

    def test_trim_at_outside_the_polar(self):
        pts = [PolarPoint(a, 10.0, CL_A * a, 0.02, CM_0 + CM_A * a) for a in range(0, 5)]
        from flight.analysis import ControlPower

        self.assertIsNone(trim_at(pts, ControlPower(CL_P, CM_P), 5.0))


class WithSpanLoads(Linear):
    """Linear, its points with lift along the span: a profile drag of
    0.01 at the root to 0.02 at the tips, plus a thousandth per degree."""

    def run(self, aircraft, air, cases, workdir, on_event=None, cancel=None):
        out = super().run(aircraft, air, cases, workdir, on_event, cancel)
        for r in out.values():
            if isinstance(r, PolarResult):
                for p in r.points:
                    cd = [0.02 + 0.001 * p.alpha, 0.01 + 0.001 * p.alpha, 0.02 + 0.001 * p.alpha]
                    load = SpanLoad([-0.45, 0.0, 0.45], [1e5] * 3, [0.4] * 3, [0.0] * 3, cd, wing="Wing")
                    r.span_loads[round(p.alpha, 6)] = [load]
        return out


class Stability2(Linear):
    """A second engine for pass 2 only: it trims at the speed it is
    given, with its own pitch input, and keeps the case it got."""

    name = "second"
    version = "2"
    profile_drag = False

    def run(self, aircraft, air, cases, workdir, on_event=None, cancel=None):
        self.cases = list(cases)
        out = super().run(aircraft, air, cases, workdir, on_event, cancel)
        for c in cases:
            st = out[c.key]
            if c.speed:
                st.trim = Trim(st.trim.alpha + 0.3, c.speed, st.trim.CL, 0.005, -1.25)
        return out

    def rough_modes(self, aircraft):
        return {"spiral": "rough here", "climb": "not a mode"}


class TwoEngines(unittest.TestCase):
    """Polars from one engine, stability from another (flow5 and AVL)."""

    def setUp(self):
        self.ac = showcase_aircraft()
        self.ac.reference = reference(self.ac)
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)

    def test_who_computed_what(self):
        first, second = WithSpanLoads(), Stability2()
        r = analyse(first, self.ac, Request(speed=12.0), self.tmp.name, stability=second)
        self.assertEqual(first.calls, [["polar", "lift", "pitch+", "pitch-", "roll+", "roll-"]])
        self.assertEqual(second.calls, [["stability"]])
        self.assertEqual((r.engine, r.stability_engine, r.stability_version), ("linear", "second", "2"))
        self.assertEqual(
            r.computed_by,
            [
                "Polars, trim, control power and glide calculated by linear 1.",
                "Stability and flight modes calculated by second 2, with the profile drag from linear.",
            ],
        )
        (case,) = second.cases
        # trimmed by the second engine itself at the cruise speed
        self.assertAlmostEqual(case.speed, 12.0)
        self.assertAlmostEqual(r.cruise.speed, 12.0, delta=1e-6)
        self.assertAlmostEqual(r.stability_trim.pitch, -1.25)
        self.assertAlmostEqual(r.stability_trim.alpha, r.cruise.alpha + 0.3, places=9)
        self.assertNotAlmostEqual(r.cruise.pitch, -1.25)  # the first engine's own
        # the polar's profile drag along the span, near the cruise angle
        ys = [y for y, _ in case.section_drag["Wing"]]
        self.assertEqual(ys, [-0.45, 0.0, 0.45])
        root = case.section_drag["Wing"][1][1]
        self.assertAlmostEqual(root, 0.01 + 0.001 * r.cruise.alpha, places=9)
        # the modes take the polar's drag, not the second engine's
        self.assertAlmostEqual(r.stability_trim.CD, r.cruise.CD, places=12)
        self.assertEqual(r.rough_modes, {"spiral": "rough here"})
        again = FlightResults.from_json(json.loads(json.dumps(r.to_json())))
        self.assertEqual(again.to_json(), json.loads(json.dumps(r.to_json())))

    def test_one_engine_says_so(self):
        r = analyse(Linear(), self.ac, Request(speed=12.0), self.tmp.name)
        self.assertEqual(r.computed_by, ["Everything: linear 1."])
        self.assertEqual(r.stability_engine, "linear")
        self.assertEqual(r.stability_trim.to_json(), r.cruise.to_json())

    def test_section_drag_between_angles(self):
        polar = PolarResult("p")
        for a in (2.0, 4.0):
            cd = [0.01 * a, 0.02 * a]
            polar.span_loads[a] = [SpanLoad([0.0, 0.4], [1e5] * 2, [0.3] * 2, [0.0] * 2, cd, wing="W")]
        got = section_drag(polar, 3.0)
        self.assertEqual([y for y, _ in got["W"]], [0.0, 0.4])
        self.assertAlmostEqual(got["W"][0][1], 0.03)
        self.assertAlmostEqual(got["W"][1][1], 0.06)
        self.assertEqual(section_drag(PolarResult("none"), 3.0), {})

    def test_drag_at_lift(self):
        pts = [PolarPoint(a, 10.0, 0.1 * a, 0.01 + 0.001 * a * a, 0.0) for a in range(0, 8)]
        self.assertAlmostEqual(drag_at_lift(pts, 0.35), 0.5 * (0.01 + 0.009 + 0.01 + 0.016))


class UnstableLinear(Linear):
    def point(self, aircraft, ref, air, a, speed, inputs):
        p = super().point(aircraft, ref, air, a, speed, inputs)
        if p is not None:
            p.Cm = CM_0 - CM_A * a  # nose up with angle: unstable
        return p


class OnTheLattice(unittest.TestCase):
    """The whole analysis on the built-in lattice, the showcase wing at
    800 g, its CG about 10% of the mean chord ahead of the neutral point,
    cruising at 12 m/s."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.ac = showcase_aircraft()
        cls.events = []
        cls.res = analyse(
            Lattice(10, 6),
            cls.ac,
            Request(alphas=[float(a) for a in range(0, 13, 2)], speed=12.0),
            cls.tmp.name,
            on_event=lambda s, f: cls.events.append((s, f)),
        )

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def test_neutral_point_against_the_research(self):
        # 27.5% of the mean chord (the research's lattice and DATCOM;
        # flow5 27.6-27.8%)
        r = self.res
        self.assertAlmostEqual(r.reference.percent_mac(r.neutral_point), 27.5, delta=1.0)
        self.assertAlmostEqual(r.static_margin, 0.10, delta=0.02)

    def test_cruise_and_glide(self):
        r = self.res
        self.assertAlmostEqual(r.cruise.speed, 12.0, delta=0.5)
        self.assertLess(r.cruise.pitch, 0.0)
        self.assertGreater(r.best_glide.glide_ratio, 8.0)
        self.assertLess(r.least_sink.speed, r.best_glide.speed + 1e-9)
        self.assertGreater(r.roll_rate, 100.0)
        self.assertEqual(len(r.modes), 5)
        sp = r.mode("short period")
        self.assertTrue(sp.stable)
        self.assertLess(sp.period, 1.5)

    def test_progress_and_saving(self):
        self.assertEqual(self.events[-1], ("Done", 1.0))
        fr = [f for _, f in self.events]
        self.assertEqual(fr, sorted(fr))
        again = FlightResults.from_json(json.loads(json.dumps(self.res.to_json())))
        self.assertEqual(again.to_json(), json.loads(json.dumps(self.res.to_json())))
        self.assertTrue(any("only a guide" in w for w in self.res.warnings))


if __name__ == "__main__":
    unittest.main()
