"""Wing Geometry (``flight_geometry``): the wing as the
engines flew it, kept in a report and drawn on the part, with what Flow
changed of its shape for them: the showcase as it is, a sheet wing whose
nose, pointed tip and plate fins flow5 gets changed, and a wing whose
cuts cross a servo bay."""

from __future__ import annotations

import json
import unittest

import flight_helpers
from flight_helpers import showcase_aircraft
from test_flight_real_geometry import sheet_wing

import aircraft
import flight_geometry
from flight.model import Air
from flight.planform import aircraft_to_part, configure
from flight.sections import naca4


class AsFlown(unittest.TestCase):
    def test_the_showcase_as_its_engines_fly_it(self):
        ac = showcase_aircraft(winglets=True)
        g = json.loads(json.dumps(flight_geometry.flown(ac, [], "flow5", Air())))
        self.assertLess(len(json.dumps(g)), 20000, "small: it is kept in the part's file")
        self.assertEqual(g["changed"], [])
        self.assertFalse(g["noses"], "the showcase's noses are round")
        self.assertEqual(flight_geometry.notes(g), [])
        wings = configure(ac, {})
        self.assertEqual([w["name"] for w in g["wings"]], [w.name for w in wings])
        self.assertEqual([len(w["stations"]) for w in g["wings"]], [len(w.right) for w in wings],
                         "every station the engines get, the elevons' ends among them")
        d = flight_geometry.drawn(g, "+y", 0.25)
        self.assertEqual(len(d["sections"]), 2 * sum(len(w.right) for w in wings), "both halves")
        self.assertEqual(d["changed"], [])
        self.assertEqual(d["marks"], [])
        self.assertEqual(d["stations"], len(wings[0].right))
        for line in d["sections"]:
            self.assertEqual(line[0], line[-1], "closed")
        # in the part's frame (mm), the root offset put back
        root = wings[0].right[0].leading_edge
        at = aircraft_to_part((root[0], root[1] + 0.25, root[2]), "+y")
        self.assertTrue(any(all(abs(a - b) < 0.05 for a, b in zip(line[0], at)) for line in d["edges"]))

    def test_a_sheet_wing_as_flow5_gets_it(self):
        ac = sheet_wing()
        g = flight_geometry.flown(ac, [], "flow5", Air())
        self.assertTrue(g["noses"])
        whats = sorted(c["what"] for c in g["changed"])
        self.assertEqual(whats, ["plate", "plate", "tip"])
        self.assertEqual([w["name"] for w in g["wings"] if w["left_out"]], ["Fins above", "Fins below"])
        tip = next(c for c in g["changed"] if c["what"] == "tip")
        self.assertEqual(tip["label"], "flow5 analyses the tip up to here")
        self.assertTrue(tip["mirror"])
        main = g["wings"][0]["stations"]
        self.assertGreater(main[-1][3], 0.03, "flow5's wing ends where XFoil settles its chord")
        notes = flight_geometry.notes(g)
        self.assertEqual(len(notes), 3, notes)
        self.assertIn("rounded", notes[0])
        self.assertIn("Pointed tip", notes[1])
        self.assertIn("Plate fins", notes[2])
        d = flight_geometry.drawn(g, "+y", 0.0)
        fins = sum(len(w["stations"]) * (2 if w["mirror"] else 1) for w in g["wings"] if w["left_out"])
        self.assertEqual(len(d["changed"]), fins + 2, "the plates' sections and the tip both sides")
        self.assertEqual(sorted(m["label"] for m in d["marks"]),
                         ["Left out of flow5's drag", "Left out of flow5's drag", ("flow5 analyses the tip up to here")])
        # the app's own estimate flies it whole
        own = flight_geometry.flown(ac, [], "lattice", Air())
        self.assertEqual(own["changed"], [])
        self.assertFalse(own["noses"])
        self.assertAlmostEqual(own["wings"][0]["stations"][-1][3], 0.002, places=5)

    def test_an_opening_read_across_is_drawn(self):
        foil = naca4("2412", 81)
        stations = []
        for i in range(-10, 11):
            y = 0.05 * i
            bay = [("upper", 0.5, 0.6, 0.1)] if 0.15 <= abs(y) <= 0.2 else []
            if 0.35 <= abs(y) <= 0.4:
                bay = [("upper", 0.82, 0.86, 2.0)]  # a horn's mount
            ring = [(-0.1 + 0.2 * u, y, 0.2 * v) for u, v in flight_helpers.pocketed(foil, bay)]
            stations.append({"at": y * 1000.0, "outlines": [
                {"body": "W", "closed": True, "points": [aircraft.aircraft_to_part(p, "+y") for p in ring]}]})
        result = {"span": aircraft.span_direction("+y"), "extent": [-500.0, 500.0], "stations": stations}
        ac, pf = aircraft.build(result, "+y", ["W"], [], {}, {"W": "Wing"}, None)
        self.assertEqual(len(pf.openings), 8, "both halves")
        self.assertEqual(sorted({o[4] for o in pf.openings}), ["bump", "opening"])
        self.assertEqual(len(pf.notes), 2, pf.notes)
        g = flight_geometry.flown(ac, pf.openings, "lattice", Air())
        bumps = [c for c in g["changed"] if c["what"] == "bump"]
        self.assertEqual([c["label"] for c in bumps].count("Bump ignored"), 1)
        openings = [c for c in g["changed"] if c["what"] == "opening"]
        self.assertEqual(len(openings), 4)
        self.assertEqual([c["label"] for c in openings].count("Opening bridged"), 1, "one label")
        for c in openings:
            (line,) = c["lines"]
            xs = [p[0] for p in line]
            self.assertAlmostEqual(min(xs), -0.1 + 0.2 * 0.5, delta=0.003)
            self.assertAlmostEqual(max(xs), -0.1 + 0.2 * 0.6, delta=0.003)
            self.assertTrue(all(p[2] > 0.005 for p in line), "on the top skin, not the bay's floor")
        notes = flight_geometry.notes(g)
        self.assertEqual(notes[0], "Openings in the skin are treated as closed")
        self.assertTrue(notes[1].startswith("Details that stand out of the skin"))
        d = flight_geometry.drawn(g, "+y", 0.0)
        self.assertEqual(len(d["changed"]), 8)
        self.assertEqual([m["label"] for m in d["marks"]], ["Opening bridged", "Bump ignored"])

    def test_a_report_from_before_has_none(self):
        self.assertIsNone(flight_geometry.drawn({}, "+y", 0.0))
        self.assertIsNone(flight_geometry.drawn(None, "+y", 0.0))  # type: ignore[arg-type]
        self.assertEqual(flight_geometry.notes({}), [])


if __name__ == "__main__":
    unittest.main()
