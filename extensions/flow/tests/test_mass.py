"""The part's weight from the app (``mass.py``):
An example of ``part.mass`` parses, and ``fetch`` asks over
the real wire (two ``wire.Peer`` ends on pipes, one playing the host)."""

from __future__ import annotations

import os
import threading
import unittest

import helpers  # noqa: F401

import mass
import wire

# an example of part.mass
DOCUMENTED = {
    "revision": 3,
    "bodies": [
        {"id": "Loft001", "name": "Wing", "kind": "solid", "material": "PLA",
         "density": 1240.0, "volume": 412000.0, "area": 96500.0, "mass": 0.51088,
         "centre": [0.0, 112.0, 18.0],
         "inertia": [[0.0021, 0.0, 0.0], [0.0, 0.0193, 0.0], [0.0, 0.0, 0.0212]],
         "note": None},
        {"id": "Pad", "name": "Battery", "kind": "solid", "material": None,
         "density": None, "volume": 98000.0, "area": 13300.0, "mass": None,
         "centre": [0.0, 60.0, 10.0], "inertia": None,
         "note": "Battery has no material"},
        {"id": "Loft002", "name": "Skin", "kind": "surface", "material": None,
         "density": None, "volume": None, "area": 41000.0, "mass": None,
         "centre": [0.0, 110.0, 20.0], "inertia": None,
         "note": "Skin is a surface: it has no thickness, so no mass"},
    ],
    "mass": 0.51088, "centre": [0.0, 112.0, 18.0],
    "inertia": [[0.0021, 0.0, 0.0], [0.0, 0.0193, 0.0], [0.0, 0.0, 0.0212]],
    "unweighed": ["Pad"],
}


class MassTests(unittest.TestCase):
    def test_the_documented_answer_parses(self):
        m = mass.parse(DOCUMENTED)
        self.assertEqual(m.revision, 3)
        wing = m.body("Loft001")
        self.assertEqual((wing.material, wing.density, wing.mass), ("PLA", 1240.0, 0.51088))
        self.assertEqual(wing.inertia[2][2], 0.0212)
        battery = m.body("Pad")
        self.assertIsNone(battery.mass)
        self.assertEqual(battery.note, "Battery has no material")
        self.assertEqual(m.body("Loft002").kind, "surface")
        self.assertEqual(m.unweighed, ["Pad"])
        self.assertEqual(m.centre, [0.0, 112.0, 18.0])
        self.assertIsNone(m.body("nothing"))
        # nothing weighs: no centre of gravity, no inertia
        empty = mass.parse({"revision": 1, "bodies": [], "mass": 0.0, "centre": None,
                            "inertia": None, "unweighed": []})
        self.assertEqual((empty.mass, empty.centre, empty.inertia), (0.0, None, None))

    def test_fetch_asks_the_host_over_the_wire(self):
        to_ext_r, to_ext_w = os.pipe()
        to_host_r, to_host_w = os.pipe()
        ext = wire.Peer(to_ext_r, to_host_w)
        host = wire.Peer(to_host_r, to_ext_w)
        asked = []

        def answer(method, params):
            asked.append((method, params))
            if method != "part.mass":
                raise wire.RpcError("The app does not know `%s`" % method, -32601)
            return DOCUMENTED

        ext.start_reader()
        host.start_reader()
        serving = threading.Thread(target=host.serve, args=(answer,), daemon=True)
        serving.start()
        try:
            got = mass.fetch(ext, 7, bodies=["Loft001", "Pad"])
            self.assertEqual(asked, [("part.mass", {"session": 7, "bodies": ["Loft001", "Pad"]})])
            self.assertEqual(got.mass, 0.51088)
            self.assertEqual(got.body("Pad").note, "Battery has no material")
            mass.fetch(ext, 7)
            self.assertEqual(asked[-1][1], {"session": 7, "bodies": None}, "every body")
        finally:
            for fd in (to_ext_w, to_host_w):
                os.close(fd)
            serving.join(timeout=5)
            for fd in (to_ext_r, to_host_r):
                os.close(fd)


if __name__ == "__main__":
    unittest.main()
