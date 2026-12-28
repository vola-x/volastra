"""The aircraft a Flight simulation flies, from the part (``aircraft.py``, .6.1): the kernel's sections of the surface showcase
(``fixtures/showcase-sections.json``: the app's FreeCAD 26.3 cutting
its Wing, Elevon L and Elevon R, recorded by crates/cad-kernel's
showcase test with CAD_RECORD_SECTIONS) made into the wing, against
showcase.rs's planform and the research's reference values; the balance
on it; what the view draws of it; ``part.sections`` over the wire."""

from __future__ import annotations

import json
import math
import os
import threading
import unittest

import helpers  # noqa: F401
import flight_helpers  # noqa: F401

import aircraft
import wire
from flight.balance import quick_balance
from flight.model import Aircraft, MassProperties
from flight.planform import reference

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE = os.path.join(HERE, "fixtures", "showcase-sections.json")
# the bodies' engine names in the recording
WING, ELEVON_L, ELEVON_R = "Cut", "Loft001", "Loft002"


def showcase_sections() -> dict:
    with open(FIXTURE) as f:
        return json.load(f)


def chord_at(y_mm: float) -> float:
    """showcase.rs: 320 at the root to 115 at the tips, 450 out."""
    return 320.0 + (115.0 - 320.0) * abs(y_mm) / 450.0


class Planform(unittest.TestCase):
    def setUp(self):
        self.result = showcase_sections()

    def test_the_showcase_wing_against_its_planform(self):
        pf = aircraft.planform(self.result, "+y", [WING], [ELEVON_L, ELEVON_R])
        self.assertEqual(pf.notes, [], "the same both sides")
        self.assertEqual(len(pf.stations), 2, "a straight tapered wing: its root and tip")
        root, tip = pf.stations
        self.assertAlmostEqual(root.chord * 1000, 320.0, delta=0.01)
        self.assertAlmostEqual(root.leading_edge[0] * 1000, -170.0, delta=0.01)
        self.assertEqual(root.leading_edge[1], 0.0)
        self.assertAlmostEqual(tip.chord * 1000, 115.0, delta=0.01)
        self.assertAlmostEqual(tip.leading_edge[1] * 1000, 450.0, delta=0.01)
        sweep = math.degrees(math.atan2(tip.leading_edge[0] - root.leading_edge[0], tip.leading_edge[1]))
        dihedral = math.degrees(math.atan2(tip.leading_edge[2] - root.leading_edge[2], tip.leading_edge[1]))
        self.assertAlmostEqual(sweep, 35.0, delta=0.01)
        self.assertAlmostEqual(dihedral, 3.0, delta=0.01)
        for s in pf.stations:
            self.assertAlmostEqual(s.twist, 0.0, delta=0.01)
 # the showcase's: 0.196 m², 0.900 m, 233.6 mm
        ref = reference(Aircraft("showcase", [pf.wing()]))
        self.assertAlmostEqual(ref.area, 0.19575, delta=2e-5)
        self.assertAlmostEqual(ref.span, 0.900, delta=1e-4)
        self.assertAlmostEqual(ref.chord * 1000, 233.6, delta=0.05)
        self.assertAlmostEqual(ref.mac_leading_edge[0] * 1000, -37.2, delta=0.1)
        self.assertAlmostEqual(ref.mac_leading_edge[1] * 1000, 189.7, delta=0.1)

    def test_every_station_is_the_whole_section(self):
        """Where the elevons are, the wing's cut and the elevon's behind
        the hinge gap read as the whole section."""
        pf = aircraft.planform(self.result, "+y", [WING], [ELEVON_L, ELEVON_R], every=True)
        self.assertEqual(pf.cut, 31)
        ys = [s.leading_edge[1] * 1000 for s in pf.stations]
        self.assertEqual(ys, sorted(ys))
        self.assertEqual(len(ys), 16, "the root to the tip of the right half")
        on_elevon = 0
        for s in pf.stations:
            y = s.leading_edge[1] * 1000
            on_elevon += 110 < y < 410
            self.assertAlmostEqual(s.chord * 1000, chord_at(y), delta=0.05, msg=y)
            self.assertAlmostEqual(s.leading_edge[0] * 1000, -170.0 + y * math.tan(math.radians(35)), delta=0.05)
            self.assertAlmostEqual(s.twist, 0.0, delta=0.02, msg=y)
        self.assertGreater(on_elevon, 5)
        # without its elevons the wing stops at the hinge there
        bare = aircraft.planform(self.result, "+y", [WING], [], every=True)
        mid = [s for s in bare.stations if 110 < s.leading_edge[1] * 1000 < 410]
        for s in mid:
            self.assertAlmostEqual(s.chord * 1000, 0.72 * chord_at(s.leading_edge[1] * 1000), delta=0.5)

    def test_a_root_inside_a_pod_is_carried_on_to_the_middle(self):
        """A real flying wing: a wing whose middle, inside
        its pod, is cut down to a thin strip gives no section there. Its
        leading and trailing edges run on straight to the middle, so the
        planform, the mean chord and the datum the CG is measured from are
        the whole wing's, not its first readable station moved inboard."""
        strip = json.loads(json.dumps(self.result))
        for cut in strip["stations"]:
            if abs(cut["at"]) >= 40.0:
                continue
            for o in cut["outlines"]:
                if o["body"] != WING:
                    continue
                # a thin strip along the bottom of the section: unreadable
                xs = [p[0] for p in o["points"]]
                ys = [p[1] for p in o["points"]]
                z0 = min(p[2] for p in o["points"])
                x = sum(xs) / len(xs)
                o["points"] = [[x, min(ys), z0], [x, max(ys), z0], [x, max(ys), z0 + 1.7], [x, min(ys), z0 + 1.7]]
        pf = aircraft.planform(strip, "+y", [WING], [ELEVON_L, ELEVON_R])
        root = pf.stations[0]
        self.assertEqual(root.leading_edge[1], 0.0)
        self.assertAlmostEqual(root.leading_edge[0] * 1000, -170.0, delta=0.05)
        self.assertAlmostEqual(root.chord * 1000, 320.0, delta=0.05)
        self.assertEqual(len(pf.stations), 2, "the first readable station lies on the straight wing")
        ref = reference(Aircraft("showcase", [pf.wing()]))
        self.assertAlmostEqual(ref.area, 0.19575, delta=2e-5)
        self.assertAlmostEqual(ref.chord * 1000, 233.6, delta=0.05)
        self.assertAlmostEqual(ref.mac_leading_edge[0] * 1000, -37.2, delta=0.1)
        self.assertTrue(any("inside another body" in n for n in pf.notes), pf.notes)
        # read whole, nothing is carried on and nothing is said
        self.assertFalse(any("inside another body" in n
                             for n in aircraft.planform(self.result, "+y", [WING], [ELEVON_L, ELEVON_R]).notes))

    def test_a_pod_root_behind_a_kinks_pair_is_carried_on_from_stations_apart(self):
        """the first readable cuts beside a pod are a kink's
        pair 0.9 mm apart, the inner one in the joint (twisted 2 degrees,
        its chord 2% short). The root is carried on from the outer one and
        the next station apart from it, so it has the wing's twist and
        chord, not the pair's difference a fiftyfold."""
        def moved(cut, s, twist=0.0, scale=1.0):
            """The 45 mm cut where the planform puts it at ``s`` mm out on
            the right (the part's -X), turned ``twist`` degrees about its
            leading edge and its chord times ``scale``."""
            t35, t3 = math.tan(math.radians(35.0)), math.tan(math.radians(3.0))
            k = chord_at(s) / chord_at(45.0) * scale
            a = math.radians(twist)
            out = []
            for _, y, z in cut["outlines"][0]["points"]:
                dy, dz = (y - (-170.0 + 45.0 * t35)) * k, (z - 45.0 * t3) * k
                out.append([-s, -170.0 + s * t35 + dy * math.cos(a) - dz * math.sin(a),
                            s * t3 + dy * math.sin(a) + dz * math.cos(a)])
            return {"at": -s, "outlines": [dict(cut["outlines"][0], points=out)]}

        cut = json.loads(json.dumps(self.result))
        at45 = next(c for c in cut["stations"] if abs(c["at"] - 45.0) < 1e-6)
        stations = []
        for c in cut["stations"]:
            if abs(c["at"]) < 40.0:
                continue  # inside the pod: nothing to read
            if abs(c["at"] + 45.0) < 1e-6:
                stations += [moved(at45, 44.55, twist=2.0, scale=0.98), moved(at45, 45.45)]
                continue
            stations.append(c)
        cut["stations"] = stations
        pf = aircraft.planform(cut, "+y", [WING], [ELEVON_L, ELEVON_R])
        root = pf.stations[0]
        self.assertEqual(root.leading_edge[1], 0.0)
        self.assertAlmostEqual(root.leading_edge[0] * 1000, -170.0, delta=0.05)
        self.assertAlmostEqual(root.chord * 1000, 320.0, delta=0.05)
        self.assertAlmostEqual(root.twist, 0.0, delta=0.01)
        self.assertTrue(any("inside another body" in n for n in pf.notes), pf.notes)

    def test_a_wing_cut_past_its_detail_says_so(self):
        """a wing whose holes, slots and ribs the app passed
        over in cutting it (``simplified``) says so in the report's notes,
        in plain words; one cut at every corner says nothing."""
        whole = aircraft.planform(self.result, "+y", [WING], [ELEVON_L, ELEVON_R])
        self.assertNotIn(aircraft.SIMPLIFIED, whole.notes)
        passed = aircraft.planform(dict(self.result, simplified=True), "+y", [WING], [ELEVON_L, ELEVON_R])
        self.assertIn(aircraft.SIMPLIFIED, passed.notes)
        self.assertEqual(len(passed.stations), len(whole.stations), "the same wing")
        self.assertIn("holes", aircraft.SIMPLIFIED)

    def test_no_wing_says_so(self):
        with self.assertRaises(ValueError):
            aircraft.planform(self.result, "+y", ["nothing"], [])
        with self.assertRaises(ValueError):
            aircraft.planform({"span": [0, 0, 1], "extent": [0, 1], "stations": []}, "+y", [WING])


class Balance(unittest.TestCase):
    """The showcase at 800 g with its CG 174 mm behind the root's leading
    edge (the figures are from hand-built stations)."""

    @classmethod
    def setUpClass(cls):
        pf = aircraft.planform(showcase_sections(), "+y", [WING], [ELEVON_L, ELEVON_R])
        cls.pf = pf
        mass = MassProperties(0.8, (0.004, 0.0, 0.004))
        cls.balance = quick_balance(Aircraft("showcase", [pf.wing()], mass=mass), "+y")

    def test_the_neutral_point_against_the_research(self):
        s = aircraft.summary(self.balance, "allround")
        self.assertAlmostEqual(s["neutral_point"], 198.0, delta=1.0)
        self.assertAlmostEqual(self.balance.to_json()["neutral_point"]["mac_percent"], 27.9, delta=0.3)
        self.assertAlmostEqual(s["cg"], 174.0, delta=1e-6)
        self.assertAlmostEqual(s["margin"], 0.103, delta=0.003)
        self.assertEqual(s["band"], "good")
        self.assertAlmostEqual(s["range"][0], 163.0, delta=1.0)
        self.assertAlmostEqual(s["range"][1], 186.0, delta=1.0)
        self.assertAlmostEqual(s["target"], s["neutral_point"] - 0.10 * 233.6, delta=0.1)
        self.assertEqual(aircraft.summary(self.balance, "lively")["target_label"], "Lively")

    def test_cruise_speed(self):
        # the research's: CL 0.45 at 12 m/s at 800 g; the design's 12.1 at 812 g
        self.assertAlmostEqual(aircraft.cruise_speed(0.8, 0.19575), 12.0, delta=0.1)
        self.assertAlmostEqual(aircraft.cruise_speed(0.812, 0.19575), 12.15, delta=0.01)

    def test_what_the_view_draws(self):
        layers, lines = aircraft.view_layers(self.balance, "allround", self.pf, "+y")
        by_id = {l["id"]: l for l in layers}
        marks = {m["id"]: m for m in by_id["balance"]["marks"]}
        # on the root (the part's x = 0), the CG at its height; the part's
        # y is the aircraft's x (the nose to -Y)
        self.assertEqual([round(v, 6) for v in marks["cg"]["at"]], [0.0, 4.0, 4.0])
        self.assertEqual(marks["cg"]["label"], "CG 174 mm")
        self.assertEqual(marks["cg"]["handle"], "cg")
        self.assertEqual(marks["neutral"]["label"], "Neutral point 198 mm")
        self.assertAlmostEqual(marks["neutral"]["at"][1], -170.0 + 198.0, delta=1.0)
        handle = by_id["balance"]["handles"][0]
        self.assertEqual(handle["along"], [0.0, 1.0, 0.0], "along the root")
        self.assertEqual(by_id["balance"]["input"], "cg_handle")
        # the CG range on the root and on the mean chord, 163 to 186 mm
        box = lines["cg_band"][0]
        self.assertEqual(len(box), 5, "closed round the root")
        self.assertAlmostEqual(box[0][1] + 170.0, 163.0, delta=1.0)
        self.assertAlmostEqual(box[1][1] + 170.0, 186.0, delta=1.0)
        self.assertAlmostEqual(abs(box[0][0]), 0.08 * 233.6, delta=0.1, msg="either side of the root")
        mac_range = lines["cg_range"][0]
        self.assertAlmostEqual(mac_range[0][0], -189.7, delta=0.1, msg="on the right wing: the part's -X")
        chord = lines["mean_chord"][0]
        self.assertAlmostEqual(chord[1][1] - chord[0][1], 233.6, delta=0.05)
        self.assertEqual(by_id["cg_range"]["tone"], "good")
        no_handle, _ = aircraft.view_layers(self.balance, "allround", self.pf, "+y", handle=False)
        self.assertEqual(no_handle[-1]["handles"], [])


class Hinges(unittest.TestCase):
    """a hinge picked along a control surface's front edge
    is its hinge though the surface's ends are bevelled (a cut through
    one holds only its back) and a pin's hole is cut with it; one picked
    along the other side's surface still is not."""

    class Pf:
        root_offset = 0.0

    @staticmethod
    def front(y):
        """The made-up elevon's front edge (aircraft axes, m): swept back,
        60 mm chord, from 150 to 350 mm out."""
        return 0.2 + 0.45 * (y - 0.15)

    def sections(self):
        def outline(x0, x1, y, z0, z1):
            xm = 0.5 * (x0 + x1)
            ring = [(x0, y, 0.5 * (z0 + z1)), (xm, y, z1), (x1, y, 0.5 * (z0 + z1)), (xm, y, z0)]
            return {"body": "E", "closed": True, "points": [aircraft.aircraft_to_part(p, "+y") for p in ring]}

        stations = []
        for i in range(41):
            y = 0.15 + 0.005 * i
            x1 = self.front(y) + 0.06
            # the ends bevelled, the inner over 30 mm, the outer over 45:
            # a cut there holds only what is behind the bevel
            x0 = max(self.front(y), x1 - 0.06 * (y - 0.145) / 0.03, x1 - 0.06 * (0.355 - y) / 0.045)
            outlines = [outline(x0, x1, y, -0.002, 0.006)]
            if 0.2 <= y <= 0.3:
                outlines.append(outline(x1 - 0.022, x1 - 0.02, y, 0.001, 0.003))  # a pin's hole
            stations.append({"at": y * 1000.0, "outlines": outlines})
        return {"stations": stations}

    def hinge(self, y0, y1, ahead=0.0, side=1.0):
        a = (self.front(y0) - ahead, side * y0, 0.002)
        b = (self.front(y1) - ahead, side * y1, 0.002)
        return {"from": list(aircraft.aircraft_to_part(a, "+y")), "to": list(aircraft.aircraft_to_part(b, "+y"))}

    def surfaces(self, hinge):
        return aircraft.control_surfaces(self.sections(), "+y", ["E"], self.Pf(), {"E": "Elevon"}, {"E": hinge})

    def test_a_hinge_along_the_front_edge_is_its_hinge_past_bevelled_ends(self):
        # an axis drawn short in the middle, and one ahead by a hinge gap
        for hinge in (self.hinge(0.24, 0.26), self.hinge(0.2, 0.3, ahead=0.003)):
            (cs,) = self.surfaces(hinge)
            self.assertEqual(cs.name, "Elevon")
        a, b = aircraft.hinge_in_aircraft(self.hinge(0.24, 0.26), "+y", 0.0)
        tip = self.front(0.15) + 0.06
        self.assertGreater(aircraft.hinge_off(a, b, [(0.15, tip - 0.01, tip, -0.002, 0.006)])[0], 0.04,
                           "the cut through the bevel's tip, alone, is most of a chord behind the hinge")

    def test_a_hinge_off_the_surface_along_its_span_is_refused(self):
        for hinge in (self.hinge(0.2, 0.3, side=-1.0), self.hinge(0.2, 0.3, ahead=0.05)):
            with self.assertRaises(ValueError) as e:
                self.surfaces(hinge)
            self.assertRegex(str(e.exception), r"^The hinge of Elevon is \d+ mm away from it\. Select the edge or axis ")


class Openings(unittest.TestCase):
    """a wing whose cuts cross a servo bay in its top skin
    is read across it, as the skin, and the report says where."""

    def sections(self, bays=True):
        from flight.sections import naca4

        foil = naca4("2412", 81)
        stations = []
        for i in range(-10, 11):
            y = 0.05 * i
            bay = [("upper", 0.5, 0.6, 0.1)] if bays and 0.15 <= abs(y) <= 0.2 else []
            ring = [(-0.1 + 0.2 * u, y, 0.2 * v) for u, v in flight_helpers.pocketed(foil, bay)]
            stations.append({"at": y * 1000.0, "outlines": [
                {"body": "W", "closed": True, "points": [aircraft.aircraft_to_part(p, "+y") for p in ring]}]})
        return {"span": aircraft.span_direction("+y"), "extent": [-500.0, 500.0], "stations": stations}

    def test_a_bay_in_the_top_skin_is_read_as_the_skin_and_said(self):
        from flight.sections import camber_line

        whole = aircraft.planform(self.sections(bays=False), "+y", ["W"], every=True)
        bays = aircraft.planform(self.sections(), "+y", ["W"], every=True)
        self.assertEqual(whole.notes, [])
        self.assertEqual(bays.notes, ["The wing has openings in its top skin, such as a servo bay or a hatch, 150 to 200 mm "
                                      "from the middle. The analysis treats them as closed."])
        self.assertEqual(len(bays.stations), len(whole.stations))
        for a, b in zip(whole.stations, bays.stations):
            self.assertAlmostEqual(a.twist, b.twist, delta=0.01)
            for x in (0.1, 0.3, 0.5, 0.7, 0.9):
                self.assertAlmostEqual(camber_line(b.airfoil, x), camber_line(a.airfoil, x), delta=0.002)
        self.assertEqual(aircraft.bridged_note([(0.3, "lower"), (0.9, "upper")]),
                         "The wing has openings in its skin, such as a servo bay or a hatch, 300 mm and 900 mm "
                         "from the middle. The analysis treats them as closed.")
        self.assertIsNone(aircraft.bridged_note([]))
        self.assertEqual(aircraft.bridged_note([(0.42, "upper")], "bump"),
                         "The wing has details that stand out of its top skin, such as a control horn or a hinge, "
                         "420 mm from the middle. The analysis ignores them.")


class SectionErrors(unittest.TestCase):
    """the app's refusals to cut the wing, as the balance
    and the Flight Analysis show them: plain words that say what to do."""

    def test_the_ids_are_the_apps(self):
        locales = os.path.join(HERE, "..", "..", "..", "crates", "cad-words", "locales", "en-GB")
        every = ""
        for folder, _, names in os.walk(locales):
            for name in names:
                with open(os.path.join(folder, name), encoding="utf-8") as f:
                    every += f.read()
        for refused in (*aircraft.CLOSED, aircraft.NOT_IN_PART):
            self.assertIn("\n%s = " % refused, every)

    def test_each_says_what_to_do(self):
        cases = {
            wire.NO_ANSWER: "Run it again",
            "ui-extension-sections-the-part-is-closed": "Open the part and run the analysis again",
            "ui-extension-sections-the-tab-is-closed": "Open the part and run the analysis again",
            "ui-extension-sections-no-such-tab": "Open the part and run the analysis again",
            "engine-sections-none-of-those-bodies-is-in": "Give the wing's bodies their roles again",
            None: "build without errors, then run it again",
        }
        for refused, todo in cases.items():
            # by its id: whatever the words are, and in whatever language
            said = aircraft.section_error(wire.RpcError("part.sections: any words" if refused else "any words",
                                                        id=refused))
            self.assertIn(todo, said, refused)
            self.assertNotIn("part.sections", said, "no method names")
        self.assertIn("(OCCT: BRep_API: command not done)",
                      aircraft.section_error(wire.RpcError("OCCT: BRep_API: command not done.")))
        self.assertIn("build without errors", aircraft.section_error(wire.RpcError("the wire is not closed")),
                      "the engine's words are not the host's")


class Fetch(unittest.TestCase):
    def test_part_sections_over_the_wire(self):
        to_ext_r, to_ext_w = os.pipe()
        to_host_r, to_host_w = os.pipe()
        ext = wire.Peer(to_ext_r, to_host_w)
        host = wire.Peer(to_host_r, to_ext_w)
        asked = []

        def answer(method, params):
            asked.append((method, params))
            return showcase_sections()

        ext.start_reader()
        host.start_reader()
        serving = threading.Thread(target=host.serve, args=(answer,), daemon=True)
        serving.start()
        try:
            got = aircraft.fetch_sections(ext, 3, [WING, ELEVON_L], "+y")
            self.assertEqual(asked, [("part.sections", {"session": 3, "bodies": [WING, ELEVON_L],
                                                        "span": [-1.0, 0.0, 0.0], "stations": None})])
            self.assertEqual(len(got["stations"]), 31)
        finally:
            for fd in (to_ext_w, to_host_w):
                os.close(fd)
            serving.join(timeout=5)
            for fd in (to_ext_r, to_host_r):
                os.close(fd)


if __name__ == "__main__":
    unittest.main()
