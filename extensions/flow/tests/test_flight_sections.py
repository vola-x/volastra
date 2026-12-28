"""Wing sections: a cut outline to a station, resampling, blending,
deflecting about a hinge, the hinge's angle in a section."""

from __future__ import annotations

import math
import unittest

import flight_helpers  # noqa: F401

from flight.model import Airfoil, Station
from flight.sections import (
    CORNER_ANGLE,
    MIN_GAP_CHORD,
    SECTION_CAMBER,
    SECTION_THICKNESS,
    airfoil_from_outline,
    blend,
    camber_line,
    deflect,
    fillet_nose,
    hinge_at,
    is_plate,
    naca4,
    nose_angle,
    read_outline,
    resample,
    section_angle,
    section_change,
    section_points,
    simplify,
    split,
    station_from_outline,
    thickness,
)


class Naca(unittest.TestCase):
    def test_thickness_and_order(self):
        foil = naca4("0012")
        self.assertAlmostEqual(thickness(foil), 0.12, delta=0.002)
        # Selig's order: from the trailing edge over the top
        self.assertAlmostEqual(foil.points[0][0], 1.0, places=6)
        self.assertGreater(foil.points[5][1], 0.0)
        self.assertLess(foil.points[-5][1], 0.0)

    def test_camber(self):
        foil = naca4("2412")
        self.assertAlmostEqual(camber_line(foil, 0.4), 0.02, delta=0.001)
        self.assertAlmostEqual(camber_line(naca4("0012"), 0.4), 0.0, places=6)


class Outline(unittest.TestCase):
    def outline(self, twist, start, reverse, chord=0.25, le=(0.1, -0.02)):
        """The NACA 2412 at a chord, twisted, as a loop starting anywhere."""
        foil = naca4("2412")
        st = Station((le[0], 0.3, le[1]), chord, twist, foil)
        pts = [(p[0], p[2]) for p in section_points(st)][:-1]  # a closed loop, no repeat
        pts = pts[start:] + pts[:start]
        if reverse:
            pts.reverse()
        return pts, st

    def test_leading_edge_chord_twist_from_any_start(self):
        for twist in (-4.0, 0.0, 3.0):
            for start in (0, 17, 60, 100):
                for reverse in (False, True):
                    pts, st = self.outline(twist, start, reverse)
                    le, chord, tw, foil = airfoil_from_outline(pts)
                    self.assertAlmostEqual(le[0], st.leading_edge[0], delta=2e-4)
                    self.assertAlmostEqual(le[1], st.leading_edge[2], delta=2e-4)
                    self.assertAlmostEqual(chord, st.chord, delta=5e-4)
                    self.assertAlmostEqual(tw, twist, delta=0.15)
                    self.assertAlmostEqual(camber_line(foil, 0.4), 0.02, delta=0.002)

    def test_station_from_a_cut(self):
        foil = naca4("0012")
        st = Station((0.05, 0.2, 0.01), 0.18, 2.0, foil)
        got = station_from_outline(section_points(st), "cut")
        self.assertAlmostEqual(got.leading_edge[1], 0.2)
        self.assertAlmostEqual(got.chord, 0.18, delta=5e-4)
        self.assertAlmostEqual(got.twist, 2.0, delta=0.15)

    def test_a_cut_must_be_at_one_y(self):
        pts = [(x * 0.1, x * 0.05, 0.0) for x in range(20)]
        with self.assertRaises(ValueError):
            station_from_outline(pts)

    def test_blunt_trailing_edge(self):
        # the showcase's: 0.2% thick at the trailing edge
        foil = flight_helpers.showcase_airfoil()
        pts = [(x * 0.3, y * 0.3) for x, y in foil.points]
        le, chord, tw, got = airfoil_from_outline(pts)
        self.assertAlmostEqual(chord, 0.3, delta=1e-3)
        self.assertAlmostEqual(tw, 0.0, delta=0.05)


class Resample(unittest.TestCase):
    def test_count_and_shape(self):
        foil = flight_helpers.showcase_airfoil(201)
        r = resample(foil, 41)
        self.assertEqual(len(r.points), 81)
        self.assertAlmostEqual(thickness(r), thickness(foil), delta=0.002)

    def test_blend_halfway(self):
        a, b = naca4("0012"), naca4("0006")
        self.assertAlmostEqual(thickness(blend(a, b, 0.5)), 0.09, delta=0.002)
        self.assertEqual(blend(a, b, 0.0).points, a.points)


class Deflect(unittest.TestCase):
    def test_trailing_edge_moves_down_by_the_flap_chord(self):
        foil = naca4("0012")
        d = deflect(foil, (0.75, 0.0), 10.0)
        upper, lower = split(d)
        te = 0.5 * (upper[-1][1] + lower[-1][1])
        self.assertAlmostEqual(te, -0.25 * math.sin(math.radians(10.0)), delta=0.004)
        # ahead of the hinge nothing moves
        self.assertAlmostEqual(camber_line(d, 0.5), 0.0, places=6)
        # the mean line is a function of x with a kink at the hinge
        self.assertLess(camber_line(d, 0.9), camber_line(d, 0.8))

    def test_up_is_negative_and_zero_is_nothing(self):
        foil = naca4("0012")
        self.assertGreater(camber_line(deflect(foil, (0.7, 0.0), -8.0), 0.95), 0.0)
        self.assertEqual(deflect(foil, (0.7, 0.0), 0.0).points, foil.points)

    def test_surfaces_stay_functions_of_x(self):
        for angle in (-20.0, 20.0):
            upper, lower = split(deflect(naca4("0012"), (0.7, 0.0), angle))
            for surface in (upper, lower):
                xs = [p[0] for p in surface]
                self.assertEqual(xs, sorted(xs))


class Hinge(unittest.TestCase):
    def test_unswept_hinge_is_its_own_angle(self):
        hinge = ((0.2, 0.1, 0.0), (0.2, 0.4, 0.0))
        self.assertAlmostEqual(section_angle(10.0, hinge), 10.0, places=9)

    def test_swept_hinge_turns_the_section_less(self):
        sweep = math.radians(30.0)
        hinge = ((0.0, 0.0, 0.0), (math.tan(sweep), 1.0, 0.0))
        got = section_angle(10.0, hinge)
        small = math.degrees(math.atan(math.cos(sweep) * math.tan(math.radians(10.0))))
        self.assertAlmostEqual(got, small, delta=0.1)
        self.assertLess(got, 10.0)

    def test_where_the_hinge_crosses_a_twisted_station(self):
        st = Station((0.1, 0.25, 0.02), 0.2, 3.0, naca4("0012"))
        # a point at 70% chord on the chord line, at this y
        t = math.radians(3.0)
        p = (0.1 + 0.14 * math.cos(t), 0.25, 0.02 - 0.14 * math.sin(t))
        hinge = ((p[0] - 0.05, 0.0, p[2]), (p[0] + 0.05, 0.5, p[2]))
        x, y = hinge_at(hinge, st)
        self.assertAlmostEqual(x, 0.7, delta=1e-9)
        self.assertAlmostEqual(y, 0.0, delta=1e-9)


def sheet_top(x: float) -> float:
    """``knife_edged``'s top: rising at 65 degrees from the nose, 6.5% of
    the chord at its highest, 8% back."""
    return 2.1445 * x * (1 - x) ** 11


def knife_edged(points: int = 61, chord: float = 1.0):
    """A sheet wing's section (generic): a curved top
    meeting a flat bottom at the nose in a corner (``sheet_top``), a sharp
    trailing edge; its outline, Selig's order."""
    xs = [0.5 * (1 - math.cos(math.pi * i / (points - 1))) for i in range(points)]
    upper = [(x * chord, sheet_top(x) * chord) for x in xs]
    lower = [(x * chord, 0.0) for x in xs]
    return list(reversed(upper)) + lower[1:-1]


class RealCuts(unittest.TestCase):
    """Cuts of real parts: plates, faces at
    the front, blunt trailing edges."""

    def test_a_plates_four_corners(self):
        c, t = 0.12, 0.002
        corners = [(0.1, -t / 2), (0.1 + c, -t / 2), (0.1 + c, t / 2), (0.1, t / 2)]
        with self.assertRaises(ValueError):
            read_outline(corners)  # a sliver, unless it is a plate's
        for k in range(4):
            got = read_outline(corners[k:] + corners[:k], "plate", plates=True)
            # the leading edge is the middle of the front, not a corner
            # (which would toe it half a degree)
            self.assertAlmostEqual(got.leading_edge[0], 0.1, places=9)
            self.assertAlmostEqual(got.leading_edge[1], 0.0, places=9)
            self.assertAlmostEqual(got.chord, c, places=9)
            self.assertAlmostEqual(got.twist, 0.0, places=6)
            self.assertAlmostEqual(got.face, t / c, places=6)
            self.assertAlmostEqual(thickness(got.airfoil), t / c, places=4)
            self.assertAlmostEqual(camber_line(got.airfoil, 0.5), 0.0, places=6)
            self.assertTrue(is_plate(got.airfoil))

    def test_a_plate_whose_front_is_thinner_reads_forwards(self):
        """A plate's foot filleted into a flange is thinner ahead than
        behind; read by its thin end it came out backwards (twist 180)."""
        pts = [(0.0, -0.0005), (0.14, -0.0015), (0.14, 0.0015), (0.0, 0.0005)]
        got = read_outline(pts, "plate", plates=True)
        self.assertAlmostEqual(got.leading_edge[0], 0.0, places=6)
        self.assertLess(abs(got.twist), 1.0)

    def test_a_face_at_the_front_is_read_at_its_middle(self):
        """A raked tip cut along the flight: the airfoil truncated by a
        straight face (here at 3% of the chord)."""
        c = 0.3
        outline = knife_edged(chord=c)
        upper = [p for p in outline[: len(outline) // 2 + 1] if p[0] >= 0.03 * c]
        lower = [p for p in outline[len(outline) // 2:] if p[0] >= 0.03 * c]
        top = sheet_top(0.03) * c
        cut = upper + [(0.03 * c, top), (0.03 * c, 0.0)] + lower
        got = read_outline(cut)
        self.assertAlmostEqual(got.leading_edge[0], 0.03 * c, places=9)
        self.assertAlmostEqual(got.leading_edge[1], 0.5 * top, places=9)
        self.assertAlmostEqual(got.face * got.chord, top, places=9)
        # the corner would have twisted it by the face's height over the
        # chord; its middle by half that
        self.assertAlmostEqual(got.twist, math.degrees(math.atan2(0.5 * top, 0.97 * c)), places=2)

    def test_a_knife_edged_nose_is_no_face(self):
        got = read_outline(knife_edged(chord=0.3))
        self.assertEqual(got.face, 0.0)
        self.assertAlmostEqual(got.leading_edge[0], 0.0, places=9)
        self.assertAlmostEqual(got.twist, 0.0, places=3)
        self.assertLess(nose_angle(got.airfoil), CORNER_ANGLE)

    def test_a_blunt_trailing_edge_ends_each_surface_at_its_corner(self):
        """The trailing edge's face, slanted (its upper corner a little
        further back), is in neither surface: the section's ends are its
        two corners, open by its thickness, not one point with a hook
        (on which flow5's XFoil never returned)."""
        foil = naca4("2412")
        upper, lower = split(foil)
        gap = 0.004
        up = [(x, y + 0.5 * gap * x) for x, y in upper]
        lo = [(x, y - 0.5 * gap * x) for x, y in lower]
        up[-1] = (1.0004, up[-1][1])  # the face slants back to the upper corner
        outline = [(x * 0.2, y * 0.2) for x, y in list(reversed(up)) + lo[1:]]
        got = read_outline(outline)
        first, last = got.airfoil.points[0], got.airfoil.points[-1]
        self.assertGreater(first[1] - last[1], 0.8 * gap)
        self.assertLess(abs(first[0] - last[0]), 1e-3)


class SectionChanges(unittest.TestCase):
    """``simplify`` keeps a station whose section changes along a straight
    planform, and makes a kink's pair of cuts one."""

    def wing(self, thick):
        return [Station((0.25 * y, y, 0.0), 0.3 - 0.2 * y, 0.0, naca4("24%02d" % t))
                for y, t in zip([k / (len(thick) - 1) for k in range(len(thick))], thick)]

    def test_a_section_that_changes_stays(self):
        # thinner halfway out than at the root and the tip: the planform
        # is straight
        st = self.wing([7, 6, 6, 7, 8])
        kept = simplify(st)
        self.assertIn(st[2], kept)
        self.assertGreater(len(kept), 2)

    def test_a_section_blending_as_the_engines_do_goes(self):
        root, tip = naca4("2412"), naca4("4408")
        st = [Station((0.25 * y, y, 0.0), 0.3 - 0.2 * y, 0.0, blend(root, tip, y)) for y in (0, 0.25, 0.5, 0.75, 1)]
        self.assertEqual(len(simplify(st)), 2)
        dt, dc = section_change(blend(root, tip, 0.5), st[2].airfoil)
        self.assertLess(dt, 0.1 * SECTION_THICKNESS)
        self.assertLess(dc, 0.1 * SECTION_CAMBER)

    def test_a_kinks_pair_of_cuts_is_one_station(self):
        foil = naca4("2412")
        ys = [0.0, 0.3, 0.3004, 0.6, 0.9]
        st = [Station((0.25 * y + (0.05 * (y - 0.3) if y > 0.3 else 0.0), y, 0.0), 0.3 - 0.2 * y, 0.0, foil)
              for y in ys]
        kept = simplify(st)
        self.assertEqual(len(kept), 3, [s.leading_edge[1] for s in kept])
        for a, b in zip(kept, kept[1:]):
            self.assertGreater(b.leading_edge[1] - a.leading_edge[1], MIN_GAP_CHORD * a.chord)


class ForXFoil(unittest.TestCase):
    """What flow5's working copy does to a section:
    its mean line stays."""

    def test_round_noses_are_not_corners(self):
        for code in ("0004", "0006", "0012", "2412", "4408"):
            self.assertGreater(nose_angle(naca4(code)), CORNER_ANGLE, code)
        self.assertGreater(nose_angle(flight_helpers.showcase_airfoil()), CORNER_ANGLE)

    def test_a_corner_is_filleted_keeping_the_mean_line(self):
        _, _, _, foil = airfoil_from_outline(knife_edged())
        round_ = fillet_nose(foil)
        self.assertGreater(nose_angle(round_), 120.0)
        for x in (0.05, 0.1, 0.3, 0.6, 0.9):
            self.assertAlmostEqual(camber_line(round_, x), camber_line(foil, x), places=6)
        self.assertLess(min(p[0] for p in round_.points), 0.01)
        self.assertAlmostEqual(thickness(round_), thickness(foil), places=4)

    def test_a_plate_is_a_plate(self):
        plate = airfoil_from_outline([(0, -0.001), (0.1, -0.001), (0.1, 0.001), (0, 0.001)], plates=True)[3]
        self.assertTrue(is_plate(plate))
        self.assertFalse(is_plate(naca4("0006")))
        self.assertFalse(is_plate(naca4("0012")))


class Recesses(unittest.TestCase):
    """a real aircraft's wing cut across an opening in its
    skin read the opening's floor as its upper surface; XFoil never
    settled there, flow5 dropped every angle and the report came out
    empty. A recess is bridged: the section is the skin the air flows
    over."""

    def assert_skin(self, got: Airfoil, foil: Airfoil, delta: float = 0.002):
        """``got`` is ``foil``'s outline read whole (as twisted: a cambered
        nose's farthest point is a hair off its chord line)."""
        whole = read_outline(flight_helpers.pocketed(foil)).airfoil
        for x in (0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9):
            self.assertAlmostEqual(camber_line(got, x), camber_line(whole, x), delta=delta, msg=x)
        self.assertAlmostEqual(thickness(got), thickness(whole), delta=delta)

    def test_a_bay_in_the_top_skin_is_bridged(self):
        foil = naca4("2412", 81)
        for a, b in ((0.45, 0.6), (0.5, 0.53), (0.12, 0.2)):
            got = read_outline(flight_helpers.pocketed(foil, [("upper", a, b, 0.1)]))
            self.assertEqual(len(got.recesses), 1, (a, b))
            side, x0, x1 = got.recesses[0]
            self.assertEqual(side, "upper")
            self.assertAlmostEqual(x0, a, delta=0.01)
            self.assertAlmostEqual(x1, b, delta=0.01)
            self.assert_skin(got.airfoil, foil)
        # unbridged, the floor was the surface: the mean line half the
        # thickness down
        self.assertGreater(abs(camber_line(resample(Airfoil("", flight_helpers.pocketed(foil, [("upper", 0.45, 0.6, 0.1)]))), 0.5)
                               - camber_line(foil, 0.5)), 0.03)

    def test_a_hatch_from_below_and_two_bays_are_bridged(self):
        foil = naca4("4412", 81)
        got = read_outline(flight_helpers.pocketed(foil, [("lower", 0.5, 0.6, 0.2), ("upper", 0.12, 0.2, 0.3),
                                           ("upper", 0.6, 0.7, 0.3)]))
        self.assertEqual(sorted(s for s, _, _ in got.recesses), ["lower", "upper", "upper"])
        self.assert_skin(got.airfoil, foil)

    def test_a_bay_ahead_of_an_elevons_hinge_gap_is_bridged(self):
        from flight.sections import merge_outlines

        foil = naca4("2412", 81)
        wing = [(0.1 + 0.3 * x, 0.25, 0.3 * y) for x, y in flight_helpers.pocketed(foil, [("upper", 0.5, 0.6, 0.1)])
                if x <= 0.72]
        elevon = [(0.1 + 0.3 * x, 0.25, 0.3 * y) for x, y in flight_helpers.pocketed(foil) if x >= 0.725]
        st = station_from_outline(merge_outlines([wing, elevon]))
        self.assert_skin(st.airfoil, foil, 0.003)

    def test_a_horns_mount_standing_out_is_read_under(self):
        """The same real aircraft, its bay bridged: a station through a
        control horn's mount on an elevon read the mount as the skin, a fin
        along the whole strip, and XFoil settled no angle there."""
        foil = naca4("2412", 81)
        for side, a, b in (("upper", 0.8, 0.84), ("lower", 0.3, 0.34), ("upper", 0.4, 0.55)):
            got = read_outline(flight_helpers.pocketed(foil, [(side, a, b, 2.5)]))
            self.assertEqual(got.recesses, (), side)
            self.assertEqual(len(got.bumps), 1, (side, a, b))
            s, x0, x1 = got.bumps[0]
            self.assertEqual(s, side)
            self.assertAlmostEqual(x0, a, delta=0.01)
            self.assertAlmostEqual(x1, b, delta=0.01)
            self.assert_skin(got.airfoil, foil)
        # a bay and a mount on one cut
        got = read_outline(flight_helpers.pocketed(foil, [("upper", 0.3, 0.4, 0.1), ("upper", 0.6, 0.64, 2.0)]))
        self.assertEqual((len(got.recesses), len(got.bumps)), (1, 1))
        self.assert_skin(got.airfoil, foil)

    def test_a_sections_own_shape_is_left_alone(self):
        """Concave lower surfaces, a reflexed end, a step down with no
        wall back up, and a blunt end are the section's own."""
        reflexed = Airfoil("reflexed", [(x, y + (0.012 * (x - 0.7) / 0.3 if x > 0.7 else 0.0))
                                        for x, y in naca4("2410", 81).points])
        step = [(x, y - (0.03 if y > 0.0 and 0.5 < x < 0.999 else 0.0)) for x, y in flight_helpers.pocketed(naca4("0018", 81))]
        for name, ring in (("6412", flight_helpers.pocketed(naca4("6412", 81))), ("9415", flight_helpers.pocketed(naca4("9415", 81))),
                           ("0006", flight_helpers.pocketed(naca4("0006", 81))), ("reflexed", flight_helpers.pocketed(reflexed)),
                           ("step", step)):
            got = read_outline(ring)
            self.assertEqual((got.recesses, got.bumps), ((), ()), name)
        blunt = [(x, y) for x, y in flight_helpers.pocketed(naca4("2412", 81)) if x <= 0.9]
        self.assertEqual((read_outline(blunt).recesses, read_outline(blunt).bumps), ((), ()))


if __name__ == "__main__":
    unittest.main()


class Merging(unittest.TestCase):
    """a wing's and its elevon's outlines at one
    station (a hinge gap between them) read as one section, and a
    straight wing's extra stations dropped."""

    def outline(self, foil, x0, x1, chord=0.3, le=(0.1, 0.25, 0.02)):
        """The part of ``foil`` from x0 to x1 (chords) as a closed outline
        in aircraft axes: its upper and lower surfaces, a straight cut
        at each end."""
        from flight.sections import _interp_surface, _monotonic

        upper, lower = split(foil)
        upper, lower = _monotonic(upper), _monotonic(lower)
        xs = [x0 + (x1 - x0) * i / 60.0 for i in range(61)]
        up = [(x, _interp_surface(upper, x)) for x in xs]
        lo = [(x, _interp_surface(lower, x)) for x in xs]
        ring = list(reversed(up)) + lo
        return [(le[0] + chord * u, le[1], le[2] + chord * v) for u, v in ring]

    def test_a_wing_and_its_elevon_read_as_one_section(self):
        from flight.sections import merge_outlines

        foil = naca4("2412", 81)
        wing = self.outline(foil, 0.0, 0.72)
        elevon = self.outline(foil, 0.725, 1.0)
        st = station_from_outline(merge_outlines([wing, elevon]))
        # as the whole section, uncut, reads (a cambered nose's farthest
        # point is a hair off the chord line's end)
        whole = station_from_outline(self.outline(foil, 0.0, 1.0))
        self.assertAlmostEqual(st.chord, whole.chord, delta=2e-5)
        self.assertAlmostEqual(st.chord, 0.3, delta=1e-3)
        self.assertAlmostEqual(st.twist, whole.twist, delta=0.01)
        for i in range(3):
            self.assertAlmostEqual(st.leading_edge[i], whole.leading_edge[i], delta=2e-5)
        self.assertAlmostEqual(st.leading_edge[1], 0.25, places=9)
        for x in (0.1, 0.3, 0.5, 0.7, 0.8, 0.9):
            self.assertAlmostEqual(camber_line(st.airfoil, x), camber_line(foil, x), delta=0.002, msg=x)
        self.assertAlmostEqual(thickness(st.airfoil), thickness(foil), delta=0.003)
        # either order, and one outline alone comes back as it was
        again = station_from_outline(merge_outlines([elevon, wing]))
        self.assertAlmostEqual(again.chord, st.chord, places=9)
        self.assertEqual(merge_outlines([wing]), [tuple(p) for p in wing])

    def test_a_blunt_trailing_edge_whose_face_leans_reads_its_middle(self):
        """the kernel gives a blunt trailing edge's face as
        its two corners, one a hair ahead of the other. The merge read the
        end at the hindmost x, found the top corner only, and the section
        came out twisted by half its thickness over the chord."""
        from flight.sections import merge_outlines

        foil = naca4("2412", 81)
        whole = station_from_outline(self.outline(foil, 0.0, 0.95))
        wing = self.outline(foil, 0.0, 0.72)
        elevon = self.outline(foil, 0.725, 0.95)
        x, y, z = elevon[-1]  # the lower corner
        elevon[-1] = (x - 1e-7, y, z)
        st = station_from_outline(merge_outlines([wing, elevon]))
        self.assertAlmostEqual(st.twist, whole.twist, delta=0.01)
        self.assertAlmostEqual(st.chord, whole.chord, delta=2e-5)


        from flight.sections import simplify

        foil = naca4("0012")

        def at(y, chord=None, twist=0.0):
            c = 0.3 - 0.2 * y if chord is None else chord
            return Station((0.5 * y, y, 0.05 * y), c, twist, foil)

        straight = [at(y / 10.0) for y in range(11)]
        self.assertEqual([s.leading_edge[1] for s in simplify(straight)], [0.0, 1.0])
        # a crank at 0.4: kept, the rest dropped
        cranked = [at(y / 10.0, chord=0.3 if y <= 4 else 0.3 - 0.4 * (y / 10.0 - 0.4)) for y in range(11)]
        self.assertEqual([s.leading_edge[1] for s in simplify(cranked)], [0.0, 0.4, 1.0])
        # washout that is not straight with the span: kept
        twisted = [at(y / 10.0, twist=-3.0 * (y / 10.0) ** 2) for y in range(11)]
        self.assertGreater(len(simplify(twisted)), 3)
        self.assertEqual(len(simplify(straight[:2])), 2)
