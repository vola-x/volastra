"""Saving and loading results."""

from __future__ import annotations

import json
import os
import tempfile
import unittest
from array import array

import helpers  # noqa: F401

from flow import store
from flow.results import Results, Slice, Streamline, Surface


def sample_results() -> Results:
    return Results(
        setup={"speed": 20.0, "direction": "+y", "fluid": "air", "ground": True, "mesh": "coarse",
               "ref_area": 0.01, "ref_length": 0.1},
        coefficients={"Cd": 1.1, "Cl": -0.02, "Cs": 0.003},
        forces={"drag": 2.7, "lift": -0.05, "side": 0.007},
        reynolds=133333.3,
        cells=128731,
        iterations=402,
        converged=True,
        elapsed=95.5,
        window=100,
        history={"iteration": [1, 2, 3], "Cd": [1.2, 1.1, 1.0], "Cl": [0.0, 0.1, 0.0], "Cs": [0.0, 0.0, 0.0]},
        residuals={"iteration": [1, 2], "Ux": [1.0, 0.5], "Uy": [1.0, float("nan")], "Uz": [1.0, 0.5],
                   "p": [1.0, 0.1], "k": [1.0, 0.2], "omega": [0.1, float("inf")]},
        by_body=[{"body": "Wing", "drag": 1.0, "lift": 2.0, "side": 0.0}],
        tunnel={"min": [-1.0, -2.0, -3.0], "max": [4.0, 5.0, 6.0]},
        flow_axis=[0.0, 1.0, 0.0],
        lateral_axis=[1.0, 0.0, 0.0],
        surface=Surface(array("f", [0, 1, 2, 3, 4, 5]), array("f", [0.5, -1.25])),
        slices=[
            Slice(-4.9, array("f", [0, 0, 0, 1, 0, 0, 0, 0, 1]), array("I", [0, 1, 2]), array("f", [1, 2, 3])),
            Slice(4.9, array("f", [0, 0, 0, 1, 0, 0, 0, 0, 1, 1, 0, 1]), array("I", [0, 1, 2, 1, 3, 2]),
                  array("f", [4, 5, 6, 7])),
        ],
        streamlines=[
            Streamline(array("f", [0, 0, 0, 1, 1, 1]), array("f", [20, 19])),
            Streamline(array("f", [5, 5, 5, 6, 6, 6, 7, 7, 7]), array("f", [18, 17, 16])),
        ],
        engine={"openfoam": "v2606", "processors": 8},
    )


class Store(unittest.TestCase):
    def test_round_trip(self):
        r = sample_results()
        with tempfile.TemporaryDirectory() as d:
            store.save(r, d)
            back = store.load(d)
            with open(os.path.join(d, "results.json")) as f:
                raw = json.load(f)
        self.assertEqual(back.coefficients, r.coefficients)
        self.assertEqual(back.forces, r.forces)
        self.assertEqual(back.setup, r.setup)
        self.assertEqual(back.by_body, r.by_body)
        self.assertEqual(back.tunnel, r.tunnel)
        self.assertEqual(back.history, r.history)
        self.assertEqual((back.cells, back.iterations, back.converged, back.window), (128731, 402, True, 100))
        self.assertEqual(list(back.surface.positions), list(r.surface.positions))
        self.assertEqual(list(back.surface.cp), list(r.surface.cp))
        self.assertEqual(len(back.slices), 2)
        for a, b in zip(r.slices, back.slices):
            self.assertEqual(a.offset, b.offset)
            self.assertEqual(list(a.positions), list(b.positions))
            self.assertEqual(list(a.triangles), list(b.triangles))
            self.assertEqual(list(a.speed), list(b.speed))
        self.assertEqual([list(s.speed) for s in back.streamlines], [[20, 19], [18, 17, 16]])
        self.assertEqual(list(back.streamlines[1].positions), [5, 5, 5, 6, 6, 6, 7, 7, 7])
        # JSON has no NaN: a diverged residual is saved as null
        self.assertIsNone(raw["residuals"]["Uy"][1])
        self.assertIsNone(raw["residuals"]["omega"][1])

    def test_binary_files_are_little_endian(self):
        r = sample_results()
        with tempfile.TemporaryDirectory() as d:
            store.save(r, d)
            with open(os.path.join(d, "surface.cp.f32"), "rb") as f:
                raw = f.read()
        self.assertEqual(raw, b"\x00\x00\x00\x3f\x00\x00\xa0\xbf")  # 0.5, -1.25

    def test_empty_results(self):
        with tempfile.TemporaryDirectory() as d:
            store.save(Results(), d)
            back = store.load(d)
        self.assertEqual(back.slices, [])
        self.assertEqual(back.surface.count, 0)


if __name__ == "__main__":
    unittest.main()
