"""Flow's own cut of the part's mesh across a span (``meshcut``): ``part.sections``' answer from ``part.mesh``, for a
Flight simulation's live balance. On generated meshes: a straight NACA
wing; the same wing with its skins and its halves meshed apart (the
seams a face meshed on its own leaves, its points a rounding off its
neighbour's); a tube (an outline and its hole); a wing with a control
surface behind it (its ends the kinks).

Checks: the engine's default stations (against the app's FreeCAD's for
the showcase, ``fixtures/showcase-sections.json``); every station's
outline closed, in its plane, the section's chord and thickness; seams
joined and a station on one cut; a station on a face lying in the plane
cut as just behind it; the balance read from the cut as from the wing's
own stations.
"""

from __future__ import annotations

import json
import os
import unittest
from array import array

import helpers  # noqa: F401
import flight_helpers

import aircraft
import meshcut
from flight.balance import quick_balance
from flight.model import Aircraft, MassProperties
from flight.planform import reference
from flight.sections import TE_BAND, naca4
from flow.geometry import PartMesh

HERE = os.path.dirname(os.path.abspath(__file__))


def wing(chord=200.0, ys=(-400.0, 0.0, 400.0), code="0012", points=41, split=False, gap=0.0):
    """A straight NACA wing as a part's mesh (mm; the chord along +X from
    x = 0, the span along Y, its ends closed), one body "wing", a row of
    points at each of ``ys``. ``split``: its upper and lower skins and its
    halves either side of y = 0 meshed apart, each its own points, the
    lower skin's a hundred-thousandth of a millimetre off and the far
    half's row at y = 0 ``gap`` along the span: the seams a face meshed on
    its own leaves (Velarium's)."""
    foil = naca4(code, points).points[:-1]  # the closed trailing edge once
    n = len(foil)
    half_way = n // 2  # the leading edge: the upper skin before, the lower after
    pos = array("f")
    tri = array("I")
    index = {}

    def vid(row, i, skin, half):
        y = ys[row]
        if split and half > 0 and y == 0.0:
            y = gap
        key = (row, i % n, skin if split else 0, half if split else 0)
        v = index.get(key)
        if v is None:
            v = index[key] = len(pos) // 3
            u, w = foil[i % n]
            off = 1e-5 if split and skin else 0.0
            pos.extend((u * chord + off, y, w * chord))
        return v

    for r in range(len(ys) - 1):
        half = 0 if ys[r + 1] <= 0.0 else 1
        for i in range(n):
            skin = 0 if i < half_way else 1
            a, b = vid(r, i, skin, half), vid(r, i + 1, skin, half)
            c, d = vid(r + 1, i + 1, skin, half), vid(r + 1, i, skin, half)
            tri.extend((a, b, c, a, c, d))
    # the ends, a fan from a third of the chord along it
    for r, half in ((0, 0), (len(ys) - 1, 1)):
        centre = len(pos) // 3
        pos.extend((chord / 3.0, ys[r], 0.0))
        for i in range(n):
            skin = 0 if i < half_way else 1
            a, b = vid(r, i, skin, half), vid(r, i + 1, skin, half)
            tri.extend((centre, b, a) if r == 0 else (centre, a, b))
    return PartMesh(pos, tri, [0] * (len(tri) // 3), ["Wing"])


def tube(lo=-50.0, hi=50.0, outer=20.0, inner=8.0):
    """A square tube along Y (mm), its ends closed by rings: one body."""
    pos = array("f")
    tri = array("I")

    def square(h, y):
        base = len(pos) // 3
        for x, z in ((-h, -h), (h, -h), (h, h), (-h, h)):
            pos.extend((x, y, z))
        return base

    o0, o1, i0, i1 = square(outer, lo), square(outer, hi), square(inner, lo), square(inner, hi)
    for k in range(4):
        j = (k + 1) % 4
        tri.extend((o0 + k, o0 + j, o1 + j, o0 + k, o1 + j, o1 + k))  # outside
        tri.extend((i0 + k, i1 + j, i0 + j, i0 + k, i1 + k, i1 + j))  # inside
        tri.extend((o0 + k, i0 + j, o0 + j, o0 + k, i0 + k, i0 + j))  # the ring at lo
        tri.extend((o1 + k, o1 + j, i1 + j, o1 + k, i1 + j, i1 + k))  # the ring at hi
    return PartMesh(pos, tri, [0] * (len(tri) // 3), ["Tube"])


def with_flap(mesh, y0=100.0, y1=300.0):
    """``mesh`` and a box behind it (a flap, x 210 to 260) from ``y0`` to
    ``y1``: two bodies."""
    pos = array("f", mesh.positions)
    tri = array("I", mesh.triangles)
    owners = list(mesh.body_of_triangle)
    base = len(pos) // 3
    for x in (210.0, 260.0):
        for y in (y0, y1):
            for z in (-3.0, 3.0):
                pos.extend((x, y, z))
    for a, b, c in ((0, 1, 3), (0, 3, 2), (4, 6, 7), (4, 7, 5), (0, 4, 5), (0, 5, 1),
                    (2, 3, 7), (2, 7, 6), (0, 2, 6), (0, 6, 4), (1, 5, 7), (1, 7, 3)):
        tri.extend((base + a, base + b, base + c))
        owners.append(1)
    return PartMesh(pos, tri, owners, ["Wing", "Flap"])


def outline_box(points):
    return ([min(p[i] for p in points) for i in range(3)], [max(p[i] for p in points) for i in range(3)])


class DefaultStations(unittest.TestCase):
    def test_as_the_engine_places_them(self):
        """The showcase's cut by the app's FreeCAD: its extent and kinks
        give the stations it cut at."""
        with open(os.path.join(HERE, "fixtures", "showcase-sections.json")) as f:
            cut = json.load(f)
        lo, hi = cut["extent"]
        got, merged = meshcut.default_stations(lo, hi, [(k, k) for k in cut["kinks"]])
        self.assertFalse(merged)
        want = [s["at"] for s in cut["stations"]]
        self.assertEqual(len(got), len(want))
        for g, w in zip(got, want):
            self.assertAlmostEqual(g, w, places=6)

    def test_never_more_than_the_most(self):
        kinks = [(k, k) for k in range(-390, 391, 5)]
        got, merged = meshcut.default_stations(-400.0, 400.0, kinks, most=60)
        self.assertLessEqual(len(got), 60)
        self.assertTrue(merged)


class Sections(unittest.TestCase):
    def test_a_wing_cut_across_its_span(self):
        r = meshcut.sections(wing(), ["wing"], ["wing"], [0.0, 2.0, 0.0])
        self.assertEqual(r["span"], [0.0, 1.0, 0.0])
        self.assertEqual(r["extent"], [-400.0, 400.0])
        self.assertEqual((r["kinks"], r["simplified"]), ([], False))
        ats = [s["at"] for s in r["stations"]]
        self.assertEqual(len(ats), 21, "the middle, the ends just inside, every twentieth")
        self.assertAlmostEqual(ats[0], -400.0 + 0.0005 * 800.0)
        self.assertIn(0.0, ats)
        for st in r["stations"]:
            self.assertEqual(len(st["outlines"]), 1, st["at"])
            o = st["outlines"][0]
            self.assertEqual((o["body"], o["closed"]), ("wing", True))
            pts = o["points"]
            self.assertNotEqual(pts[0], pts[-1], "the first point not repeated")
            self.assertTrue(all(abs(p[1] - st["at"]) < 1e-3 for p in pts), "in the station's plane")
            lo, hi = outline_box(pts)
            self.assertAlmostEqual(lo[0], 0.0, places=3)
            self.assertAlmostEqual(hi[0], 200.0, places=3)
            self.assertAlmostEqual(hi[2] - lo[2], 24.0, delta=0.3, msg="12% thick")

    def test_seams_are_joined_and_a_station_on_one_is_cut(self):
        """The skins meshed apart (the leading and trailing edges seams),
        the halves too, the far half's points 9e-7 mm off the middle (the
        showcase's wing halves, as Velarium meshed them): one closed
        outline at every station, the middle's too."""
        r = meshcut.sections(wing(split=True, gap=9e-7), ["wing"], ["wing"], [0.0, 1.0, 0.0])
        middle = [s for s in r["stations"] if s["at"] == 0.0]
        self.assertEqual(len(middle), 1)
        for st in r["stations"]:
            self.assertEqual([(o["body"], o["closed"]) for o in st["outlines"]], [("wing", True)], st["at"])
            lo, hi = outline_box(st["outlines"][0]["points"])
            self.assertAlmostEqual(hi[0] - lo[0], 200.0, places=2)

    def test_a_station_on_a_face_in_its_plane_cuts_just_behind_it(self):
        """A plane through the wing's end caps: the far end's section,
        nothing at the near end (just behind it is outside)."""
        r = meshcut.sections(wing(), ["wing"], ["wing"], [0.0, 1.0, 0.0], stations=[-400.0, 400.0])
        near, far = r["stations"]
        self.assertEqual(near["outlines"], [])
        self.assertEqual([o["closed"] for o in far["outlines"]], [True])
        lo, hi = outline_box(far["outlines"][0]["points"])
        self.assertAlmostEqual(hi[0] - lo[0], 200.0, places=3)

    def test_a_tube_has_its_outline_and_its_hole(self):
        r = meshcut.sections(tube(), ["tube"], ["tube"], [0.0, 1.0, 0.0], stations=[0.0])
        got = sorted((outline_box(o["points"])[1][0], o["closed"]) for o in r["stations"][0]["outlines"])
        self.assertEqual(got, [(8.0, True), (20.0, True)])

    def test_the_bodies_ends_are_the_kinks(self):
        """A flap from 100 to 300 mm: cut either side of each end (the
        engine's rule, 0.05% of the extent apart), its outlines its own."""
        mesh = with_flap(wing())
        r = meshcut.sections(mesh, ["wing", "flap"], ["wing", "flap"], [0.0, 1.0, 0.0])
        self.assertEqual(r["kinks"], [100.0, 300.0])
        ats = [s["at"] for s in r["stations"]]
        for k in (100.0, 300.0):
            for s in (k - 0.4, k + 0.4):
                self.assertTrue(any(abs(a - s) < 1e-6 for a in ats), (s, ats))
        for st in r["stations"]:
            flaps = [o for o in st["outlines"] if o["body"] == "flap"]
            self.assertEqual(len(flaps), 1 if 100.0 < st["at"] < 300.0 else 0, st["at"])
        # only the bodies asked for
        r = meshcut.sections(mesh, ["wing", "flap"], ["flap"], [0.0, 1.0, 0.0])
        self.assertEqual(r["extent"], [100.0, 300.0])
        self.assertEqual({o["body"] for s in r["stations"] for o in s["outlines"]}, {"flap"})

    def test_none_of_the_bodies(self):
        with self.assertRaises(ValueError):
            meshcut.sections(wing(), ["wing"], ["fin"], [0.0, 1.0, 0.0])


class Join(unittest.TestCase):
    def test_nearest_ends_first_within_reach(self):
        a = [(0.0, 0.0, 0.0), (10.0, 0.0, 0.0)]
        b = [(10.0, 0.0, 1e-5), (10.0, 10.0, 0.0)]
        c = [(10.0, 10.0, 0.0), (0.0, 10.0, 0.0), (0.0, 0.0, 2e-5)]
        (got, closed), = meshcut._join([a, c, b], reach=1.0)
        self.assertTrue(closed)
        self.assertEqual(len(got), 7)
        # a gap past reach stays open
        far = [(0.0, 50.0, 0.0), (5.0, 60.0, 0.0), (9.0, 50.0, 0.0)]
        out = meshcut._join([a, far], reach=1.0)
        self.assertEqual(sorted(len(p) for p, shut in out if not shut), [2, 3])


class Balance(unittest.TestCase):
    def test_the_balance_from_the_mesh_is_the_wings_own(self):
        """A rectangular NACA 0012 wing, 200 by 800 mm, the air along the
        part's +X: its neutral point from the mesh's cut as from its own
        stations."""
        r = aircraft.mesh_sections(wing(), ["wing"], ["wing"], aircraft.span_direction("+x"))
        pf = aircraft.planform(r, "+x", ["wing"])
        root, tip = pf.stations
        # the trailing edge is the middle of the outline's last TE_BAND
        self.assertAlmostEqual(root.chord, 0.2, delta=0.2 * TE_BAND)
        self.assertAlmostEqual(tip.leading_edge[1], 0.4, places=4)
        own = flight_helpers.rectangular_wing(aspect=4.0, chord=0.2, code="0012")

        def neutral_point(wings):
            ac = Aircraft("A", wings)
            ref = reference(ac)
            probe = (ref.mac_leading_edge[0] + 0.18 * ref.chord, 0.0, ref.mac_leading_edge[2])
            return quick_balance(Aircraft("A", wings, mass=MassProperties(1.0, probe)), "+x").neutral_point

        self.assertAlmostEqual(neutral_point([pf.wing()]), neutral_point(own.wings), delta=0.0005)


if __name__ == "__main__":
    unittest.main()
