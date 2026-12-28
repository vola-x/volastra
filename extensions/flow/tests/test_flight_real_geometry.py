"""Real, imported aircraft in the flight engines, on synthetic parts cut as the app's kernel cuts them
(``part.sections``' answer: outlines in the part's frame, mm): plate fins
through a wing with flanges and slots, a winglet's curl, a raked tip, a
fin standing on the wing, kink pairs; what flow5 gets for XFoil, why it
drops an angle, its time limit; an aircraft with no control surfaces."""

from __future__ import annotations

import copy
import json
import math
import os
import tempfile
import time
import unittest

import flight_helpers
from flight_helpers import showcase_aircraft
from test_flight_flow5 import fake_binary
from test_flight_sections import knife_edged

import aircraft
from flight.analysis import Request, analyse
from flight.avl import stability_commands, trim_commands
from flight.engine import PolarCase, StabilityCase
from flight.flow5 import (
    TIP_RE,
    plate_fins,
    write_case,
    Flow5,
    _Foils,
    clip_tips,
    clipped_tips,
    flat_plate_drag,
    min_chord,
    slowest,
    plane_xml,
    strip_count,
    why_skipped,
    xfoil_copy,
)
from flight.lattice import Lattice
from flight.model import Air, Aircraft, Airfoil, MassProperties, Station, Wing
from flight.planform import (
    aircraft_to_part,
    configure,
    fin_stations,
    fins_from_sections,
    fin_up,
    join_fins,
    rake_tip,
    reference,
)
from flight.sections import (
    MIN_GAP_CHORD,
    airfoil_from_outline,
    camber_line,
    is_plate,
    naca4,
    nose_angle,
    section_points,
    thickness,
)

DIRECTION = "+y"  # the air along the part's +Y: aircraft x = part y, y = -part x


def part(points):
    """Aircraft-axes points (m) as the part's (mm), as the kernel answers."""
    return [list(aircraft_to_part(p, DIRECTION)) for p in points]


def plate(x0, chord, y, z, t):
    """A plate fin's cut at height ``z``: its four corners (aircraft axes)."""
    return [(x0, y - t / 2, z), (x0 + chord, y - t / 2, z), (x0 + chord, y + t / 2, z), (x0, y + t / 2, z)]


def box(x0, x1, y0, y1, z):
    return [(x0, y0, z), (x1, y0, z), (x1, y1, z), (x0, y1, z)]


def clip_front(outline, x_cut):
    """A closed outline (x, z) with everything ahead of ``x_cut`` cut off
    by a straight face (a raked tip's end face cut along the flight)."""
    out = []
    n = len(outline)
    for i in range(n):
        a, b = outline[i], outline[(i + 1) % n]
        ina, inb = a[0] >= x_cut, b[0] >= x_cut
        if ina:
            out.append(a)
        if ina != inb:
            t = (x_cut - a[0]) / (b[0] - a[0])
            out.append((x_cut, a[1] + t * (b[1] - a[1])))
    return out


class PlateFins(unittest.TestCase):
    """Printed plate fins through a wing: a plate
    above and one below each side, 2 mm thick, clamping the wing with
    flanges that have slots through them; the kernel's cuts every 3.5 mm
    up the aircraft, a kink's pair of cuts 0.07 mm apart at each plate's
    corners. Each plate's cut is its four corners."""

    T = 0.002
    Y = 0.3

    def answer(self):
        cuts = []
        heights = [-0.06 + 0.0035 * k for k in range(25)] + [-0.0585, -0.05843, -0.028, -0.02793, 0.022, 0.02207]
        for z in sorted(heights):
            outlines = []
            for side in (1.0, -1.0):
                y = side * self.Y
                below, above = "Below %s" % ("R" if side > 0 else "L"), "Above %s" % ("R" if side > 0 else "L")
                if z <= -0.022:  # the plate below the wing
                    # its chord grows to 120 mm 28 mm under the wing, then stays
                    c = 0.07 + (0.12 - 0.07) * min(1.0, (z + 0.06) / 0.032)
                    outlines.append((below, plate(0.15 - 0.9 * (z + 0.06), c, y, z, self.T)))
                elif z < -0.012:  # the flanges, with two slots each
                    body = below if z < -0.017 else above
                    outlines.append((body, box(0.11, 0.26, y - 0.012, y + 0.012, z)))
                    for x0 in (0.15, 0.18):
                        for dy in (-0.006, 0.006):
                            outlines.append((body, box(x0, x0 + 0.0015, y + dy - 0.0025, y + dy + 0.0025, z)))
                elif z <= 0.025:  # the plate above
                    c = 0.13 + (0.08 - 0.13) * (z + 0.012) / 0.037
                    outlines.append((above, plate(0.12 + 0.9 * (z + 0.012), c, y, z, self.T)))
            cuts.append({"at": z * 1000.0, "outlines": [{"body": b, "closed": True, "points": part(pts)}
                                                        for b, pts in outlines]})
        return {"span": fin_up(DIRECTION), "extent": [-60.0, 25.0], "kinks": [], "stations": cuts}

    def test_two_plates_each_side(self):
        fins = fins_from_sections(self.answer(), DIRECTION, "Fins")
        self.assertEqual([f.name for f in fins], ["Fins below", "Fins above"])
        for f in fins:
            self.assertTrue(f.symmetric)
            self.assertEqual(f.kind, "fin")
            f.check()
            for st in f.stations:
                self.assertEqual(st.dihedral, 90.0)
                self.assertAlmostEqual(st.leading_edge[1], self.Y, delta=1e-6)
                self.assertAlmostEqual(st.twist, 0.0, delta=0.01)
                self.assertAlmostEqual(thickness(st.airfoil), self.T / st.chord, delta=2e-4)
                self.assertTrue(is_plate(st.airfoil))
            # a kink's pair of cuts is one station
            for a, b in zip(f.stations, f.stations[1:]):
                self.assertGreater(b.leading_edge[2] - a.leading_edge[2], MIN_GAP_CHORD * a.chord)
        below, above = fins
        # the flanges and their slots are left out: each plate ends at its
        # own last cut either side of them
        self.assertAlmostEqual(below.stations[0].leading_edge[2], -0.06, delta=1e-6)
        self.assertAlmostEqual(below.stations[-1].leading_edge[2], -0.025, delta=1e-6)
        self.assertGreater(above.stations[0].leading_edge[2], -0.012)
        self.assertAlmostEqual(above.stations[-1].leading_edge[2], 0.024, delta=1e-4)
        # the lower plate's corner (its chord grows, then stays) is kept
        self.assertTrue(any(abs(st.chord - 0.12) < 1e-3 for st in below.stations))

    def test_the_wing_gets_a_station_under_them(self):
        wing = Wing("Wing", [Station((0.0, 0.0, -0.02), 0.3, 0.0, naca4("2407")),
                             Station((0.4, 0.7, -0.02), 0.1, 0.0, naca4("2407"))])
        ac = Aircraft("A", [wing] + fins_from_sections(self.answer(), DIRECTION, "Fins"),
                      mass=MassProperties(1.2, (0.02, 0.0, -0.015)))
        self.assertEqual([round(y, 6) for y in fin_stations(ac, wing)], [self.Y])
        ys = [round(s.leading_edge[1], 6) for s in configure(ac)[0].right]
        self.assertIn(self.Y, ys)
        # the built-in lattice is steady with them, its fins' lift small
        ac.reference = reference(ac)
        r = Lattice().run(ac, Air(), [PolarCase("p", [0.0, 4.0], 15.0, viscous=False)], "")["p"]
        self.assertEqual(r.error, "")
        self.assertAlmostEqual(r.points[1].CY, 0.0, places=6)
        for sl in r.span_loads[4.0]:
            if sl.wing.startswith("Fins"):
                self.assertLess(max(abs(c) for c in sl.cl), 0.1)

    def test_a_winglet_on_the_tip_gets_no_station(self):
        ac = showcase_aircraft(winglets=True)
        self.assertEqual(fin_stations(ac, ac.wings[0]), [])


class Curl(unittest.TestCase):
    """A winglet curving up from the wing's tip: its
    level cuts through the curl slice along the surface, where it leans
    more than 45 degrees from upright; the kernel's cuts where the curl
    meets the tip lie 0.1 mm apart."""

    def answer(self):
        foil = naca4("0009")
        cuts = []
        heights = [0.0236, 0.02371, 0.02382, 0.02393] + [0.025 + 0.0054 * k for k in range(20)]
        for z in heights:
            h = z - 0.0236
            # the surface: out from the tip (y 0.45) along a quarter
            # circle of 40 mm radius, level at the tip and upright at its
            # top, then straight up
            if h < 0.04:
                y = 0.45 + math.sqrt(max(0.0, 0.04 ** 2 - (0.04 - h) ** 2))
            else:
                y = 0.49
            st = Station((0.145 + 0.6 * h, y, z), 0.115 - 0.6 * h, 0.0, foil, 90.0)
            outlines = []
            for s, body in ((st, "Winglet R"), (st.mirrored(), "Winglet L")):
                outlines.append({"body": body, "closed": True, "points": part(section_points(s))})
            cuts.append({"at": z * 1000.0, "outlines": outlines})
        return {"span": fin_up(DIRECTION), "extent": [23.0, 130.0], "kinks": [], "stations": cuts}

    def test_the_fin_starts_above_the_curl(self):
        fins = fins_from_sections(self.answer(), DIRECTION, "Winglets")
        self.assertEqual(len(fins), 1)
        fin = fins[0]
        first = fin.stations[0]
        # where the curl leans 45 degrees: 11.7 mm up its 40 mm radius
        h = first.leading_edge[2] - 0.0236
        self.assertGreater(h, 0.0117)
        self.assertLess(h, 0.025)
        ac = showcase_aircraft()
        ac.wings.append(fin)
        self.assertEqual(join_fins(ac), ["Winglets"])
        tip = ac.wings[0].stations[-1]
        self.assertGreater(math.dist(fin.stations[0].leading_edge, tip.leading_edge), MIN_GAP_CHORD * tip.chord)
        ac.check()

    def test_a_first_station_on_the_tip_goes(self):
        ac = showcase_aircraft()
        tip = ac.wings[0].stations[-1]
        x, y, z = tip.leading_edge
        on = Station((x, y + 0.0001, z + 0.0001), tip.chord, 0.0, tip.airfoil, 90.0)
        up = Station((x + 0.02, y + 0.03, z + 0.05), 0.08, 0.0, tip.airfoil, 90.0)
        ac.wings.append(Wing("Winglets", [on, up], True, "fin"))
        join_fins(ac)
        self.assertEqual(ac.wings[1].stations, [up])

    def test_the_lattice_on_a_narrow_interval(self):
        """Three strips on a 0.2 mm interval of a fin blew its lift up to
        1e8; strips are a tenth of the chord wide at least."""
        ac = showcase_aircraft(winglets=True)
        fin = ac.wings[1]
        a = fin.stations[0]
        b = Station((a.leading_edge[0], a.leading_edge[1], a.leading_edge[2] + 0.0002), a.chord, 0.0, a.airfoil, 90.0)
        narrow = copy.deepcopy(ac)
        narrow.wings[1].stations = [a, b] + fin.stations[1:]
        case = [PolarCase("p", [0.0, 4.0], 12.0, viscous=False)]
        got = []
        for x in (ac, narrow):
            x.reference = reference(x)
            got.append(Lattice().run(x, Air(), case, "")["p"].points[1].CL)
        self.assertAlmostEqual(got[1], got[0], delta=0.02 * got[0])


class RakedTip(unittest.TestCase):
    """A wing whose tip's end face is raked: from
    550 mm out its leading edge runs back to the trailing edge's tip at
    600 mm, and its cuts there are the section truncated by that face;
    the last, 0.4 mm inside the end, is a sliver of four points."""

    END, RAKE = 0.6, 0.55

    def le(self, y):
        return 0.5 * y

    def chord(self, y):
        return 0.26 - 0.18 * y / self.END

    def answer(self):
        foil = airfoil_from_outline(knife_edged())[3]
        x_corner = self.le(self.END) + self.chord(self.END)
        ys = sorted(set([0.0] + [self.END * k / 20 for k in range(1, 20)] + [self.RAKE - 0.0004, self.RAKE + 0.0004,
                                                                              self.END - 0.0004]))
        cuts = []
        for y in ys:
            for side, body in ((1.0, "Right"), (-1.0, "Left")):
                # each half in a cut of its own, at its own place
                outlines = []
                st = Station((self.le(y), side * y, 0.0), self.chord(y), 0.0, foil)
                pts = [(p[0], p[2]) for p in section_points(st)][:-1]
                if y > self.RAKE:
                    front = self.le(self.RAKE) + (x_corner - self.le(self.RAKE)) * (y - self.RAKE) / (self.END - self.RAKE)
                    pts = clip_front(pts, front)
                    if y > self.END - 0.001:
                        # the last: four points round what is left
                        xs = [p[0] for p in pts]
                        top = max(p[1] for p in pts)
                        pts = [(min(xs), 0.0), (max(xs), 0.0), (max(xs), 0.0001), (min(xs), top)]
                outlines.append({"body": body, "closed": True,
                                 "points": part([(x, side * y, z) for x, z in pts])})
                cuts.append({"at": -side * y * 1000.0, "outlines": outlines})
        return {"span": aircraft.span_direction(DIRECTION), "extent": [-self.END * 1000, self.END * 1000],
                "kinks": [], "stations": cuts}

    def area(self):
        """The true planform's half area: the straight part and the raked
        triangle."""
        straight = 0.5 * (self.chord(0) + self.chord(self.RAKE)) * self.RAKE
        return straight + 0.5 * self.chord(self.RAKE) * (self.END - self.RAKE)

    def test_the_span_reaches_the_tip(self):
        pf = aircraft.planform(self.answer(), DIRECTION, ["Right", "Left"])
        self.assertEqual(pf.notes, [])
        tip = pf.stations[-1]
        self.assertAlmostEqual(tip.leading_edge[1], self.END, places=6)
        ac = Aircraft("A", [pf.wing()])
        ref = reference(ac)
        self.assertAlmostEqual(ref.span, 2 * self.END, places=6)
        self.assertAlmostEqual(ref.area, 2 * self.area(), delta=0.005 * ref.area)
        for st in pf.stations:
            # no twisted nose from a corner of the face
            self.assertAlmostEqual(st.twist, 0.0, delta=0.05)
            self.assertLess(nose_angle(st.airfoil), 90.0)  # every section the whole one
        # the raked edge: the leading edge runs to the trailing edge's tip,
        # where the chord is the least kept (``aircraft.TIP_CHORD``)
        self.assertAlmostEqual(tip.chord, aircraft.TIP_CHORD * 0.26, delta=1e-4)
        self.assertAlmostEqual(tip.leading_edge[0], self.le(self.END) + self.chord(self.END), delta=1e-3)

    def test_rake_tip_on_its_own(self):
        foil = naca4("2412")
        whole = [Station((0.0, 0.0, 0.0), 0.3, 1.0, foil), Station((0.3, 0.5, 0.0), 0.2, 1.0, foil)]
        cut = Station((0.33, 0.55, 0.01), 0.16, 3.0, naca4("0012"))
        st, raked = rake_tip(whole + [cut], [0.0, 0.0, 0.08], [[(0.45, 0.59, 0.0), (0.46, 0.59, 0.0),
                                                                 (0.46, 0.59, 0.001)]])
        self.assertEqual(raked, 2)
        self.assertEqual(len(st), 4)
        for s in st[2:]:
            self.assertEqual(s.twist, 1.0)
            self.assertIs(s.airfoil, foil)
        self.assertAlmostEqual(st[2].trailing_edge[0], cut.trailing_edge[0], places=3)
        self.assertAlmostEqual(st[2].trailing_edge[2], cut.trailing_edge[2], places=9)
        self.assertAlmostEqual(st[3].leading_edge[1], 0.59, places=9)
        self.assertAlmostEqual(st[3].chord, 0.01, places=9)
        # nothing raked on a whole wing
        self.assertEqual(rake_tip(whole, [0.0, 0.0])[1], 0)


def sheet_wing(fins: bool = True) -> Aircraft:
    """A sheet wing (a curved top meeting a flat bottom at a knife-edged
    nose), 1.2 m, tapered to a 2 mm raked tip, with
    printed plate fins above and below at half its half span."""
    foil = airfoil_from_outline(knife_edged())[3]
    wing = Wing("Wing", [Station((0.0, 0.0, 0.0), 0.26, 0.0, foil), Station((0.4, 0.55, 0.0), 0.07, 0.0, foil),
                         Station((0.48, 0.6, 0.0), 0.002, 0.0, foil)])
    wings = [wing]
    if fins:
        p = airfoil_from_outline([(0, -0.001), (0.12, -0.001), (0.12, 0.001), (0, 0.001)], plates=True)[3]
        wings.append(Wing("Fins above", [Station((0.25, 0.3, 0.005), 0.12, 0.0, p, 90.0),
                                         Station((0.28, 0.3, 0.035), 0.07, 0.0, p, 90.0)], True, "fin"))
        wings.append(Wing("Fins below", [Station((0.28, 0.3, -0.04), 0.07, 0.0, p, 90.0),
                                         Station((0.25, 0.3, -0.005), 0.12, 0.0, p, 90.0)], True, "fin"))
    ac = Aircraft("Sheet", wings, mass=MassProperties(1.2, (0.2, 0.0, 0.0), (0.05, 0.03, 0.08, 0.0)))
    ac.reference = reference(ac)
    return ac


class XFoil(unittest.TestCase):
    """What flow5 gets for XFoil: a working copy
    whose sections XFoil settles on, the same planform; and never a change
    to a section it already handles."""

    def test_the_showcase_is_given_as_it_is(self):
        for winglets in (False, True):
            ac = showcase_aircraft(winglets=winglets)
            got, notes = xfoil_copy(ac)
            self.assertEqual(notes, [])
            for a, b in zip(ac.wings, got.wings):
                for s, t in zip(a.stations, b.stations):
                    self.assertEqual(s.airfoil.points, t.airfoil.points)
            # and its strips stay as they were
            ac.reference = reference(ac)
            least = min_chord(ac, ac.reference, Air())
            with tempfile.TemporaryDirectory() as tmp:
                wings = configure(ac, {})
                self.assertEqual(plane_xml("p", wings, _Foils(tmp)), plane_xml("p", wings, _Foils(tmp),
                                                                               min_chord=least))

    def test_a_sheet_wing_with_plate_fins(self):
        ac = sheet_wing()
        got, notes = xfoil_copy(ac)
        self.assertEqual(len(notes), 2, notes)
        self.assertIn("nose", notes[0])
        self.assertIn("flat plates", notes[1])
        self.assertEqual(plate_fins(ac), ["Fins above", "Fins below"])
        for a, b in zip(ac.wings, got.wings):
            for s, t in zip(a.stations, b.stations):
                self.assertEqual((s.leading_edge, s.chord, s.twist), (t.leading_edge, t.chord, t.twist))
                if a.kind == "fin":
                    self.assertEqual(t.airfoil.points, s.airfoil.points)  # the plates as they are
                else:
                    self.assertGreater(nose_angle(t.airfoil), 120.0)
                for x in (0.3, 0.6, 0.9):
                    self.assertAlmostEqual(camber_line(t.airfoil, x), camber_line(s.airfoil, x), places=4)
        # a viscous polar is written without the plates, their drag a flat
        # plate's; every other case with them
        with tempfile.TemporaryDirectory() as tmp:
            write_case(PolarCase("p", [4.0], None, viscous=True), ac, Air(), os.path.join(tmp, "v"))
            write_case(PolarCase("p", [4.0], 15.0, viscous=False), ac, Air(), os.path.join(tmp, "i"))
            with open(os.path.join(tmp, "v", "plane.xml")) as f:
                self.assertNotIn("Fins above", f.read())
            with open(os.path.join(tmp, "i", "plane.xml")) as f:
                self.assertIn("Fins above", f.read())
            with open(os.path.join(tmp, "v", "flat_plates.json")) as f:
                pieces = json.load(f)
            fins = [p for p in pieces if p["thickness"] < 0.05]
            self.assertEqual(len(fins), 2)
            self.assertAlmostEqual(fins[0]["area"], 2 * 0.5 * (0.12 + 0.07) * 0.03, places=6)
        # a panel's small strips: fewer, so its smallest chords share a
        # neighbour's polar
        self.assertEqual(strip_count(2, 0.07, 0.002, min_chord(ac, ac.reference, Air())), 1)
        self.assertEqual(strip_count(5, 0.3, 0.2, 0.03), 5)
        # the pointed tip: flow5 flies the wing without it, its drag a flat
        # plate's, and says so
        names, share = clipped_tips(ac, ac.reference, Air())
        self.assertEqual(names, ["Wing"])
        self.assertGreater(share, 0.0)
        self.assertLess(share, 0.01)
        wings, pieces = clip_tips(configure(ac, {}), TIP_RE * Air().viscosity / slowest(ac, ac.reference, Air()))
        self.assertGreater(wings[0].right[-1].chord, 0.03)
        self.assertAlmostEqual(wings[0].right[-1].chord, wings[0].left[-1].chord, places=9)
        self.assertGreater(flat_plate_drag(pieces, 12.0, ac.reference, Air()), 0.0)
        lim = Flow5("flow5", "7.54").limitations(ac)
        self.assertTrue(any("come to a point" in n for n in lim), lim)

    def test_why_it_dropped_angles(self):
        log = "\n".join([
            "     α=-2°, β=0°, φ=0°, V∞: adjusted",
            "             negative lift .... skipping the angle",
            "     α=0°, β=0°, φ=0°, V∞: adjusted",
            "     α=10°, β=0°, φ=0°, V∞: adjusted",
            "          Calculating XFoil viscous drag on the fly...",
            "                 ...done surface 3 - OTF failures:",
            "                     span pos.     0.512 m, Cl=  0.91000, Re=  31000",
            "                     span pos.     0.538 m, Cl=  1.05000, Re=  28000",
            "          Error generating the operating point... discarding",
        ])
        why = why_skipped(log, [-2.0, 10.0])
        self.assertIn("-2°: not enough lift to fly level", why)
        self.assertIn("10°: XFoil could not solve the boundary layer on 2 strips, near the stall", why)
        self.assertIn("2.8e4 to 3.1e4", why)


class TimeLimit(unittest.TestCase):
    """A flow5 run has a time limit of its own: XFoil
    can retry a strip for good, and the app must not wait for it."""

    def test_a_run_that_never_ends_fails_in_words(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        os.environ["FAKE_FLOW5_SLEEP"] = "60"
        self.addCleanup(os.environ.pop, "FAKE_FLOW5_SLEEP", None)
        engine = Flow5(fake_binary(tmp.name), "7.54", timeout={"quick": 1.5})
        ac = showcase_aircraft()
        ac.reference = reference(ac)
        t = time.monotonic()
        out = engine.run(ac, Air(), [PolarCase("p", [0.0, 4.0], 12.0, viscous=False)], os.path.join(tmp.name, "w"))
        self.assertLess(time.monotonic() - t, 15.0)
        self.assertIn("was stopped after 2 s", out["p"].error)
        self.assertEqual(out["p"].points, [])


class NoControlSurfaces(unittest.TestCase):
    """An aircraft with no control surfaces (a wing
    modelled as one loft a half): the analysis runs, says plainly what it
    cannot work out, and takes the stability at cruise as if trimmed."""

    def test_the_analysis_on_the_lattice(self):
        ac = showcase_aircraft()
        ac.controls = []
        ac.reference = reference(ac)
        r = analyse(Lattice(), ac, Request(alphas=[float(a) for a in range(-2, 11)], speed=12.0), "")
        self.assertEqual(r.control_power, {})
        self.assertEqual(r.trim_curve, [])
        self.assertIsNone(r.roll_rate)
        self.assertTrue(any("No body has the Control surface role" in w for w in r.warnings), r.warnings)
        self.assertIsNotNone(r.static_margin)
        # the showcase trims at positive lift by itself (its reflex): its
        # stability is there, the only place it flies untouched
        self.assertIsNotNone(r.cruise)
        self.assertAlmostEqual(r.cruise.speed, r.trim_neutral.speed, delta=0.01 * r.trim_neutral.speed)
        self.assertFalse(any("as if the aircraft were trimmed" in w for w in r.warnings), r.warnings)
        self.assertEqual(len(r.modes), 5)

    def test_one_that_does_not_trim_by_itself(self):
        ac = showcase_aircraft(cg_x=0.03)  # nose-heavy: no positive-lift trim
        ac.controls = []
        ac.reference = reference(ac)
        r = analyse(Lattice(), ac, Request(alphas=[float(a) for a in range(-2, 11)], speed=12.0), "")
        self.assertIsNone(r.cruise)
        self.assertTrue(any("as if the aircraft were trimmed there" in w for w in r.warnings), r.warnings)
        self.assertTrue(any("does not trim at positive lift by itself" in w for w in r.warnings), r.warnings)
        self.assertEqual(len(r.modes), 5)
        self.assertAlmostEqual(r.stability_trim.speed, 12.0, delta=0.05)
        cl = 2.0 * ac.mass.weight / (Air().density * ac.reference.area * 12.0 ** 2)
        self.assertAlmostEqual(r.stability_trim.CL, cl, delta=0.005)

    def test_avl_holds_the_lift(self):
        case = StabilityCase("s", speed=12.0, hold_lift=True)
        lines = trim_commands(case, [], 0.45).splitlines()
        self.assertIn("A C 0.45", lines)
        self.assertNotIn("A PM 0", lines)
        lines = stability_commands(case, [], 12.0, 6.0, True, {}, 0.45).splitlines()
        self.assertIn("A C 0.45", lines)
        self.assertNotIn("A PM 0", lines)
        # trimmed as before otherwise
        self.assertIn("A PM 0", trim_commands(StabilityCase("s"), []).splitlines())


if __name__ == "__main__":
    unittest.main()
