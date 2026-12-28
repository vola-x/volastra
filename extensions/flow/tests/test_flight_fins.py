"""Fins and winglets in the flight engines: stations
across a span that runs any way, a fin's cut, the winglets joined to the
wing's tip, the built-in lattice's fins against theory, against AVL and
against the wind tunnel's forces on each body, the signs in sideslip,
and the files written for AVL and flow5. The engines themselves are in
``RealEngines`` (skipped, saying so, without AVL or flow5);"""

from __future__ import annotations

import glob
import json
import math
import os
import struct
import subprocess
import tempfile
import unittest
import xml.etree.ElementTree as ET

import flight_helpers
from flight_helpers import NO_FLOW5_REASON, elliptic_wing, flow5_or_none, showcase_aircraft
from helpers import RECORDINGS
from test_flight_avl import surfaces

from flight.analysis import Request, analyse, neutral_point
from flight.avl import AVL
from flight.avl import write_case as avl_case
from flight.engine import PolarCase, StabilityCase
from flight.flow5 import flow5_wings, place_loads
from flight.flow5 import write_case as flow5_case
from flight.lattice import Lattice, _axes
from flight.model import Aircraft, Air, MassProperties, Reference, SpanLoad, Station, Wing
from flight.planform import configure, join_fins, reference
from flight.sections import blend, camber_line, naca4, section_points, station_from_outline

FOUND_AVL = AVL.locate()
FLOW5 = flow5_or_none()
NO_AVL = "AVL is not installed (web.mit.edu/drela/Public/web/avl), or CAD_AVL does not point to it"
SWEEP = os.path.join(RECORDINGS, "flying-wing-sweep", "results")

# AVL 3.40 on the showcase with its winglets (24 x 12 a half, the
# winglets as densely), trimmed at 12 m/s with 0.0097 profile drag on
# every section: the app's AVL file reproduces the one made by hand to three digits
AVL_WINGLETS = {
    "CL_a": 4.111, "Cm_a": -0.711, "CL_q": 5.091, "Cm_q": -1.917, "CY_b": -0.2158, "Cl_b": -0.2393,
    "Cn_b": 0.0483, "CY_p": -0.0168, "Cl_p": -0.4752, "Cn_p": -0.0379, "CY_r": 0.1586, "Cl_r": 0.2070,
    "Cn_r": -0.0418,
}  # fmt: skip
AVL_WINGLETS_NP = 34.94  # % of the mean chord, at that trim
AVL_WINGLETS_TRIM = (9.41, -8.85)  # angle, pitch input
DRAG = {"Wing": [(-0.45, 0.0097), (0.45, 0.0097)]}


def upright(ac: Aircraft) -> Aircraft:
    """A wing turned a quarter round x into an isolated fin: its right
    half's stations up (z = y) and its left half's down, one surface
    from the bottom tip to the top, the reference its own planform."""
    w = ac.wings[0]
    ref = reference(ac)
    half = [Station((s.leading_edge[0], 0.0, s.leading_edge[1]), s.chord, s.twist, s.airfoil, 90.0) for s in w.stations]
    below = [Station((s.leading_edge[0], 0.0, -s.leading_edge[2]), s.chord, s.twist, s.airfoil, 90.0) for s in half[1:]]
    fin = Wing("Fin", list(reversed(below)) + half, False, "fin")
    out = Aircraft("upright", [fin], mass=ac.mass)
    out.reference = Reference(ref.area, ref.span, ref.chord, ref.mac_leading_edge)
    return out


class Stations(unittest.TestCase):
    def test_an_upright_station(self):
        """A fin's station (dihedral 90): cut at one z, its span up, its
        upper side to -y (x cross the span); twisted nose up, its
        trailing edge goes away from the upper side."""
        st = Station((0.1, 0.2, 0.3), 0.2, 0.0, naca4("2412"), 90.0)
        for got, want in zip(st.span_direction, (0.0, 0.0, 1.0)):
            self.assertAlmostEqual(got, want)
        for got, want in zip(st.normal, (0.0, -1.0, 0.0)):
            self.assertAlmostEqual(got, want)
        for got, want in zip(st.trailing_edge, (0.3, 0.2, 0.3)):
            self.assertAlmostEqual(got, want)
        twisted = Station((0.1, 0.2, 0.3), 0.2, 5.0, naca4("2412"), 90.0)
        te = twisted.trailing_edge
        self.assertAlmostEqual(te[1] - 0.2, 0.2 * math.sin(math.radians(5.0)))  # to +y: away from -y
        self.assertAlmostEqual(te[2], 0.3)
        # a wing's station is as before: the upper side up
        flat = Station((0.0, 0.1, 0.0), 0.2, 3.0, naca4("2412"))
        for got, want in zip(flat.trailing_edge, (0.2 * math.cos(math.radians(3)), 0.1, -0.2 * math.sin(math.radians(3)))):
            self.assertAlmostEqual(got, want)

    def test_mirrored(self):
        st = Station((0.1, 0.48, 0.05), 0.09, 2.0, naca4("2412"), 90.0)
        m = st.mirrored()
        self.assertEqual(m.dihedral, -90.0)
        for u, v in ((0.0, 0.0), (0.5, 0.06), (1.0, -0.02)):
            a, b = st.point(u, v), m.point(u, v)
            self.assertAlmostEqual(a[0], b[0])
            self.assertAlmostEqual(a[1], -b[1])
            self.assertAlmostEqual(a[2], b[2])
        self.assertAlmostEqual(m.normal[1], 1.0)  # the left winglet's upper side: inboard too

    def test_round_trip(self):
        ac = showcase_aircraft(winglets=True)
        again = Aircraft.from_json(json.loads(json.dumps(ac.to_json())))
        self.assertEqual(again.wings[1].joins, "Wing")
        self.assertEqual(again.wings[1].stations[0].dihedral, 90.0)
        self.assertEqual(again.to_json(), ac.to_json())

    def test_a_cut_across_a_fin(self):
        """A winglet cut at one z: the leading edge, chord and twist, the
        span up, and its upper (cambered) side found inboard (-y)."""
        st = Station((0.17, 0.48, 0.054), 0.092, 1.5, naca4("0012"), 90.0)
        got = station_from_outline(section_points(st), "cut", span=(0.0, 0.0, 1.0))
        self.assertEqual(got.dihedral, 90.0)
        for a, b in zip(got.leading_edge, st.leading_edge):
            self.assertAlmostEqual(a, b, delta=2e-4)
        self.assertAlmostEqual(got.chord, 0.092, delta=5e-4)
        self.assertAlmostEqual(got.twist, 1.5, delta=0.15)
        # a cambered one: its upper side found inboard (its leading edge,
        # the point farthest from the trailing edge, is 0.4 mm off on a
        # 4% camber, as on a wing's cut)
        cambered = Station((0.17, 0.48, 0.054), 0.092, 0.0, naca4("4412"), 90.0)
        got = station_from_outline(section_points(cambered), "cut", span=(0.0, 0.0, 1.0))
        self.assertAlmostEqual(camber_line(got.airfoil, 0.4), 0.04, delta=0.003)
        # the same outline read as a wing's cut: not at one y
        with self.assertRaises(ValueError):
            station_from_outline(section_points(st))
        # and the span along x is no span
        with self.assertRaises(ValueError):
            station_from_outline(section_points(st), span=(1.0, 0.0, 0.0))


class Wings(unittest.TestCase):
    def test_stations_run_out_along_their_span(self):
        foil = naca4("0009")
        up = [Station((0.5, 0.0, 0.0), 0.15, 0.0, foil, 90.0), Station((0.55, 0.0, 0.18), 0.1, 0.0, foil, 90.0)]
        Wing("Fin", up, False, "fin").check()
        # cut as a wing's (dihedral 0) while running up: refused, saying why
        flat = [Station(s.leading_edge, s.chord, 0.0, foil) for s in up]
        with self.assertRaisesRegex(ValueError, "dihedral"):
            Wing("Fin", flat, False, "fin").check()
        with self.assertRaises(ValueError):
            Wing("Fin", list(reversed(up)), False, "fin").check()

    def test_joins(self):
        ac = showcase_aircraft(winglets=True)
        ac.check()
        ac.wings[1].joins = "Nothing"
        with self.assertRaises(KeyError):
            ac.check()
        ac.wings[1].joins = "Winglets"
        with self.assertRaises(ValueError):
            ac.check()
        ac.wings[1].joins = "Wing"
        ac.wings[1].symmetric = False
        with self.assertRaises(ValueError):
            ac.check()

    def test_the_winglets_run_on_from_the_tip(self):
        """configure: the winglets start at the wing's tip on each half,
        the curl their first panel; the left mirrored (its dihedral
        negated, its upper side inboard too); the reference values the
        wing's alone."""
        ac = showcase_aircraft(winglets=True)
        wing, winglets = configure(ac)
        self.assertEqual(winglets.joins, "Wing")
        self.assertEqual(len(winglets.right), 3)
        self.assertEqual(winglets.right[0].leading_edge, wing.right[-1].leading_edge)
        self.assertEqual(winglets.left[0].leading_edge, wing.left[-1].leading_edge)
        self.assertEqual([s.dihedral for s in winglets.right], [0.0, 90.0, 90.0])
        self.assertEqual([s.dihedral for s in winglets.left], [-0.0, -90.0, -90.0])
        self.assertAlmostEqual(winglets.left[2].leading_edge[1], -0.492)
        self.assertAlmostEqual(winglets.left[2].normal[1], 1.0)
        ref = reference(ac)
        alone = reference(showcase_aircraft())
        self.assertEqual(ref, alone)

    def test_join_fins(self):
        ac = showcase_aircraft(winglets=True)
        ac.wings[1].joins = ""
        far = Wing("Far", [Station((0.5, 0.2, 0.0), 0.1, 0.0, naca4("0009"), 90.0),
                           Station((0.55, 0.2, 0.1), 0.08, 0.0, naca4("0009"), 90.0)], True, "fin")
        ac.wings.append(far)
        self.assertEqual(join_fins(ac), ["Winglets"])
        self.assertEqual(ac.wings[1].joins, "Wing")
        self.assertEqual(far.joins, "")
        self.assertEqual(join_fins(ac), [])  # done once


class FromTheKernelsSections(unittest.TestCase):
    def answer(self):
        """``part.sections``' answer for the showcase's two winglets cut
        across their own span (up, ``fin_up``): upright cuts every 5 mm
        from the curl to the top, and below them three level cuts through
        the curl, where the surface still slopes (long, fat slices: 3,
        2 and 1.4 times as thick)."""
        from flight.planform import aircraft_to_part, fin_up

        winglets = flight_helpers.showcase_winglets(flight_helpers.showcase_airfoil())
        curl, top = winglets.stations
        stations = []
        for z in (0.030, 0.038, 0.046):
            t = (z - 0.0236) / (curl.leading_edge[2] - 0.0236)
            le = (0.1451 + t * 0.028, 0.45 + t * 0.03, z)
            fat = flight_helpers.scaled(curl.airfoil, {0.030: 3.0, 0.038: 2.0, 0.046: 1.4}[z])
            stations.append(Station(le, 0.115 + t * (curl.chord - 0.115), 0.0, fat, 90.0))
        for k in range(16):
            t = k / 15.0
            le = tuple(a + t * (b - a) for a, b in zip(curl.leading_edge, top.leading_edge))
            # the section blends from the curl's to the top's, as the loft
            foil = blend(curl.airfoil, top.airfoil, t)
            stations.append(Station(le, curl.chord + t * (top.chord - curl.chord), 0.0, foil, 90.0))
        cuts = []
        for st in stations:
            outlines = []
            for side, body in ((st, "Winglet R"), (st.mirrored(), "Winglet L")):
                pts = [list(aircraft_to_part(p, "+y")) for p in section_points(side)]
                outlines.append({"body": body, "closed": True, "points": pts})
            cuts.append({"at": st.leading_edge[2] * 1000.0, "outlines": outlines})
        return {"span": fin_up("+y"), "extent": [19.5, 128.6], "kinks": [], "stations": cuts}, winglets

    def test_the_winglets_from_their_cuts(self):
        """The winglets come back as the curl section and the top (the
        upright cuts between lie on the straight fin; the slices through
        the curl are left to the engines' bridge), a mirrored pair cut
        at one height each, and joined to the wing they grow from: the
        same analysis as ``showcase_aircraft(winglets=True)``'s."""
        from flight.planform import fin_from_sections, fin_up

        self.assertEqual([round(v, 9) for v in fin_up("+y")], [0.0, 0.0, 1.0])
        answer, want = self.answer()
        fin = fin_from_sections(answer, "+y", "Winglets")
        self.assertIsNotNone(fin)
        self.assertTrue(fin.symmetric)
        self.assertEqual(fin.kind, "fin")
        self.assertEqual(len(fin.stations), 2)
        for got, st in zip(fin.stations, want.stations):
            self.assertEqual(got.dihedral, 90.0)
            for a, b in zip(got.leading_edge, st.leading_edge):
                self.assertAlmostEqual(a, b, delta=5e-4)
            self.assertAlmostEqual(got.chord, st.chord, delta=5e-4)
        ac = showcase_aircraft()
        ac.wings.append(fin)
        self.assertEqual(join_fins(ac), ["Winglets"])
        ac.check()
        case = [PolarCase("p", [0.0, 4.0, 8.0], 12.0, viscous=False)]
        nps = []
        for a in (ac, showcase_aircraft(winglets=True)):
            a.reference = reference(a)
            points = Lattice().run(a, Air(), case, "")["p"].points
            nps.append(a.reference.percent_mac(neutral_point(points, a.reference, a.mass.cg[0])))
        self.assertAlmostEqual(nps[0], nps[1], delta=0.1)

    def test_one_fin_on_the_plane_of_symmetry(self):
        from flight.planform import aircraft_to_part, fin_from_sections, fin_up

        foil = naca4("0009")
        cuts = []
        for k in range(5):
            st = Station((0.5 + 0.02 * k, 0.0, 0.03 * k), 0.15 - 0.01 * k, 0.0, foil, 90.0)
            pts = [list(aircraft_to_part(p, "+y")) for p in section_points(st)]
            cuts.append({"at": 30.0 * k, "outlines": [{"body": "Fin", "closed": True, "points": pts}]})
        fin = fin_from_sections({"span": fin_up("+y"), "stations": cuts}, "+y", "Fin")
        self.assertFalse(fin.symmetric)
        self.assertEqual(len(fin.stations), 2)  # straight: its root and tip
        self.assertAlmostEqual(fin.stations[-1].leading_edge[2], 0.12, delta=1e-4)
        self.assertIsNone(fin_from_sections({"span": fin_up("+y"), "stations": cuts[:1]}, "+y"))


class LatticeFins(unittest.TestCase):
    def test_an_upright_fin_against_theory(self):
        """An isolated fin, an elliptic planform of aspect ratio 4 stood
        upright: its side force per radian of sideslip is the same wing's
        lift slope lying flat (the lattice has no up), and within 4% under
        Helmbold's lifting-surface estimate, 2 pi A / (2 + sqrt(A^2 + 4)),
        as the lattice is on the flat wing."""
        flat = elliptic_wing(4.0, stations=16)
        flat.reference = reference(flat)
        case = [PolarCase("p", [0.0, 4.0], 12.0, viscous=False)]
        r = Lattice(24, 4).run(flat, Air(), case, "")["p"]
        lift_slope = (r.points[1].CL - r.points[0].CL) / math.radians(4.0)
        fin = upright(elliptic_wing(4.0, stations=16))
        cases = [PolarCase(k, [0.0], 12.0, beta=b, viscous=False) for k, b in (("+", 2.0), ("-", -2.0))]
        # as many strips on each interval as the flat wing has
        out = Lattice(48, 4, fin_strips=1).run(fin, Air(), cases, "")
        cy_b = (out["+"].points[0].CY - out["-"].points[0].CY) / math.radians(4.0)
        self.assertLess(cy_b, 0.0)  # the air from the right pushes it left
        self.assertAlmostEqual(-cy_b, lift_slope, delta=0.01 * lift_slope)
        helmbold = 2 * math.pi * 4 / (2 + math.sqrt(20))
        self.assertLess(-cy_b, helmbold)
        self.assertGreater(-cy_b, 0.96 * helmbold)

    def test_signs_in_sideslip(self):
        """Sideslip positive is the air from the right (model.py): the
        free stream (cos b, -sin b, 0) moves to -y. On the showcase the
        winglets, behind and above the centre of gravity, are pushed to
        the left (each strip's side force negative); about the CG that
        turns the tail left and the nose right, into the wind (x F_y
        negative about z up: Cn, about z down, positive) and rolls the
        right wing up (-z F_y positive about x back: Cl negative). So
        with the winglets CY_b is more negative, Cn_b more positive and
        Cl_b more negative than the wing's alone."""
        ac = showcase_aircraft(winglets=True)
        ref = reference(ac)
        lat = Lattice()
        L = lat._lattice(ac, {})
        cg = ac.mass.cg
        _, _, plus = lat._coefficients(L, ref, cg, 4.0, 2.0)
        _, _, minus = lat._coefficients(L, ref, cg, 4.0, -2.0)
        yaw = roll = 0.0
        for st, fp, fm in zip(L.strips, plus, minus):
            if st.wing != "Winglets":
                continue
            fy = fp[1] - fm[1]
            self.assertLess(fy, 0.0)  # each winglet strip pushed left
            self.assertGreater(st.point[0], cg[0])  # behind the CG
            self.assertGreater(st.point[2], cg[2])  # and above it
            yaw += (st.point[0] - cg[0]) * fy  # about z up
            roll += -(st.point[2] - cg[2]) * fy  # about x back
        self.assertLess(yaw, 0.0)  # tail left, nose right
        self.assertGreater(roll, 0.0)  # right wing up: a left roll
        case = [StabilityCase("s", viscous=False)]
        with_ = lat.run(ac, Air(), case, "")["s"].derivatives
        alone = Lattice().run(showcase_aircraft(), Air(), case, "")["s"].derivatives
        self.assertLess(with_["CY_b"], alone["CY_b"] - 0.15)
        self.assertGreater(with_["Cn_b"], alone["Cn_b"] + 0.02)
        self.assertLess(with_["Cl_b"], alone["Cl_b"] - 0.05)
        self.assertGreater(with_["Cn_b"], 0.0)  # weathercock stable
        self.assertLess(with_["Cl_b"], 0.0)  # rolls away from the sideslip

    def test_against_avl_with_the_winglets(self):
        """The showcase with its winglets, the same case as AVL's (12 m/s,
        0.0097 profile drag): the neutral point within 0.5% of the mean
        chord, the trim within 0.5 degrees and 1 degree of elevon, every
        derivative within 10% except two small cross terms: Cn_p within
        20% (the winglets' share of it is 11% smaller here) and CY_p,
        where the wing's +0.18 and the winglets' -0.20 nearly cancel,
        within 0.015. On the wing alone the lattice is within 15%;
         with the winglets most terms come closer."""
        ac = showcase_aircraft(winglets=True)
        ac.reference = reference(ac)
        st = Lattice().run(ac, Air(), [StabilityCase("s", {}, True, "quick", DRAG, 12.0)], "")["s"]
        self.assertEqual(st.error, "")
        self.assertAlmostEqual(ac.reference.percent_mac(st.neutral_point), AVL_WINGLETS_NP, delta=0.5)
        self.assertAlmostEqual(st.trim.alpha, AVL_WINGLETS_TRIM[0], delta=0.5)
        self.assertAlmostEqual(st.trim.pitch, AVL_WINGLETS_TRIM[1], delta=1.0)
        for k, want in AVL_WINGLETS.items():
            tol = {"Cn_p": 0.2 * abs(want), "CY_p": 0.015}.get(k, 0.1 * abs(want))
            self.assertAlmostEqual(st.derivatives[k], want, delta=tol, msg=k)

    def test_the_curl_is_converged(self):
        """Twice the strips on the winglets (and half as many again on the
        wing) move the neutral point by less than 0.3% of the chord."""
        ac = showcase_aircraft(winglets=True)
        ac.reference = reference(ac)
        case = [PolarCase("p", [0.0, 4.0, 8.0], 12.0, viscous=False)]
        nps = []
        for engine in (Lattice(), Lattice(24, 6, fin_strips=6)):
            points = engine.run(ac, Air(), case, "")["p"].points
            nps.append(ac.reference.percent_mac(neutral_point(points, ac.reference, ac.mass.cg[0])))
        self.assertAlmostEqual(nps[0], nps[1], delta=0.3)
        self.assertAlmostEqual(nps[0], 34.1, delta=0.5)


@unittest.skipUnless(os.path.isdir(SWEEP), "the sweep's recording is not there (recordings/flying-wing-sweep)")
class AgainstTheTunnelsBodies(unittest.TestCase):
    def test_each_bodys_lift(self):
        """The wind tunnel (the whole part, OpenFOAM) keeps the forces on
        each body. Between 0 and 4 degrees at 12 m/s its winglets lift
        0.027 N a degree each and its wing outside the pod with the
        elevons 1.033 N; the lattice's winglets and its wing outside the
        pod's 54 mm half width lift the same within 3%. The winglets' pull
        inboard is 18% stronger here (0.047 N a degree against 0.039).
        Inside the pod's width the lattice's wing lifts 0.167 N a degree,
        where the tunnel's pod and canopy lift 0.142: the pod is where
        the two differ."""
        tunnel = {}
        for path in sorted(glob.glob(os.path.join(SWEEP, "angle-*", "results.json"))):
            with open(path, encoding="utf-8") as f:
                d = json.load(f)
            tunnel[d["setup"]["angle"]] = {b["body"]: b for b in d["by_body"]}

        def tunnel_slope(body, attr, outboard=1.0):
            return outboard * (tunnel[4.0][body][attr] - tunnel[0.0][body][attr]) / 4.0

        ac = showcase_aircraft(winglets=True)
        ref = reference(ac)
        lat = Lattice()
        L = lat._lattice(ac, {})
        rho_v2 = Air().density * 12.0 ** 2  # the lattice's forces are per unit rho V^2
        parts = {}
        for a in (0.0, 4.0):
            _, _, forces = lat._coefficients(L, ref, ac.mass.cg, a)
            _, _, zs = _axes(a)
            sums = {"winglet": [0.0, 0.0], "outer": [0.0, 0.0], "inner": [0.0, 0.0]}
            for st, f in zip(L.strips, forces):
                lift = -(f[0] * zs[0] + f[1] * zs[1] + f[2] * zs[2]) * rho_v2
                if st.wing == "Winglets":
                    k, out = "winglet", (1.0 if st.y > 0 else -1.0) * f[1] * rho_v2
                else:
                    k, out = ("inner" if abs(st.y) < 0.054 else "outer"), 0.0
                sums[k][0] += lift
                sums[k][1] += out
            parts[a] = sums

        def ours(k, i):
            return (parts[4.0][k][i] - parts[0.0][k][i]) / 4.0

        # named from the pilot's seat: the part's
        # "Winglet R" on its -X, the aircraft's right
        for body, outboard in (("Winglet L", 1.0), ("Winglet R", -1.0)):
            self.assertAlmostEqual(ours("winglet", 0) / 2.0, tunnel_slope(body, "lift"), delta=0.03 * 0.027)
            side = tunnel_slope(body, "side", outboard)
            self.assertLess(side, 0.0)  # pulled inboard as the lift grows
            self.assertAlmostEqual(ours("winglet", 1) / 2.0, side, delta=0.25 * abs(side))
        wing = tunnel_slope("Wing", "lift") + tunnel_slope("Elevon R", "lift") + tunnel_slope("Elevon L", "lift")
        self.assertAlmostEqual(ours("outer", 0), wing, delta=0.03 * wing)
        pod = tunnel_slope("Pod", "lift") + tunnel_slope("Canopy", "lift")
        self.assertGreater(ours("inner", 0), pod)  # the pod lifts less than the wing it hides


class Files(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.ac = showcase_aircraft(winglets=True)
        self.ac.reference = reference(self.ac)

    def test_avl_a_surface_per_winglet(self):
        """AVL: a SURFACE per winglet, in the wing's COMPONENT (they share
        the tip's edge); the right one out from the tip through the curl
        to its top, the left one back from its top (AVL's upper side is x
        cross the way the sections run: inboard on both); at least two
        strips between any two sections; the wing's profile drag where
        the winglets have none of their own."""
        folder = os.path.join(self.tmp.name, "a")
        _, names = avl_case(StabilityCase("s", section_drag=DRAG), self.ac, Air(), folder)
        self.assertEqual(names, ["Wing", "Wing", "Winglets", "Winglets"])
        with open(os.path.join(folder, "aircraft.avl"), encoding="utf-8") as f:
            text = f.read()
        found = surfaces(text)
        self.assertEqual([t for t, _, _ in found], ["Wing", "Wing left", "Winglets", "Winglets left"])
        for _, _, head in found:
            self.assertEqual(head[1:], ["COMPONENT", "1"])
        (_, right, _), (_, left, _) = found[2], found[3]
        les = [s["numbers"][:4] for s in right]
        for got, want in zip(les, ([0.1451, 0.45, 0.0236, 0.115], [0.1731, 0.48, 0.0536, 0.092],  # tip, curl
                                   [0.2351, 0.492, 0.1286, 0.05175])):  # and top
            for a, b in zip(got, want):
                self.assertAlmostEqual(a, b, delta=1e-4)
        self.assertEqual([s["numbers"][:4] for s in left], [[n[0], -n[1], n[2], n[3]] for n in reversed(les)])
        for s in right[:-1]:
            self.assertGreaterEqual(s["numbers"][5], 2)
        self.assertEqual(right[1]["cdcl"], [-2.0, 0.0097, 0.0, 0.0097, 2.0, 0.0097])

    def test_flow5_the_winglets_are_more_of_the_wing(self):
        """flow5: one MAINWING, mirrored, its sections on from the tip:
        the curl's panel at 45 degrees of dihedral, the top's at 80.9,
        span positions along the wing; the winglets' thinner foils."""
        folder = os.path.join(self.tmp.name, "f")
        flow5_case(PolarCase("p", [0.0], 12.0), self.ac, Air(), folder)
        plane = ET.parse(os.path.join(folder, "plane.xml")).getroot()
        wings = [c for c in plane.find("Plane") if c.tag == "wing"]
        self.assertEqual(len(wings), 1)
        sections = list(wings[0].find("Sections"))
        self.assertEqual(len(sections), 8)  # root, the elevons' ends, tip, curl, top

        def get(s, name):
            return next(c for c in s if c.tag.lower() == name.lower()).text

        dihedral = [float(get(s, "Dihedral")) for s in sections]
        self.assertAlmostEqual(dihedral[5], 45.0, places=6)  # tip to curl: 30 out, 30 up
        self.assertAlmostEqual(dihedral[6], math.degrees(math.atan2(75.0, 12.0)), places=6)
        span = [float(get(s, "y_position")) for s in sections]
        self.assertAlmostEqual(span[6] - span[5], math.hypot(0.03, 0.03), places=6)
        self.assertAlmostEqual(span[7] - span[6], math.hypot(0.012, 0.075), places=6)
        foils = [get(s, "Right_Side_FoilName") for s in sections]
        self.assertEqual(len(set(foils[5:])), 3)  # the tip's, 0.9 and 0.8 as thick
        self.assertEqual(get(wings[0], "symmetric"), "true")

    def test_flow5_free_fins(self):
        """A fin on the plane of symmetry and a pair of fins not joined to
        anything: a FIN each, turned upright (Rx -90); flow5's FIN has its
        upper side to +y, so the right fin's and the middle one's foils
        go upside down, the left one's not; a lean out shows as a
        dihedral of 90 less the part's, signed."""
        foil = naca4("4412")
        wing = Wing("Wing", [Station((0, 0, 0), 0.2, 0, naca4("0012")), Station((0, 0.6, 0), 0.2, 0, naca4("0012"))])
        centre = Wing("Fin", [Station((0.5, 0.0, 0.02), 0.15, 0, foil, 90), Station((0.55, 0.0, 0.2), 0.1, 0, foil, 90)],
                      False, "fin")
        twins = Wing("Twins", [Station((0.4, 0.3, 0.02), 0.12, 0, foil, 90),
                               Station((0.44, 0.33, 0.17), 0.08, 0, foil, 90)], True, "fin")
        ac = Aircraft("fins", [wing, centre, twins], mass=MassProperties(1.0, (0.05, 0, 0)))
        ac.reference = reference(ac)
        folder = os.path.join(self.tmp.name, "fins")
        flow5_case(PolarCase("p", [0.0], 12.0), ac, Air(), folder)
        plane = ET.parse(os.path.join(folder, "plane.xml")).getroot()
        wings = {next(c for c in w if c.tag == "Name").text: w for w in plane.find("Plane") if w.tag == "wing"}
        self.assertEqual(sorted(wings), ["Fin", "Twins", "Twins left", "Wing"])

        def get(w, name):
            return next(c for c in w if c.tag.lower() == name.lower()).text

        def camber(w):
            name = get(list(w.find("Sections"))[0], "Right_Side_FoilName")
            with open(os.path.join(folder, name + ".dat")) as f:
                pts = [tuple(map(float, l.split())) for l in f.read().splitlines()[1:]]
            from flight.model import Airfoil

            return camber_line(Airfoil(name, pts), 0.4)

        for name in ("Fin", "Twins", "Twins left"):
            self.assertEqual(get(wings[name], "Type"), "FIN")
            self.assertEqual(get(wings[name], "Rx_angle"), "-90")
            self.assertEqual(get(wings[name], "symmetric"), "false")
        self.assertLess(camber(wings["Fin"]), -0.03)
        self.assertLess(camber(wings["Twins"]), -0.03)
        self.assertGreater(camber(wings["Twins left"]), 0.03)
        lean = math.degrees(math.atan2(0.15, 0.03))
        self.assertAlmostEqual(float(get(list(wings["Twins"].find("Sections"))[0], "Dihedral")), 90.0 - lean, places=6)
        self.assertAlmostEqual(float(get(list(wings["Twins left"].find("Sections"))[0], "Dihedral")), lean - 90.0, places=6)
        self.assertEqual(get(wings["Twins left"], "Position").replace(" ", ""), "0.4,-0.3,0.02")
        self.assertEqual([r for _, r, _, _ in flow5_wings(configure(ac))], ["wing", "fin", "fin", "left fin"])

    def test_flow5_strips_where_they_are(self):
        """flow5 gives each strip's span position along the wing (its
        "y(m)", negative on the left): placed back at their y and z, the
        ones out past the wing's tip are the winglets'."""
        semispan = 0.45 / math.cos(math.radians(3.0))
        positions = [-0.55, -0.47, -0.2, 0.2, 0.44, 0.47, 0.50, 0.55]
        flow5_loads = [SpanLoad(positions, [1e5] * 8, [0.3] * 8, [0.0] * 8, [0.01] * 8, wing="Wing")]
        placed = {s.wing: s for s in place_loads(flow5_loads, self.ac)}
        self.assertEqual(sorted(placed), ["Wing", "Winglets"])
        wing, winglets = placed["Wing"], placed["Winglets"]
        self.assertEqual(len(wing.y), 3)
        self.assertEqual(len(winglets.y), 5)
        self.assertAlmostEqual(wing.y[0], -0.2 * math.cos(math.radians(3.0)), places=6)
        self.assertAlmostEqual(wing.z[2], 0.44 * math.sin(math.radians(3.0)), places=6)
        for y, z, s in zip(winglets.y, winglets.z, (-0.55, -0.47, 0.47, 0.50, 0.55)):
            self.assertGreater(abs(y), 0.45)
            self.assertLess(abs(y), 0.4921)
            self.assertGreater(z, 0.0236)
            self.assertEqual(math.copysign(1.0, y), math.copysign(1.0, s))
        # out along the curl: 45 degrees, so as much up as out
        k = winglets.y.index(next(y for y in winglets.y if y > 0))
        self.assertAlmostEqual(winglets.y[k] - 0.45, winglets.z[k] - 0.0236, delta=1e-4)
        self.assertGreater(semispan, 0.45)


@unittest.skipIf(FOUND_AVL is None and FLOW5 is None, "neither AVL nor flow5 is installed")
class RealEngines(unittest.TestCase):
    """AVL and flow5 themselves, each test skipped, saying so, when its
    engine is missing. flow5 runs two at a time (its own rule)."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="cad-flight-")
        self.addCleanup(self.tmp.cleanup)

    def need(self, engine, reason):
        if engine is None:
            self.skipTest(reason)

    def test_avl_the_showcase_with_its_winglets(self):
        """AVL with the app's file: the hand-made model's numbers
        (neutral point 34.9%, elevons 8.9 degrees up,
        a stable Dutch roll, a neutral spiral), every derivative as
        recorded in AVL_WINGLETS within 2%, and the same at Careful."""
        self.need(FOUND_AVL, NO_AVL)
        from flight.model import Trim
        from flight.modes import flight_modes

        ac = showcase_aircraft(winglets=True)
        ac.reference = reference(ac)
        for detail in ("quick", "careful"):
            st = FOUND_AVL.run(ac, Air(), [StabilityCase("s", {}, True, detail, DRAG, 12.0)], self.tmp.name)["s"]
            self.assertEqual(st.error, "")
            self.assertAlmostEqual(ac.reference.percent_mac(st.neutral_point), AVL_WINGLETS_NP, delta=0.2)
            self.assertAlmostEqual(st.trim.alpha, AVL_WINGLETS_TRIM[0], delta=0.1)
            self.assertAlmostEqual(st.trim.pitch, AVL_WINGLETS_TRIM[1], delta=0.2)
            for k, want in AVL_WINGLETS.items():
                self.assertAlmostEqual(st.derivatives[k], want, delta=max(0.02 * abs(want), 0.004), msg=k)
        trim = Trim(st.trim.alpha, st.trim.speed, st.trim.CL, 0.03, st.trim.pitch)
        modes = {m.name: m for m in flight_modes(st.derivatives, ac.mass, ac.reference, Air(), trim)}
        self.assertLess(modes["dutch roll"].real, -0.2)
        self.assertAlmostEqual(modes["dutch roll"].imag, 6.6, delta=0.2)
        self.assertLess(abs(modes["spiral"].real), 0.02)

    def test_avl_the_winglets_where_they_are(self):
        """AVL's own strips (its FS file): on both winglets the strips'
        leading edges lie on the lines from the tip through the curl to
        the top, and at 4 degrees every strip's lift coefficient is
        positive: their upper sides, which AVL takes from the order of
        the sections, are inboard on both."""
        self.need(FOUND_AVL, NO_AVL)
        ac = showcase_aircraft(winglets=True)
        ac.reference = reference(ac)
        r = FOUND_AVL.run(ac, Air(), [PolarCase("p", [4.0], 12.0, viscous=False)], self.tmp.name)["p"]
        loads = next(s for s in r.span_loads[4.0] if s.wing == "Winglets")
        self.assertGreater(len(loads.y), 8)
        wing, winglets = configure(ac)
        for y, z, cl in zip(loads.y, loads.z, loads.cl):
            stations = winglets.right if y > 0 else winglets.left
            # on one of the two leading-edge lines (y, z) of the winglet
            gaps = []
            for a, b in zip(stations, stations[1:]):
                (_, ay, az), (_, by, bz) = a.leading_edge, b.leading_edge
                t = ((y - ay) * (by - ay) + (z - az) * (bz - az)) / ((by - ay) ** 2 + (bz - az) ** 2)
                if -1e-6 <= t <= 1 + 1e-6:
                    gaps.append(math.hypot(y - ay - t * (by - ay), z - az - t * (bz - az)))
            self.assertLess(min(gaps), 0.001)
            self.assertGreater(cl, 0.0)

    def test_avl_an_upright_fin_against_theory(self):
        """The isolated elliptic fin in AVL: its side force per radian of
        sideslip is the flat wing's lift slope (within 1%) and under
        Helmbold's, within 4%."""
        self.need(FOUND_AVL, NO_AVL)
        flat = elliptic_wing(4.0, stations=16)
        flat.reference = reference(flat)
        r = FOUND_AVL.run(flat, Air(), [PolarCase("p", [0.0, 4.0], 12.0, viscous=False)], self.tmp.name)["p"]
        lift_slope = (r.points[1].CL - r.points[0].CL) / math.radians(4.0)
        fin = upright(elliptic_wing(4.0, stations=16))
        cases = [PolarCase(k, [0.0], 12.0, beta=b, viscous=False) for k, b in (("+", 2.0), ("-", -2.0))]
        out = FOUND_AVL.run(fin, Air(), cases, self.tmp.name)
        cy_b = (out["+"].points[0].CY - out["-"].points[0].CY) / math.radians(4.0)
        self.assertAlmostEqual(-cy_b, lift_slope, delta=0.01 * lift_slope)
        helmbold = 2 * math.pi * 4 / (2 + math.sqrt(20))
        self.assertLess(-cy_b, helmbold)
        self.assertGreater(-cy_b, 0.96 * helmbold)

    def test_flow5_builds_the_winglets(self):
        """flow5's panels, exported as STL: on both halves the winglets'
        leading and trailing edges at the tip, the curl and the top where
        the stations put them (0.5 mm), each section's foil mitred between
        its two panels (24 degrees at the tip, between the wing's 3 and
        the curl's 45; 63 at the curl; 81 at the top), its upper side
        inboard."""
        self.need(FLOW5, NO_FLOW5_REASON)
        from test_flight_flow5_real import read_stl

        ac = showcase_aircraft(winglets=True)
        ac.reference = reference(ac)
        folder = os.path.join(self.tmp.name, "mesh")
        script = flow5_case(PolarCase("m", [4.0], 12.0, viscous=False), ac, Air(), folder, export_mesh=True)
        argv, _ = FLOW5.command(script, folder)
        subprocess.run(argv, cwd=folder, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=180)
        pts = read_stl(os.path.join(folder, "out", "run", "STL", "plane.stl"))
        vertices = set((round(p[0], 5), round(p[1], 5), round(p[2], 5)) for p in pts)
        wing, winglets = configure(ac)
        for stations in (winglets.right, winglets.left):
            for st, mitre in zip(stations, (24.0, 63.0, 80.9)):
                le, c = st.leading_edge, st.chord
                row = [v for v in vertices if le[0] - 1e-3 <= v[0] <= le[0] + c + 1e-3
                       and math.hypot(v[1] - le[1], v[2] - le[2]) < 0.006]
                lead = min(row, key=lambda v: v[0])
                trail = max(row, key=lambda v: v[0])
                for got, want in zip(lead, le):
                    self.assertAlmostEqual(got, want, delta=0.0005)
                self.assertAlmostEqual(trail[0], le[0] + c, delta=0.0005)
                # the thickest point: off the chord line, towards the upper side
                far = max(row, key=lambda v: math.hypot(v[1] - le[1], v[2] - le[2]))
                inboard = -math.copysign(1.0, le[1]) * (far[1] - le[1])
                self.assertAlmostEqual(math.degrees(math.atan2(inboard, far[2] - le[2])), mitre, delta=1.0)

    def test_the_engines_agree_with_the_winglets(self):
        """flow5, AVL and the lattice on the showcase with its winglets,
        whichever are here, each alone: the neutral points (from the same
        sweep at one speed, 0 to 8 degrees, controls neutral) within 1% of
        the mean chord of each other and the lift slopes within 2.5%; and
        flow5's span loads give the winglets their own strips, out past
        the tip and up to the top. On the wing alone they agree within 0.9%
        of the chord and 2%; the winglets add 6% of the
        chord to every one of them."""
        engines = [Lattice()] + [e for e in (FOUND_AVL, FLOW5) if e is not None]
        if len(engines) < 2:
            self.skipTest("only the lattice is here")
        nps, slopes = {}, {}
        for e in engines:
            for winglets in (False, True):
                ac = showcase_aircraft(winglets=winglets)
                request = Request(alphas=[0.0, 4.0, 8.0], level=False, speed=12.0, viscous=False, stability=False)
                r = analyse(e, ac, request, tempfile.mkdtemp(dir=self.tmp.name))
                key = (e.name, winglets)
                nps[key] = r.reference.percent_mac(r.neutral_point)
                pts = {p.alpha: p for p in r.polar}
                slopes[key] = (pts[4.0].CL - pts[0.0].CL) / math.radians(4.0)
        names = [e.name for e in engines]
        for a in names:
            self.assertAlmostEqual(nps[(a, True)] - nps[(a, False)], 6.2, delta=0.8, msg=a)
            for b in names:
                self.assertAlmostEqual(nps[(a, True)], nps[(b, True)], delta=1.0, msg=(a, b))
                self.assertAlmostEqual(slopes[(a, True)], slopes[(b, True)], delta=0.025 * slopes[(b, True)])
        if FLOW5 is not None:
            r = FLOW5.run(showcase_aircraft(winglets=True), Air(), [PolarCase("p", [4.0], 12.0, viscous=False)],
                          tempfile.mkdtemp(dir=self.tmp.name))["p"]
            placed = {s.wing: s for s in r.span_loads[4.0]}
            self.assertEqual(sorted(placed), ["Wing", "Winglets"])
            w = placed["Winglets"]
            self.assertGreater(min(abs(y) for y in w.y), 0.45)
            self.assertLess(max(abs(y) for y in w.y), 0.4921)
            self.assertGreater(max(w.z), 0.11)


if __name__ == "__main__":
    unittest.main()
