"""The flight's motion as tracks to play (flight.motion): the five modes played on the showcase's flying
wing (analysed on the built-in lattice at 12 m/s, as test_flight_analysis
does), its answer to gusts and the stick, the trim at each speed, and the
tracks' format. Each mode is measured from its own samples against the
root it plays; the phugoid against Lanchester; the signs against
model.py's conventions."""

from __future__ import annotations

import json
import math
import os
import tempfile
import unittest

import flight_helpers  # noqa: F401
import flight_report
from flight_helpers import showcase_aircraft
from helpers import RECORDINGS

from flight import motion
from flight.analysis import ControlPower, FlightResults, Request, analyse
from flight.lattice import Lattice
from flight.model import G, Air, Derivatives, MassProperties, Mode, PolarPoint, Reference, Trim
from flight.modes import eigenvalues, eigenvector, lanchester_period
from flight.motion import (
    Disturbance,
    LinearFlight,
    NoMotion,
    disturb,
    in_part_frame,
    mode_track,
    speed_track,
    to_layers,
    validate,
)
from flight.planform import aircraft_to_part

CRUISE = 12.0
SWEEP = os.path.join(RECORDINGS, "flying-wing-sweep", "results")

_CACHE = {}


def setUpModule():
    tmp = tempfile.TemporaryDirectory(prefix="cad-motion-")
    ac = showcase_aircraft()
    res = analyse(Lattice(10, 6), ac, Request(alphas=[float(a) for a in range(0, 13, 2)], speed=CRUISE), tmp.name)
    _CACHE.update(tmp=tmp, aircraft=ac, results=res, flight=LinearFlight(res, ac, Air(), "Flight Simulation 001"))


def tearDownModule():
    _CACHE["tmp"].cleanup()


# ---------------------------------------------------------------- helpers


def extrema(ts, ys):
    """Interior extrema of a sampled curve: (time, value). The samples
    are rounded, so a peak may be a run of equal ones: its time is the
    run's middle; a single sample is refined by the parabola through it
    and its neighbours."""
    out = []
    i = 1
    while i < len(ys) - 1:
        j = i
        while j + 1 < len(ys) - 1 and ys[j + 1] == ys[i]:
            j += 1
        before, after = ys[i] - ys[i - 1], ys[j + 1] - ys[j]
        if before * after < 0.0:
            if i == j:
                a, b, c = ys[i - 1], ys[i], ys[i + 1]
                den = a - 2.0 * b + c
                off = 0.5 * (a - c) / den if den else 0.0
                out.append((ts[i] + off * (ts[i + 1] - ts[i]), b - 0.25 * (a - c) * off))
            else:
                out.append((0.5 * (ts[i] + ts[j]), ys[i]))
        i = j + 1
    return out


def measured(ts, ys, n=None):
    """(period, decay rate) of a sampled damped or growing oscillation,
    with any offset: extrema come half a period apart, and each swing
    (one extremum to the next) is e^(sigma T/2) times the one before."""
    ex = extrema(ts, ys)[:n] if n else extrema(ts, ys)
    times = [t for t, _ in ex]
    period = 2.0 * (times[-1] - times[0]) / (len(times) - 1)
    swings = [abs(b[1] - a[1]) for a, b in zip(ex, ex[1:])]
    mids = [0.5 * (a[0] + b[0]) for a, b in zip(ex, ex[1:])]
    # least squares of log swing against time
    k = len(swings)
    mx = sum(mids) / k
    my = sum(math.log(s) for s in swings) / k
    sxx = sum((x - mx) ** 2 for x in mids)
    slope = sum((x - mx) * (math.log(s) - my) for x, s in zip(mids, swings)) / sxx
    return period, slope


def pitch_of(q):
    """The pitch angle (degrees) of a rotation about y only."""
    return math.degrees(2.0 * math.atan2(q[2], q[0]))


def trace(track, ident):
    for t in track["traces"]:
        if t["id"] == ident:
            return t["values"]
    raise KeyError(ident)


# -------------------------------------------------------------- rotations


class Rotations(unittest.TestCase):
    def test_signs_in_aircraft_axes(self):
        nose, right = (-1.0, 0.0, 0.0), (0.0, 1.0, 0.0)
        up = motion.rotate(motion._attitude(0.0, math.radians(10), 0.0, 0.0), nose)
        self.assertGreater(up[2], 0.1)  # nose up: the nose rises
        bank = motion.rotate(motion._attitude(0.0, 0.0, math.radians(10), 0.0), right)
        self.assertLess(bank[2], -0.1)  # right wing down
        turn = motion.rotate(motion._attitude(math.radians(10), 0.0, 0.0, 0.0), nose)
        self.assertGreater(turn[1], 0.1)  # nose right: towards +y
        trim = motion.rotate(motion._attitude(0.0, 0.0, 0.0, math.radians(9)), nose)
        self.assertAlmostEqual(math.degrees(math.atan2(trim[2], -trim[0])), 9.0, places=9)

    def test_eigenvector_navion(self):
        # Nelson's Navion (test_flight_modes): A v = lambda v for each root
        xu, xw, zu, zw, mu, mw, mwd, mq, u0, g = -0.045, 0.036, -0.369, -2.02, 0.0, -0.05, -0.0051, -2.053, 176.0, 32.2
        a = [[xu, xw, 0, -g], [zu, zw, u0, 0], [mu + mwd * zu, mw + mwd * zw, mq + mwd * u0, 0], [0, 0, 1, 0]]
        for root in eigenvalues(a):
            v = eigenvector(a, root)
            self.assertAlmostEqual(math.sqrt(sum(abs(z) ** 2 for z in v)), 1.0, places=12)
            res = max(abs(sum(a[i][j] * v[j] for j in range(4)) - root * v[i]) for i in range(4))
            self.assertLess(res, 1e-9 * (1.0 + abs(root)))
            big = max(v, key=abs)
            self.assertAlmostEqual(big.imag, 0.0, places=12)
            self.assertGreater(big.real, 0.0)


# ------------------------------------------------------------- the modes


class Modes(unittest.TestCase):
    """Each mode's track oscillates at its root's frequency and decays or
    grows at its rate, measured from the samples."""

    @classmethod
    def setUpClass(cls):
        cls.fl = _CACHE["flight"]
        cls.res = _CACHE["results"]
        cls.tracks = {m.name: mode_track(cls.fl, m.name) for m in cls.res.modes}

    def test_all_five(self):
        self.assertEqual(sorted(self.tracks), sorted(["short period", "phugoid", "roll", "spiral", "dutch roll"]))
        for name, tr in self.tracks.items():
            self.assertEqual(validate(tr), [], name)

    def check_oscillation(self, name, values, period_tol, rate_tol, n=None):
        tr = self.tracks[name]
        mode = self.res.mode(name)
        period, sigma = measured(tr["axis"]["values"], values, n)
        self.assertAlmostEqual(period, mode.period, delta=period_tol * mode.period, msg=name)
        self.assertAlmostEqual(sigma, mode.real, delta=rate_tol * abs(mode.real), msg=name)

    def test_short_period(self):
        # pitch, 60 samples a second; over in three swings
        self.check_oscillation("short period", trace(self.tracks["short period"], "pitch"), 0.03, 0.05, n=3)

    def test_phugoid(self):
        self.check_oscillation("phugoid", trace(self.tracks["phugoid"], "height"), 0.01, 0.10)

    def test_dutch_roll(self):
        self.check_oscillation("dutch roll", trace(self.tracks["dutch roll"], "bank"), 0.02, 0.05)

    def test_roll_and_spiral(self):
        for name in ("roll", "spiral"):
            tr = self.tracks[name]
            ts, bank = tr["axis"]["values"], trace(tr, "bank")
            mode = self.res.mode(name)
            # where the bank is still well measured (rounded to 0.001°)
            j = max(i for i, b in enumerate(bank) if abs(b) > 0.05 and ts[i] <= 3.0 / abs(mode.real))
            rate = math.log(bank[j] / bank[0]) / ts[j]
            self.assertAlmostEqual(rate, mode.real, delta=0.02 * abs(mode.real), msg=name)

    def test_phugoid_is_lanchesters_and_trades_height_for_speed(self):
        tr = self.tracks["phugoid"]
        mode = self.res.mode("phugoid")
        self.assertAlmostEqual(mode.period, lanchester_period(self.fl.u0), delta=0.12 * mode.period)
        ts = tr["axis"]["values"]
        pos = tr["pose"]["position"]
        h = trace(tr, "height")
        # the speed along the path from the positions
        speeds, heights = [], []
        for i in range(1, len(ts) - 1):
            d = [pos[3 * (i + 1) + k] - pos[3 * (i - 1) + k] for k in range(3)]
            speeds.append(math.sqrt(sum(x * x for x in d)) / (ts[i + 1] - ts[i - 1]))
            heights.append(h[i])
        n = len(speeds)
        ms, mh = sum(speeds) / n, sum(heights) / n
        cov = sum((s - ms) * (z - mh) for s, z in zip(speeds, heights))
        corr = cov / math.sqrt(sum((s - ms) ** 2 for s in speeds) * sum((z - mh) ** 2 for z in heights))
        self.assertLess(corr, -0.95)
        # nearly the same energy throughout: what it gains in height it
        # loses in speed (drag takes a little)
        energy = [z + s * s / (2.0 * G) for s, z in zip(speeds, heights)]
        self.assertLess(max(energy) - min(energy), 0.25 * (max(heights) - min(heights)))
        cap = tr["caption"]
        self.assertGreater(cap["height"]["gained"], 3.0)  # 2 m/s too fast: up to V dV / g x 2
        self.assertEqual(cap["start"], "Started 2 m/s too fast")

    def test_starts_along_the_mode(self):
        tr = self.tracks["short period"]
        self.assertAlmostEqual(trace(tr, "pitch")[0], 2.0, places=3)
        att = tr["pose"]["attitude"]
        self.assertAlmostEqual(pitch_of(att[0:4]) - self.res.cruise.alpha, 2.0, places=3)
        roll = self.tracks["roll"]
        self.assertAlmostEqual(trace(roll, "bank")[0], 5.0, places=3)
        self.assertLess(trace(roll, "bank")[3], 5.0)  # rolling back

    def test_captions(self):
        for name, tr in self.tracks.items():
            mode = self.res.mode(name)
            cap = tr["caption"]
            if mode.period is None:
                self.assertIsNone(cap["period"])
            else:
                self.assertAlmostEqual(cap["period"], mode.period, places=2)
            self.assertAlmostEqual(cap["half_time"], mode.half_time, delta=1e-3 + 1e-4 * abs(mode.half_time))
            self.assertEqual(cap["grows"], not mode.stable)
            # as the report's Flight modes row says it, word for word
            said = flight_report.mode_words(mode.to_json())
            self.assertEqual((cap["words"], cap["tone"]), (said["text"], said["tone"]), name)
            for word in ("eigen", "VLM", "Cm"):
                self.assertNotIn(word, json.dumps(cap))

    def test_words_as_the_report(self):
        # every branch: stable and growing, swinging or not, slow and fast
        for name in ("short period", "phugoid", "dutch roll", "roll", "spiral", "other"):
            for real, imag in ((-6.6, 13.5), (-0.02, 1.1), (-0.5, 0.0), (-9.2, 0.0), (-2.0, 0.0), (0.04, 0.0),
                               (0.2, 3.6), (0.3, 0.0), (0.0, 1.0), (-0.0024, 0.0)):
                m = Mode(name, real, imag).to_json()
                self.assertEqual(motion.mode_words(name, real, imag), flight_report.mode_words(m), (name, real, imag))

    def test_ghosts(self):
        sp = self.tracks["phugoid"]
        quarter = self.res.mode("phugoid").period / 4.0
        g = sp["ghosts"]
        self.assertAlmostEqual(g[1] - g[0], quarter, delta=1e-3)
        self.assertLessEqual(len(g), motion.MAX_GHOSTS + 1)
        roll = self.tracks["roll"]["ghosts"]
        self.assertEqual(len(roll), motion.GHOSTS_REAL + 1)
        self.assertLess(roll[-1], 0.5)  # while it moves, not the calm after

    def test_exaggeration(self):
        sp = self.tracks["short period"]
        n = sp["motion"]["factor"]
        self.assertGreater(n, 1)
        self.assertEqual(sp["exaggerated"]["factor"], n)
        a1, an = sp["pose"]["attitude"], sp["exaggerated"]["attitude"]
        trim = self.res.cruise.alpha
        for i in range(0, len(a1) // 4, 5):
            d1 = pitch_of(a1[4 * i:4 * i + 4]) - trim
            dn = pitch_of(an[4 * i:4 * i + 4]) - trim
            self.assertAlmostEqual(dn, n * d1, delta=0.01 + 0.01 * abs(dn))
        # the trimmed path is not scaled: heights scale, the forward run does not
        p1, pn = sp["pose"]["position"], sp["exaggerated"]["position"]
        last = len(p1) - 3
        self.assertAlmostEqual(pn[last], p1[last], delta=0.05)
        z0 = self.fl.cg[2]
        self.assertAlmostEqual(pn[last + 2] - z0, n * (p1[last + 2] - z0), delta=1e-3 + 0.02 * abs(pn[last + 2] - z0))
        # a mode already big plays at x1
        self.assertEqual(self.tracks["spiral"]["motion"]["factor"], 1)
        self.assertNotIn("exaggerated", self.tracks["spiral"])
        self.assertEqual(motion.suggested_factor(2.0), 5)
        self.assertEqual(motion.suggested_factor(20.0), 1)

    def test_growing_mode_stops_where_the_model_does(self):
        old = motion.STARTS["dutch roll"]
        motion.STARTS["dutch roll"] = (old[0], old[1], 8.0, old[3])
        try:
            tr = mode_track(self.fl, "dutch roll")
        finally:
            motion.STARTS["dutch roll"] = old
        self.assertIsNotNone(tr["caption"]["stopped"])
        self.assertLess(tr["axis"]["values"][-1], self.tracks["dutch roll"]["axis"]["values"][-1])
        self.assertEqual(validate(tr), [])

    def test_mode_sizes(self):
        # about 30 samples a second; the phugoid's 40 s and its JSON
        ph = self.tracks["phugoid"]
        n = len(ph["axis"]["values"])
        self.assertAlmostEqual(ph["axis"]["values"][-1], 7 * self.res.mode("phugoid").period, delta=0.1)
        self.assertAlmostEqual((n - 1) / ph["axis"]["values"][-1], 30.0, delta=0.5)
        size = len(json.dumps(ph, separators=(",", ":"), allow_nan=False))
        self.assertLess(size, 100_000)
        for tr in self.tracks.values():
            json.dumps(tr, allow_nan=False)


# ------------------------------------------------------------- disturb it


class Disturb(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.fl = _CACHE["flight"]
        cls.res = _CACHE["results"]

    def run1(self, d, **kw):
        out = disturb(self.fl, d, **kw)
        self.assertEqual(validate(out), [])
        return out, out["runs"][0]

    def test_no_input_stays_on_the_trimmed_path(self):
        for d in (Disturbance("updraft", 0.0), Disturbance("side_gust", 0.0), Disturbance("stick", 0.0, axis="roll")):
            out, run = self.run1(d)
            ts = out["axis"]["values"]
            pos, att = run["pose"]["position"], run["pose"]["attitude"]
            cx, cy, cz = self.fl.cg
            trim = motion._attitude(0.0, 0.0, 0.0, self.fl.alpha0)
            for i in range(len(ts)):
                t = i / motion.SAMPLE_RATE  # the axis is rounded to 0.1 ms
                self.assertAlmostEqual(pos[3 * i], cx - self.fl.u0 * t, delta=2e-4)
                self.assertAlmostEqual(pos[3 * i + 1], cy, delta=1e-4)
                self.assertAlmostEqual(pos[3 * i + 2], cz, delta=1e-4)
                for k in range(4):
                    self.assertAlmostEqual(att[4 * i + k], trim[k], delta=1e-5)
            self.assertEqual(run["verdicts"]["level_after"]["value"], 0.0)
            self.assertIsNone(run["verdicts"]["departs"]["value"])

    def test_symmetric_gusts_stay_symmetric(self):
        for what in ("updraft", "headwind"):
            _, run = self.run1(Disturbance(what, 3.0))
            self.assertEqual(max(abs(v) for v in trace(run, "bank")), 0.0, what)
            self.assertEqual(max(abs(v) for v in trace(run, "off_course")), 0.0, what)
            self.assertEqual(run["verdicts"]["heading"]["value"], 0.0)
            self.assertNotEqual(run["verdicts"]["pitch_max"]["value"], 0.0)

    def test_a_side_gust_does_not_pitch(self):
        _, run = self.run1(Disturbance("side_gust", 3.0))
        self.assertEqual(run["verdicts"]["pitch_max"]["value"], 0.0)
        self.assertEqual(run["verdicts"]["speed"]["value"], 0.0)

    def early(self, run, out, seconds):
        """Index of the sample ``seconds`` after the disturbance starts."""
        ts = out["axis"]["values"]
        return min(range(len(ts)), key=lambda i: abs(ts[i] - (out["input"]["start"] + seconds)))

    def test_side_gust_signs(self):
        # from the left: the wings' sweep and dihedral roll it right (away),
        # its sweep turns the nose left (into the wind); from the right,
        # the mirror image
        for strength, sign in ((3.0, 1.0), (-3.0, -1.0)):
            out, run = self.run1(Disturbance("side_gust", strength, 1.0))
            i = self.early(run, out, 0.5)
            self.assertGreater(sign * trace(run, "bank")[i], 1.0)
            pos = run["pose"]["position"]
            att = run["pose"]["attitude"]
            nose = motion.rotate(att[4 * i:4 * i + 4], (-1.0, 0.0, 0.0))
            self.assertLess(sign * nose[1], 0.0)  # nose to the left (-y) for a gust from the left
            self.assertEqual(len(pos), 3 * run["samples"])

    def test_updraft_and_headwind_signs(self):
        out, run = self.run1(Disturbance("updraft", 3.0, 1.0))
        end = self.early(run, out, 1.0)
        self.assertGreater(trace(run, "height")[end], 0.1)  # lifted
        att = run["pose"]["attitude"]
        first = self.early(run, out, 0.4)
        self.assertLess(pitch_of(att[4 * first:4 * first + 4]), self.res.cruise.alpha - 1.0)  # noses into it
        out, run = self.run1(Disturbance("headwind", 3.0, 1.0))
        i = self.early(run, out, 0.6)
        att = run["pose"]["attitude"]
        # more speed through the air lifts the nose
        self.assertGreater(pitch_of(att[4 * i:4 * i + 4]), self.res.cruise.alpha + 1.0)
        self.assertGreater(trace(run, "height")[self.early(run, out, 1.0)], 0.1)
        self.assertGreater(run["verdicts"]["speed"]["value"], 2.0)

    def test_stick_signs(self):
        out, run = self.run1(Disturbance("stick", 2.0, 0.5))  # a pull
        i = self.early(run, out, 0.5)
        att = run["pose"]["attitude"]
        self.assertGreater(pitch_of(att[4 * i:4 * i + 4]), self.res.cruise.alpha + 1.0)
        trim = self.res.cruise.pitch
        mid = self.early(run, out, 0.25)
        for s in run["surfaces"]:
            self.assertAlmostEqual(s["angle"][0], trim, places=2)
            self.assertAlmostEqual(s["angle"][mid], trim - 2.0, delta=0.05)  # trailing edges up (the nearest sample)
        out, run = self.run1(Disturbance("stick", 2.0, 0.5, axis="roll"))  # to the right
        i = self.early(run, out, 0.5)
        self.assertGreater(trace(run, "bank")[i], 1.0)
        angles = {s["name"]: s["angle"][self.early(run, out, 0.25)] for s in run["surfaces"]}
        self.assertLess(angles["Elevon R"], trim - 1.9)  # the right one up
        self.assertGreater(angles["Elevon L"], trim + 1.9)  # the left one down

    def test_verdicts_and_comparison(self):
        heavy = showcase_aircraft(inertia=(0.044, 0.012, 0.060, 0.0))
        other = LinearFlight(self.res, heavy, Air(), "Flight Simulation 002")
        out = disturb(self.fl, Disturbance("updraft", 3.0), compare=other)
        self.assertEqual(validate(out), [])
        a, b = out["runs"]
        self.assertEqual((a["name"], b["name"]), ("Flight Simulation 001", "Flight Simulation 002"))
        self.assertEqual(a["samples"], b["samples"])
        self.assertEqual(b["lane_offset"], [0.0, round(motion.LANE_SPANS * self.res.reference.span, 3), 0.0])
        self.assertNotEqual(a["verdicts"]["pitch_max"]["value"], b["verdicts"]["pitch_max"]["value"])
        v = a["verdicts"]
        self.assertAlmostEqual(v["off_course"]["after"], motion.DISTURB_SECONDS, places=2)
        self.assertAlmostEqual(out["axis"]["values"][-1], motion.LEAD_IN + motion.DISTURB_SECONDS, places=3)
        self.assertEqual(out["input"]["words"], "A 3.0 m/s updraft, over 1.0 s")
        self.assertEqual(max(out["input"]["values"]), 3.0)

    def test_departs_or_settles(self):
        # the showcase as modelled has no fins: its Dutch roll grows, so
        # a side gust ends past the bank the model holds for, and the run
        # stops there; were it to settle, the wings would level
        out, run = self.run1(Disturbance("side_gust", 3.0))
        v = run["verdicts"]
        if v["departs"]["value"] is not None:
            self.assertLess(run["samples"], len(out["axis"]["values"]))
            self.assertGreaterEqual(abs(trace(run, "bank")[-1]), motion.LIMITS["bank"])
            self.assertIsNone(v["level_after"]["value"])
        else:
            self.assertEqual(run["samples"], len(out["axis"]["values"]))
            self.assertIsNotNone(v["level_after"]["value"])

    def test_a_sharp_updraft_stalls(self):
        # the light wing rides a gust that builds over a second (it rises
        # with the air in a few tenths), but not one over a third of that
        _, run = self.run1(Disturbance("updraft", 3.0, 0.3))
        self.assertIsNotNone(run["verdicts"]["stall"]["value"])
        self.assertIn("Stalls", run["verdicts"]["stall"]["text"])
        _, run = self.run1(Disturbance("updraft", 3.0, 1.0))
        self.assertIsNone(run["verdicts"]["stall"]["value"])


# ------------------------------------------------------- the speed scrubber


class Speeds(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.res = _CACHE["results"]
        cls.ac = _CACHE["aircraft"]
        cls.track = speed_track(cls.res, cls.ac)

    def at(self, v, key):
        xs = self.track["axis"]["values"]
        ys = self.track["values"][key]
        for i in range(len(xs) - 1):
            if xs[i] <= v <= xs[i + 1]:
                t = (v - xs[i]) / (xs[i + 1] - xs[i])
                return ys[i] + t * (ys[i + 1] - ys[i])
        raise ValueError(v)

    def test_format(self):
        self.assertEqual(validate(self.track), [])
        json.dumps(self.track, allow_nan=False)

    def test_matches_the_analysis(self):
        for t in self.res.trim_curve:
            self.assertAlmostEqual(self.at(t.speed, "alpha"), t.alpha, delta=0.02)
            self.assertAlmostEqual(self.at(t.speed, "pitch"), t.pitch, delta=0.02)
        # the cruise's elevons were trimmed at the speed asked for; the
        # engine's own trim with them flies 0.2 m/s slower, a tenth of a
        # degree apart
        c = self.res.cruise
        self.assertAlmostEqual(self.at(CRUISE, "pitch"), c.pitch, delta=0.02)
        self.assertAlmostEqual(self.at(c.speed, "alpha"), c.alpha, delta=0.15)
        self.assertAlmostEqual(self.at(c.speed, "pitch"), c.pitch, delta=0.3)

    def test_zones(self):
        z = self.track["zones"]
        self.assertEqual([x["zone"] for x in z], ["stalls", "slow", "comfortable", "twitchy"])
        self.assertEqual([x["tone"] for x in z], ["error", "warning", "success", "warning"])
        xs = self.track["axis"]["values"]
        self.assertAlmostEqual(z[0]["from"], xs[0], places=3)
        self.assertAlmostEqual(z[-1]["to"], xs[-1], places=3)
        v_stall = self.track["stall"]["speed"]
        self.assertAlmostEqual(z[1]["to"], motion.SLOW_MARGIN * v_stall, places=2)
        self.assertEqual(self.track["stall"]["source"], "assumed")
        cl = 2.0 * self.ac.mass.weight / (Air().density * self.res.reference.area * v_stall ** 2)
        self.assertAlmostEqual(cl, motion.ASSUMED_CL_MAX, places=3)
        # twitchy where a degree of elevon pulls half a g
        self.assertAlmostEqual(self.at(z[3]["from"], "g_per_degree"), motion.TWITCHY_G_PER_DEGREE, delta=0.01)
        self.assertTrue(z[2]["from"] < self.res.cruise.speed < z[2]["to"])
        stalled = [v for v, ok in zip(xs, self.track["values"]["trimmed"]) if not ok]
        self.assertTrue(all(v < v_stall for v in stalled))

    def test_forces_and_glide(self):
        w = self.ac.mass.weight
        forces = {f["id"]: f for f in self.track["forces"]}
        self.assertAlmostEqual(forces["lift"]["values"][0], w, places=3)
        self.assertAlmostEqual(forces["weight"]["values"][0], w, places=3)
        xs = self.track["axis"]["values"]
        for i in range(0, len(xs), 7):
            v = max(xs[i], self.track["stall"]["speed"])
            drag = forces["drag"]["values"][i]
            glide = self.track["values"]["glide"][i]
            self.assertAlmostEqual(drag, w / glide, delta=1e-3 * w)  # drag x glide = lift
            self.assertAlmostEqual(self.track["values"]["sink"][i], v / glide, delta=2e-3)
        # nose up at the trim angle, about y
        att = self.track["pose"]["attitude"]
        for i in range(0, len(xs), 9):
            self.assertAlmostEqual(pitch_of(att[4 * i:4 * i + 4]), self.track["values"]["alpha"][i], delta=2e-3)

    def test_elevons_by_their_mix(self):
        surf = {s["name"]: s["angle"] for s in self.track["surfaces"]}
        self.assertEqual(surf["Elevon L"], surf["Elevon R"])  # pitch: both alike
        for a, b in zip(self.track["values"]["pitch"], surf["Elevon R"]):
            self.assertAlmostEqual(a, b, delta=0.006)  # rounded to 0.001 and 0.01

    def test_unstable_is_twitchy_throughout(self):
        res = FlightResults.from_json(self.res.to_json())
        res.static_margin = -0.02
        tr = speed_track(res, self.ac)
        self.assertEqual([z["zone"] for z in tr["zones"]], ["stalls", "slow", "twitchy"])
        self.assertIsNotNone(tr["twitchy"]["note"])

    def test_a_stall_the_polar_shows(self):
        res = FlightResults.from_json(self.res.to_json())
        # lift falls past 10 degrees: the stall is there
        for p in res.polar:
            if p.alpha > 10.0:
                p.CL -= 0.2
        tr = speed_track(res, self.ac)
        self.assertEqual(tr["stall"]["source"], "polar")
        self.assertFalse(any(tr["values"]["extrapolated"]))
        self.assertLessEqual(max(tr["values"]["alpha"]), 10.0 + 1e-6)

    @unittest.skipUnless(os.path.isdir(SWEEP), "the sweep's recording is not there (recordings/flying-wing-sweep)")
    def test_from_the_wind_tunnel(self):
        from flight import sweep_store
        from flight.tunnel import analyse_sweep

        tunnel = analyse_sweep(sweep_store.load(SWEEP), self.ac.mass, Air(), pitch=self.res.control_power["pitch"],
                               speed=CRUISE)
        tr = speed_track(tunnel.flight, self.ac, stall_speed=tunnel.stall.speed)
        self.assertEqual(validate(tr), [])
        self.assertEqual(tr["stall"]["source"], "given")
        self.track_ = tr
        xs, al = tr["axis"]["values"], tr["values"]["alpha"]
        for t in tunnel.flight.trim_curve:
            if xs[0] <= t.speed <= xs[-1]:
                i = min(range(len(xs) - 1), key=lambda k: abs(xs[k] - t.speed))
                j = i + 1 if xs[i] <= t.speed else i - 1
                y = al[i] + (t.speed - xs[i]) / (xs[j] - xs[i]) * (al[j] - al[i])
                self.assertAlmostEqual(y, t.alpha, delta=0.05)
        # no stability from the tunnel: nothing to play
        with self.assertRaises(NoMotion):
            LinearFlight(tunnel.flight, self.ac)


# ---------------------------------------------------------------- the format


class Format(unittest.TestCase):
    """The tracks' shape on a model built by hand (flow5's derivatives for
    the showcase, test_flight_modes), no engine run: keys, sizes, the
    validator, and the part's frame."""

    @classmethod
    def setUpClass(cls):
        d = Derivatives(
            {
                "CL_a": 3.5835, "Cm_a": -0.36515, "CL_q": 4.194, "Cm_q": -1.383, "CD_a": 0.2,
                "CY_b": -0.0056897, "CY_p": -0.080467, "CY_r": 0.0040816,
                "Cl_b": -0.021366, "Cl_p": -0.32325, "Cl_r": -0.013051,
                "Cn_b": -2.2041e-07, "Cn_p": -0.0024952, "Cn_r": -0.00012946,
            },
            {"pitch": {"CL": 1.42, "Cm": -0.573}, "roll": {"Cl": 0.305, "Cn": -0.003}},
        )
        ref = Reference(0.19575, 0.9, 0.2336, (-0.0372, 0.19, 0.0))
        trim = Trim(8.80133, 12.077, 0.451713, 0.0364, -4.47)
        polar = [PolarPoint(a, 12.0, 0.009 + 0.0636 * a, 0.007 + 0.0003 * a * a, 0.0111 - 0.0071 * a)
                 for a in range(0, 13, 2)]
        res = FlightResults("hand", "", ref, True, polar=polar, derivatives=d, cruise=trim, static_margin=0.1,
                            neutral_point=0.0274,
                            control_power={"pitch": ControlPower(0.0248, -0.0100), "roll": ControlPower(Cl=0.00533)},
                            trim_curve=[Trim(5.0, 14.0, 0.3, 0.02, -2.0), Trim(2.0, 22.0, 0.13, 0.008, 0.1)])
        from flight.modes import flight_modes

        ac = showcase_aircraft()
        res.modes = flight_modes(d, ac.mass, ref, Air(), trim)
        cls.ac, cls.res = ac, res
        cls.fl = LinearFlight(res, ac, Air())

    def test_mode_track_keys_and_sizes(self):
        tr = mode_track(self.fl, "phugoid", factor=2)
        for key in ("format", "kind", "id", "title", "view", "frame", "axis", "pose", "surfaces", "ghosts", "trail",
                    "traces", "caption", "motion", "exaggerated"):
            self.assertIn(key, tr)
        n = len(tr["axis"]["values"])
        self.assertEqual(len(tr["pose"]["position"]), 3 * n)
        self.assertEqual(len(tr["pose"]["attitude"]), 4 * n)
        self.assertEqual(len(tr["exaggerated"]["attitude"]), 4 * n)
        self.assertEqual([len(s["angle"]) for s in tr["surfaces"]], [1, 1])
        self.assertEqual(tr["frame"]["forward"], [-1.0, 0.0, 0.0])
        self.assertEqual(tr["frame"]["up"], [0.0, 0.0, 1.0])
        self.assertEqual(validate(tr), [])
        # neighbouring attitudes on the same side, for interpolation
        att = tr["pose"]["attitude"]
        for i in range(n - 1):
            self.assertGreater(sum(att[4 * i + k] * att[4 * i + 4 + k] for k in range(4)), 0.0)

    def test_validate_finds_what_is_wrong(self):
        tr = mode_track(self.fl, "roll", factor=1)
        broken = json.loads(json.dumps(tr))
        broken["pose"]["attitude"] = broken["pose"]["attitude"][:-4]
        broken["traces"][0]["values"].append(0.0)
        broken["surfaces"][0]["angle"] = [0.0, 1.0]
        del broken["frame"]["up"]
        problems = validate(broken)
        self.assertEqual(len(problems), 4, problems)
        self.assertTrue(validate({"format": "x"}))

    def test_disturbance_and_speeds_keys(self):
        out = disturb(self.fl, Disturbance("stick", axis="roll"), seconds=5.0)
        self.assertEqual(validate(out), [])
        run = out["runs"][0]
        n = run["samples"]
        self.assertEqual([len(s["angle"]) for s in run["surfaces"]], [n, n])
        self.assertEqual(len(out["axis"]["values"]), int(round((motion.LEAD_IN + 5.0) * motion.SAMPLE_RATE)) + 1)
        sp = speed_track(self.res, self.ac)
        self.assertEqual(validate(sp), [])
        self.assertEqual(len(sp["pose"]["position"]), 3)

    def test_in_part_frame(self):
        # a point of the part posed in aircraft axes and then taken to the
        # part's frame lands where the part-frame track puts it
        tr = mode_track(self.fl, "spiral", factor=1)
        part = in_part_frame(tr, "+y")
        self.assertEqual(validate(part), [])
        self.assertEqual(part["frame"]["units"], "mm")
        self.assertEqual(part["frame"]["forward"], [0.0, -1.0, 0.0])  # the showcase's nose is at -Y
        pivot_a, pivot_p = tr["frame"]["pivot"], part["frame"]["pivot"]
        point_a = (-0.1, 0.3, 0.02)  # a wing point, aircraft axes
        point_p = aircraft_to_part(point_a, "+y")
        for i in (0, len(tr["axis"]["values"]) // 2, len(tr["axis"]["values"]) - 1):
            qa = tr["pose"]["attitude"][4 * i:4 * i + 4]
            qp = part["pose"]["attitude"][4 * i:4 * i + 4]
            pa = tr["pose"]["position"][3 * i:3 * i + 3]
            pp = part["pose"]["position"][3 * i:3 * i + 3]
            wa = [a + b for a, b in zip(pa, motion.rotate(qa, [x - c for x, c in zip(point_a, pivot_a)]))]
            wp = [a + b for a, b in zip(pp, motion.rotate(qp, [x - c for x, c in zip(point_p, pivot_p)]))]
            want = aircraft_to_part(wa, "+y")
            for k in range(3):
                self.assertAlmostEqual(wp[k], want[k], delta=0.2)  # mm: positions to 0.1 mm
        dist = in_part_frame(disturb(self.fl, Disturbance("side_gust"), compare=self.fl, seconds=3.0), "+y")
        self.assertEqual(validate(dist), [])
        self.assertEqual(dist["runs"][1]["lane_offset"][0], -round(motion.LANE_SPANS * 0.9 * 1000, 3))


class Layers(unittest.TestCase):
    """The tracks as protocol 2 carries them:
    a ``motion`` layer per posed part, its metadata under ``motion``, its
    arrays as ``tab.layer`` takes them; the host's own decoding is
    cad-extension's ``motion`` (its tests parse the same shape)."""

    @classmethod
    def setUpClass(cls):
        Format.setUpClass()  # the model built by hand
        cls.fl, cls.res, cls.ac = Format.fl, Format.res, Format.ac

    def shapes(self, arrays):
        return {name: (dtype, len(a) // width if width else len(a), width) for name, dtype, width, a in arrays}

    def test_a_picked_hinge_comes_back_where_it_was_picked(self):
        """what the host turns an elevon about is the
        line the user picked, in the part's frame and millimetres, however
        the air runs along the part and wherever its root is: picked (the
        part, mm), into aircraft axes from the root (the run), kept in the
        report, read back with the root put back (``aircraft_of``) and sent
        in the part's frame (``to_layers``)."""
        import aircraft
        from flight_motion import Motions

        from flight.model import ControlSurface

        for direction, picked, off in (
                ("+y", ([110.0, 102.84, 13.96], [410.0, 214.51, 25.44]), 0.0),
                ("+y", ([160.0, 102.84, 13.96], [460.0, 214.51, 25.44]), -0.05),
                ("-x", ([80.0, 160.0, 14.0], [40.0, 460.0, 25.0]), 0.05),
                ("+x", ([-80.0, -110.0, 14.0], [-40.0, -410.0, 25.0]), 0.0)):
            a, b = aircraft.hinge_in_aircraft({"from": picked[0], "to": picked[1]}, direction, off)
            cs = ControlSurface("Elevon L", "Wing", (a, b), (a[1], b[1]), {"pitch": 1.0})
            summary = {"view": {"root_offset": off, "direction": direction},
                       "aircraft": {"name": "A", "mass": self.ac.mass.to_json(), "controls": [cs.to_json()]}}
            ac = Motions.aircraft_of(summary)
            tr = speed_track(self.res, ac)
            (layer, _), = to_layers(tr, direction, "speeds", bodies={"Elevon L": ["E"]})
            (surface,) = layer["motion"]["surfaces"]
            got = sorted(surface["hinge"])
            want = sorted(list(p) for p in picked)
            for g, w in zip(got, want):
                self.assertLess(math.dist(g, w), 1e-3, (direction, off, got, want))

    def test_mode(self):
        tr = mode_track(self.fl, "phugoid", factor=2)
        (layer, arrays), = to_layers(tr, "+y", bodies={"Elevon R": ["Loft003"]})
        meta = layer["motion"]
        n = len(tr["axis"]["values"])
        self.assertEqual((layer["id"], layer["kind"], meta["group"], meta["samples"]), ("motion", "motion", "motion", n))
        self.assertEqual((meta["axis"]["quantity"], meta["camera"], meta["track"]), ("time", "side", "mode"))
        self.assertEqual(meta["frame"]["forward"], [0.0, -1.0, 0.0])
        self.assertEqual(meta["frame"]["speed"], tr["frame"]["speed"])
        self.assertEqual(meta["exaggerated"], {"factor": 2})
        self.assertEqual(meta["playback"], {"play": True})
        self.assertEqual(meta["caption"]["title"], "Phugoid")
        self.assertEqual(meta["caption"]["lines"], [tr["caption"]["words"], tr["caption"]["start"]])
        self.assertEqual(meta["trail"], {"fade": tr["trail"]["fade"]})
        self.assertEqual(meta["ghosts"], tr["ghosts"])
        sh = self.shapes(arrays)
        self.assertEqual(sh["t"], ("f32", n, 1))
        self.assertEqual(sh["positions"], ("f32", n, 3))
        self.assertEqual(sh["attitudes"], ("f32", n, 4))
        self.assertEqual(sh["exaggerated.attitudes"], ("f32", n, 4))
        self.assertEqual(sh["angles"], ("f32", 1, 2))  # held at trim: one row, a column per surface
        self.assertEqual(sh["trace.height"], ("f32", n, 1))
        self.assertEqual([(s["name"], s["bodies"]) for s in meta["surfaces"]],
                         [("Elevon R", ["Loft003"]), ("Elevon L", [])])
        json.dumps(layer, allow_nan=False)
        size = sum(len(a) * a.itemsize for _, _, _, a in arrays)
        self.assertEqual(size, 4 * (1 + 3 + 4 + 3 + 4 + 1) * n + 4 * 2)  # f32: t, two poses, a trace; the angles
        # a fast mode can carry its own, slower, rates
        (slow, _), = to_layers(tr, "+y", playback={"rate": 0.25, "rates": [0.25, 0.5, 1]})
        self.assertEqual(slow["motion"]["playback"], {"play": True, "rate": 0.25, "rates": [0.25, 0.5, 1]})
        # and does by default (B): a mode over in
        # 3 s or less opens at ¼×, ¼× ½× 1× to choose from
        sp = mode_track(self.fl, "short period")
        (fast, _), = to_layers(sp, "+y")
        self.assertLessEqual(sp["axis"]["values"][-1], 3.0)
        self.assertEqual(fast["motion"]["playback"], {"play": True, "rate": 0.25, "rates": [0.25, 0.5, 1.0]})
        self.assertIsNone(motion.playback_for(tr), "the phugoid at 1×")

    def test_disturbance_and_speeds(self):
        out = disturb(self.fl, Disturbance("side_gust"), compare=self.fl, seconds=3.0)
        layers = to_layers(out, "+y")
        self.assertEqual([m["id"] for m, _ in layers], ["motion", "motion.1"])
        self.assertEqual({m["motion"]["group"] for m, _ in layers}, {"motion"})
        for (layer, arrays), run in zip(layers, out["runs"]):
            meta = layer["motion"]
            sh = self.shapes(arrays)
            n = run["samples"]
            self.assertEqual(sh["t"], ("f32", n, 1))
            self.assertEqual(sh["positions"], ("f32", n, 3))
            self.assertEqual(sh["angles"], ("f32", 1, 2))  # a gust: the elevons hold their trim
            self.assertEqual(sh["wind"], ("f32", n, 1))
            self.assertEqual(meta["lane"]["index"], run["lane"])
            self.assertEqual(meta["camera"], "behind")
            # the air moves to the right wing: the part's -x for the showcase
            self.assertEqual(meta["wind"]["direction"], [-1.0, 0.0, 0.0])
            self.assertEqual(meta["marks"], [{"at": motion.LEAD_IN, "label": "Hit", "tone": "warning"}])
        lane = layers[1][0]["motion"]["lane"]
        self.assertEqual(lane["offset"][0], -round(motion.LANE_SPANS * 0.9 * 1000, 3))
        # the stick moves the elevons: an angle a sample, and no wind
        stick = to_layers(disturb(self.fl, Disturbance("stick"), seconds=3.0), "+y")
        (layer, arrays), = stick
        self.assertEqual(self.shapes(arrays)["angles"], ("f32", layer["motion"]["samples"], 2))
        self.assertNotIn("wind", layer["motion"])
        sp = speed_track(self.res, self.ac)
        (layer, arrays), = to_layers(sp, "+y", "speeds")
        meta = layer["motion"]
        sh = self.shapes(arrays)
        n = len(sp["axis"]["values"])
        self.assertEqual((meta["axis"]["quantity"], meta["camera"]), ("speed", "right"))
        self.assertEqual(sh["positions"], ("f32", 1, 3))
        self.assertEqual(sh["force.drag"], ("f32", n, 1))
        self.assertEqual(len(meta["scrubber"]["zones"]), 4)
        self.assertEqual({z["tone"] for z in meta["scrubber"]["zones"]}, {"error", "warning", "good"})
        self.assertEqual(len(meta["scrubber"]["lines"]), n)
        self.assertFalse(meta["playback"]["play"])
        cruise = next(m["speed"] for m in sp["marks"] if m["id"] == "cruise")
        self.assertEqual(meta["playback"]["start"], cruise)
        self.assertEqual([f["tone"] for f in meta["forces"]], ["good", "info", "warning"])
        json.dumps(layer, allow_nan=False)


class NoControlSurfaces(unittest.TestCase):
    """A wing with no control surfaces that does not trim by itself: the analysis holds it at its lift at the
    cruise speed and works its modes out there, with no ``cruise``. Every
    Play said to run a Flight Analysis, as if none had run: the flight
    asked for ``cruise`` where it flies from ``stability_trim``. What
    needs the control surfaces (the stick, the speed scrubber) says so."""

    @classmethod
    def setUpClass(cls):
        ac = showcase_aircraft(cg_x=0.03)  # nose-heavy: no positive-lift trim
        ac.controls = []
        res = analyse(Lattice(10, 6), ac, Request(alphas=[float(a) for a in range(-2, 11)], speed=CRUISE), "")
        assert res.cruise is None and len(res.modes) == 5, (res.cruise, res.modes)
        cls.ac = ac
        # as the report keeps them
        cls.res = FlightResults.from_json(json.loads(json.dumps(res.to_json())))

    def test_its_modes_play(self):
        fl = LinearFlight(self.res, self.ac, Air(), "Flight Simulation 001")
        self.assertAlmostEqual(fl.u0, self.res.stability_trim.speed)
        for name in motion.TITLES:
            tr = mode_track(fl, name)
            self.assertEqual(validate(tr), [], name)
        tr = disturb(fl, Disturbance("side_gust"))
        self.assertEqual(validate(tr), [])

    def test_what_needs_control_surfaces_says_so(self):
        fl = LinearFlight(self.res, self.ac, Air())
        for axis in ("pitch", "roll"):
            with self.assertRaises(NoMotion) as e:
                disturb(fl, Disturbance("stick", axis=axis))
            self.assertIn("does not have any. Give a body the Control surface role", str(e.exception))
        with self.assertRaises(NoMotion) as e:
            speed_track(self.res, self.ac)
        self.assertIn("does not have any. Give a body the Control surface role", str(e.exception))
        self.assertNotIn("run a Flight Analysis", str(e.exception))

    def test_without_stability_it_says_what_did_not_run(self):
        res = FlightResults.from_json(self.res.to_json())
        res.derivatives = None
        res.warnings.append("Stability could not be computed: no trimmed point")
        with self.assertRaises(NoMotion) as e:
            LinearFlight(res, self.ac)
        self.assertIn("could not be calculated. No trimmed point.", str(e.exception))
        self.assertNotIn("wind tunnel", str(e.exception))
        res.engine = motion.TUNNEL_ENGINE
        with self.assertRaises(NoMotion) as e:
            LinearFlight(res, self.ac)
        self.assertIn("the wind tunnel does not calculate", str(e.exception))

    def test_in_the_report(self):
        """Flight Modes, Disturb and Speed Range of the report, its plots, through the tab's ``flight_motion.Motions`` (a
        fake tab): a wing without control surfaces plays its modes and
        flies a disturbance as if trimmed; Speed Range says why it has
        nothing to show, and is not selected."""
        import flight_motion
        import wire
        from types import SimpleNamespace

        sent = []
        tab = SimpleNamespace(selected="r1", part={"bodies": []}, sims=[],
                              layer=lambda layer, arrays=None: sent.append(layer["id"]))
        summary = {"results": self.res.to_json(), "view": {"direction": "+y"},
                   "aircraft": {"name": "Flight Simulation 001", "mass": self.ac.mass.to_json(), "controls": []}}
        r = SimpleNamespace(id="r1", summary=summary, when="2026-10-17 08:00", plots={})
        a = SimpleNamespace(kind="flight_analysis", sim=SimpleNamespace(name="Flight Simulation 001"))
        m = flight_motion.Motions(tab)
        buttons = m.mode_buttons(r, None)
        self.assertFalse(any(b.get("disabled") for b in buttons.values()))
        m.action("play_mode", {"mode": "phugoid"}, a, r)
        self.assertEqual(tab.selected, "r1/flight_modes")
        m.sync(a, r, "flight_modes")
        self.assertIn("motion", sent)
        # Show Speed Range refused, said by what asked, with what to do; not selected with nothing in the view
        with self.assertRaises(wire.Refusal) as e:
            m.action("speeds", None, a, r)
        self.assertEqual(e.exception.title, "Unable to show the speed range")
        self.assertIn("Control surface role", e.exception.reason)
        self.assertEqual(e.exception.todo, "In Flight Simulation 001's Aircraft settings, give the bodies that "
                                           "steer it the Control surface role, then run the Flight Analysis again.")
        self.assertEqual(tab.selected, "r1/flight_modes", "Speed Range not selected with nothing in the view")
        row = m.warning_row("speed_range", m.speeds_why)
        self.assertEqual((row["title"], row["text"], row["tone"]),
                         ("There are no speeds to show", "No body is a control surface.", "warning"))
        m.action("disturb", None, a, r)
        self.assertEqual(tab.selected, "r1/disturb")
        note = m.disturb_controls(a, r)[-1]["text"]
        self.assertIn("%s m/s" % flight_motion._fmt(self.res.stability_trim.speed), note)
        self.assertIn("there are no control surfaces", note)
        sent.clear()
        m.sync(a, r, "disturb")
        self.assertIn("motion", sent, "a side gust flies without control surfaces")
        self.assertIsNone(m.why)
        # the stick: Fly Again refused, the plot selected all the same, its
        # tool pane's warning row while the reason holds
        m.input("disturb_what", "stick", a, r)
        with self.assertRaises(wire.Refusal) as e:
            m.action("fly", None, a, r)
        self.assertEqual(e.exception.title, "Unable to move the stick")
        self.assertIn("Control surface role", e.exception.todo)
        self.assertEqual(tab.selected, "r1/disturb")
        m.sync(a, r, "disturb")
        self.assertEqual(m.warning_row("disturb", m.why)["title"], "Unable to fly this")


class Refusals(unittest.TestCase):
    def test_a_report_from_before_its_flight_could_play(self):
        """Play on a report saved before Flow kept the aircraft it flew: not greyed; pressed, refused with why and
        what to do, the plot selected on that mode."""
        import flight_motion
        import wire
        from types import SimpleNamespace

        tab = SimpleNamespace(selected="r1", part={"bodies": []}, sims=[], layer=lambda layer, arrays=None: None)
        r = SimpleNamespace(id="r1", summary={"results": {"modes": [{"name": "phugoid"}]}}, plots={})
        a = SimpleNamespace(kind="flight_analysis", name="Flight Analysis",
                            sim=SimpleNamespace(name="Flight Simulation 001"))
        m = flight_motion.Motions(tab)
        b = m.mode_buttons(r, "flight_modes")["phugoid"]
        self.assertFalse(b.get("disabled"))
        self.assertEqual((b["label"], b["tip"]), ("Play the phugoid", "Fly the phugoid on the part in the view"))
        self.assertEqual(m.mode_buttons(r, None)["dutch roll"]["label"], "Play the Dutch roll")
        with self.assertRaises(wire.Refusal) as e:
            m.action("play_mode", {"mode": "phugoid"}, a, r)
        self.assertEqual(e.exception.title, "Unable to play the phugoid")
        self.assertIn("made before Flow could play a flight", e.exception.reason)
        self.assertEqual(e.exception.todo, "Run the Flight Analysis again to get a report that can be played.")
        self.assertEqual((tab.selected, r.plots["flight_modes"]["mode"]), ("r1/flight_modes", "phugoid"))
        m.sync(a, r, "flight_modes")
        row = m.warning_row("flight_modes", m.why)
        self.assertEqual((row["title"], row["text"]),
                         ("Unable to play the modes", ("This report was made before Flow could "
                                                   "play a flight.")))
        on = {"node": "r1/flight_modes", "action": "play_mode", "args": {"mode": "phugoid"}}
        self.assertEqual(e.exception.to_json(on)["on"], on)
        # no report showing at all: refused too, saying what to select
        with self.assertRaises(wire.Refusal) as e:
            m.action("speeds", None, None, None)
        self.assertIn("Select a Flight Analysis's report", e.exception.todo)

    def test_needs_stability_and_inertia(self):
        ref = Reference(0.2, 0.9, 0.23)
        res = FlightResults("x", "", ref, True, cruise=Trim(5.0, 12.0, 0.45, 0.03))
        with self.assertRaises(NoMotion):
            LinearFlight(res, showcase_aircraft())
        res.derivatives = Derivatives({"CL_a": 3.6})
        no_inertia = showcase_aircraft()
        no_inertia.mass = MassProperties(0.8, (0.004, 0.0, 0.004))
        with self.assertRaises(NoMotion):
            LinearFlight(res, no_inertia)
        with self.assertRaises(NoMotion):
            speed_track(res, showcase_aircraft())  # no elevons' power
        with self.assertRaises(ValueError):
            Disturbance("tornado")
        self.assertEqual(Mode("phugoid", -0.02, 1.1).name, "phugoid")


if __name__ == "__main__":
    unittest.main()
