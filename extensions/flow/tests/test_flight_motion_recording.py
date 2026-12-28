"""The showcase's flight motion as recorded for the app's tests and the
harness (``recordings/flying-wing-motion``): the
phugoid, the short period, a side gust with a second simulation flown
beside it, and the speed scrubber, as ``flight.motion`` makes them for
the showcase's flying wing with its winglets (the showcase as built) at its own weight, CG and inertia
(the Flight Analysis's recording's, from part.mass: 517 g, CG 181 mm
behind the root's leading edge), analysed on the built-in lattice at its
cruise (9.7 m/s, a lift coefficient of 0.45); the second simulation
with its CG 8 mm further back. ``motion_preview`` plays them under
``EXTENSION_REPLAY`` until Flow's own screens do.

Each recording is checked against ``flight.motion`` run afresh, so it
cannot fall behind it; ``python3 -I tests/test_flight_motion_recording.py
--write`` makes them again."""

from __future__ import annotations

import json
import math
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # run as a script (--write)

import flight_helpers  # noqa: E402,F401
from flight_helpers import showcase_aircraft  # noqa: E402
from helpers import RECORDINGS  # noqa: E402

from flight import motion  # noqa: E402
from flight.analysis import Request, analyse  # noqa: E402
from flight.lattice import Lattice  # noqa: E402
from flight.model import Air  # noqa: E402

HERE = os.path.join(RECORDINGS, "flying-wing-motion")
# the showcase's own weight and balance, as part.mass gives it in the app
# (the Flight Analysis's recording keeps it: 517 g, CG 181 mm behind the
# root's leading edge)
ANALYSIS = os.path.join(RECORDINGS, "flying-wing-analysis", "aircraft.json")
NAMES = ("phugoid", "short_period", "side_gust", "speeds")


def showcase(back: float = 0.0):
    """The showcase with its winglets at its own weight, CG and inertia
    (``back`` m further back for the comparison), and its cruise: where
    the wing carries it at a lift coefficient of 0.45, as a Flight
    simulation's."""
    from flight.model import MassProperties
    from flight.planform import reference

    import aircraft

    with open(ANALYSIS) as f:
        m = MassProperties.from_json(json.load(f)["mass"])
    ac = as_the_part_names(showcase_aircraft(winglets=True))
    ac.mass = MassProperties(m.mass, (m.cg[0] + back, 0.0, m.cg[2]), m.inertia)
    return ac, round(aircraft.cruise_speed(m.mass, reference(ac).area), 2)


def part_controls() -> list:
    """The showcase part's control surfaces as the Flight Analysis's
    recording of it has them (``aircraft.json``: named and hinged as the
    part is, in its order)."""
    with open(ANALYSIS) as f:
        return json.load(f)["controls"]


def side(hinge) -> float:
    """Which side of the aircraft a hinge is on: its y's sign."""
    return math.copysign(1.0, hinge[0][1] + hinge[1][1])


def as_the_part_names(ac):
    """``ac`` with its control surfaces named and ordered as the part's
    on the same side: the showcase names its elevons from the pilot's
    seat, its Elevon R on its -X, the aircraft's right (named the other way, the preview turned each
    elevon about the other's hinge, off the wing)."""
    from flight.model import ControlSurface

    named = []
    for c in part_controls():
        mine = [x for x in ac.controls if side(x.hinge) == side(c["hinge"])]
        assert len(mine) == 1, c["name"]
        x = mine[0]
        named.append(ControlSurface(c["name"], x.wing, x.hinge, x.span, x.mix))
    ac.controls = named
    return ac


def fresh() -> dict:
    """The four tracks, computed now."""
    with tempfile.TemporaryDirectory(prefix="cad-motion-") as tmp:
        alphas = [float(a) for a in range(0, 13, 2)]
        ac, cruise = showcase()
        res = analyse(Lattice(10, 6), ac, Request(alphas=alphas, speed=cruise), tmp)
        back, _ = showcase(0.008)
        res2 = analyse(Lattice(10, 6), back, Request(alphas=alphas, speed=cruise), tmp)
    fl = motion.LinearFlight(res, ac, Air(), "Flight Simulation 001")
    other = motion.LinearFlight(res2, back, Air(), "002 · CG 8 mm back")
    return {
        "phugoid": motion.mode_track(fl, "phugoid"),
        "short_period": motion.mode_track(fl, "short period"),
        "side_gust": motion.disturb(fl, motion.Disturbance("side_gust"), compare=other),
        "speeds": motion.speed_track(res, ac),
    }


def write() -> None:
    os.makedirs(HERE, exist_ok=True)
    for name, track in fresh().items():
        with open(os.path.join(HERE, name + ".json"), "w") as f:
            json.dump(track, f, separators=(",", ":"), allow_nan=False)
            f.write("\n")


def load(name: str) -> dict:
    with open(os.path.join(HERE, name + ".json")) as f:
        return json.load(f)


def differences(a, b, where: str = "", out=None) -> list:
    """Where two tracks differ beyond rounding (numbers within 1e-3 of
    each other, relatively, or 1e-3 absolutely)."""
    out = [] if out is None else out
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a or k not in b:
                out.append("%s.%s: only in one" % (where, k))
            else:
                differences(a[k], b[k], "%s.%s" % (where, k), out)
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append("%s: %d against %d" % (where, len(a), len(b)))
        else:
            for i, (x, y) in enumerate(zip(a, b)):
                differences(x, y, "%s[%d]" % (where, i), out)
    elif isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool):
        if not math.isclose(a, b, rel_tol=1e-3, abs_tol=1e-3):
            out.append("%s: %r against %r" % (where, a, b))
    elif a != b:
        out.append("%s: %r against %r" % (where, a, b))
    return out


class Recordings(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.now = fresh()

    def test_each_is_a_track(self):
        for name in NAMES:
            self.assertEqual(motion.validate(load(name)), [], name)

    def test_each_is_what_motion_makes_now(self):
        for name in NAMES:
            diff = differences(load(name), self.now[name])
            self.assertEqual(diff[:5], [], "%s: run --write to record it again" % name)

    def test_the_elevons_turn_the_parts_bodies_of_their_names(self):
        """Each surface's hinge is on the side the part's surface of that
        name is: the preview turns the part's bodies
        by name, so the other side's hinge floats them off the wing."""
        part = {c["name"]: side(c["hinge"]) for c in part_controls()}
        for name in NAMES:
            track = load(name)
            for run in [track] + track.get("runs", []):
                for s in run.get("surfaces", []):
                    self.assertEqual(side(s["hinge"]), part[s["name"]], "%s: %s" % (name, s["name"]))

    def test_the_part_names_its_elevons_from_the_pilots_seat(self):
        """the showcase's Elevon R is on the
        pilot's right, the aircraft's +y (the part's -X, its nose at -Y),
        as the Flight Analysis's recording of it has it."""
        part = {c["name"]: side(c["hinge"]) for c in part_controls()}
        self.assertEqual(part, {"Elevon R": 1.0, "Elevon L": -1.0})

    def test_what_they_show(self):
        self.assertEqual(load("phugoid")["kind"], "mode")
        gust = load("side_gust")
        self.assertEqual([r["name"] for r in gust["runs"]], ["Flight Simulation 001", "002 · CG 8 mm back"])
        sp = load("speeds")
        values = sp["axis"]["values"]
        self.assertTrue(values[0] < 9.8 < values[-1], "the scrubber's visual test's speed")
        # the layers the preview sends, the elevons turning their bodies
        bodies = {"Elevon L": ["Loft001"], "Elevon R": ["Loft002"]}
        for name in NAMES:
            for layer, _ in motion.to_layers(load(name), "+y", bodies=bodies):
                self.assertEqual(layer["kind"], "motion")
                self.assertEqual([s["bodies"] for s in layer["motion"]["surfaces"]], [["Loft001"], ["Loft002"]])


if __name__ == "__main__":
    if "--write" in sys.argv:
        write()
        print("written to", HERE)
    else:
        unittest.main()
