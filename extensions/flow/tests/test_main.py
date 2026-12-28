"""The extension as the app sees it: ``main.py`` run as a process and
spoken to over its stdio as the host does (protocol 2). A 10 mm cube is the part (the mock kernel's); in replay mode a run
plays the cube's recording, so no OpenFOAM is needed.

Checks: hello; a Flow tab opens with a General simulation and its Wind
Tunnel, as a tree with the bar's tabs; the verbs (select, new, add,
rename, delete, run, stop) change the tree and are refused in plain
words when they cannot; settings go to the node they belong to; a run
shows in its row, the pill and the right pane, ends with a report under
its analysis, selected, with its data in the view; runs wait their turn;
first Flow Studies open as General simulations with their run as a
report; a Flight simulation weighs the part (``part.mass``); streamlines
follow their seeds; the process exits when its stdin closes.
"""

from __future__ import annotations

import json
import os
import queue
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from array import array

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
CUBE_RECORDING = os.path.join(ROOT, "recordings", "cube-10mm")
LEN = struct.Struct("<I")


def cube():
    """The mock kernel's cube: 10 mm, centred, 12 triangles, 24 points."""
    h = 5.0
    faces = [
        [(-h, -h, -h), (-h, -h, h), (-h, h, h), (-h, h, -h)],
        [(h, -h, -h), (h, h, -h), (h, h, h), (h, -h, h)],
        [(-h, -h, -h), (h, -h, -h), (h, -h, h), (-h, -h, h)],
        [(-h, h, -h), (-h, h, h), (h, h, h), (h, h, -h)],
        [(-h, -h, -h), (-h, h, -h), (h, h, -h), (h, -h, -h)],
        [(-h, -h, h), (h, -h, h), (h, h, h), (-h, h, h)],
    ]
    pos = array("f")
    tri = array("I")
    for quad in faces:
        base = len(pos) // 3
        for p in quad:
            pos.extend(p)
        tri.extend([base, base + 1, base + 2, base, base + 2, base + 3])
    return pos, tri


MASS = {
    "revision": 1,
    "bodies": [{"id": "Pad", "name": "Boss-Extrude1", "kind": "solid", "material": "PLA",
                "density": 1240.0, "volume": 1000.0, "area": 600.0, "mass": 0.00124,
                "centre": [0.0, 1.0, 0.0], "inertia": None, "note": None}],
    "mass": 0.00124, "centre": [0.0, 1.0, 0.0], "inertia": None, "unweighed": [],
}


class Host:
    """The host's side of the wire, enough for these tests."""

    def __init__(self, data_dir):
        env = dict(os.environ)
        env["EXTENSION_REPLAY"] = "1"
        env["EXTENSION_DATA"] = data_dir
        env["EXTENSION_PROTOCOL"] = "2"
        self.p = subprocess.Popen(
            [sys.executable, "-I", os.path.join(ROOT, "main.py")],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            cwd=ROOT,
            env=env,
        )
        line = self.p.stdout.readline().decode()
        assert line.startswith("EXTENSION_READY 2"), line
        self.incoming = queue.Queue()
        threading.Thread(target=self._frames, daemon=True).start()
        self.next = 1
        self.events = []
        self.pos, self.tri = cube()
        self.body_name = "Boss-Extrude1"  # as the part names its one body now
        self.mesh_asks = 0
        self.mass = MASS
        self.mass_asks = 0

    def frame(self, header, blobs=()):
        body = json.dumps(header).encode()
        self.p.stdin.write(LEN.pack(len(body)) + body + b"".join(blobs))
        self.p.stdin.flush()

    def _frames(self):
        """Every frame as it comes, on a thread, so a wait can end."""
        try:
            while True:
                self.incoming.put(self._frame_read())
        except (struct.error, ValueError, OSError):  # the pipe closed
            self.incoming.put(None)

    def read(self, timeout=60):
        """The next frame; AssertionError where none comes in time."""
        try:
            got = self.incoming.get(timeout=max(timeout, 0.01))
        except queue.Empty:
            raise AssertionError("the extension said nothing for %d s" % timeout) from None
        if got is None:
            self.incoming.put(None)
            raise AssertionError("the extension ended")
        return got

    def _frame_read(self):
        n = LEN.unpack(self.p.stdout.read(4))[0]
        header = json.loads(self.p.stdout.read(n))
        blobs = [self.p.stdout.read(int(m["len"])) for m in header.get("attachments") or []]
        return header, blobs

    def call(self, method, params, timeout=60):
        rid = self.next
        self.next += 1
        self.frame({"type": "request", "id": rid, "method": method, "params": params})
        deadline = time.time() + timeout
        while time.time() < deadline:
            header, blobs = self.read(deadline - time.time())
            if header["type"] == "request":
                self.answer(header)
            elif header["type"] == "event":
                self.events.append((header, blobs))
            elif header.get("id") == rid:
                return header
        raise AssertionError("no answer to %s" % method)

    def answer(self, header):
        if header["method"] == "part.mass":
            self.mass_asks += 1
            self.frame({"type": "response", "id": header["id"], "result": self.mass})
            return
        assert header["method"] == "part.mesh", header
        self.mesh_asks += 1
        n = len(self.tri) // 3
        owners = array("I", [0] * n)
        metas = [
            {"name": "positions", "dtype": "f32", "shape": [len(self.pos) // 3, 3], "len": len(self.pos) * 4},
            {"name": "triangles", "dtype": "u32", "shape": [n, 3], "len": len(self.tri) * 4},
            {"name": "bodies", "dtype": "u32", "shape": [n], "len": n * 4},
        ]
        self.frame(
            {"type": "response", "id": header["id"],
             "result": {"revision": 1, "bodies": [{"id": "Pad", "name": self.body_name, "triangles": n}]},
             "attachments": metas},
            [self.pos.tobytes(), self.tri.tobytes(), owners.tobytes()],
        )

    def pump(self, until, timeout=60):
        """Reads events (answering requests) until `until(event)` holds."""
        deadline = time.time() + timeout
        while time.time() < deadline:
            for e in self.events:
                if until(e):
                    return e
            header, blobs = self.read(deadline - time.time())
            if header["type"] == "request":
                self.answer(header)
            elif header["type"] == "event":
                self.events.append((header, blobs))
        raise AssertionError("the event never came")

    def close(self):
        if not self.p.stdin.closed:
            self.p.stdin.close()
        try:
            self.p.wait(timeout=10)
        finally:
            if self.p.poll() is None:
                self.p.kill()
            self.p.stdout.close()


PART = {
    "label": "Part1",
    "revision": 1,
    "units": "mm",
    "bodies": [{"id": "Pad", "name": "Boss-Extrude1", "kind": "solid", "visible": True}],
    "bbox": [[-5, -5, -5], [5, 5, 5]],
}


def panel_controls(panel):
    """A panel's controls, a section's heading switch first (a plot's
    Pressure), its foot last."""
    if not panel:
        return []

    def of(s):
        head = [dict(s["switch"], type="switch")] if s.get("switch") else []
        return head + list(s.get("controls") or [])

    out = [c for s in panel.get("sections", []) for c in of(s)]
    out += [c for s in panel.get("advanced") or [] for c in of(s)]
    return out + list(panel.get("foot") or [])


def control(view, id_, where="settings"):
    found = [c for c in panel_controls(view.get(where)) if c.get("id") == id_]
    assert found, "no control %s in %s" % (id_, where)
    return found[0]


def nodes(view):
    """Every node of the tree, depth first."""
    out = []

    def walk(ns):
        for n in ns:
            out.append(n)
            walk(n.get("children") or [])

    walk(view["tree"]["nodes"])
    return out


def node(view, label=None, kind=None, id=None):
    found = [n for n in nodes(view) if (label is None or n["label"] == label)
             and (kind is None or n["kind"] == kind) and (id is None or n["id"] == id)]
    assert found, "no node %s %s %s" % (label, kind, id)
    return found[0]


def is_view(e):
    return e[0]["event"] == "mode.view"


class ExtensionTests(unittest.TestCase):
    def setUp(self):
        self.data = tempfile.mkdtemp(prefix="flow main ")  # a space, as Application Support
        self.host = Host(self.data)

    def tearDown(self):
        self.host.close()
        shutil.rmtree(self.data, ignore_errors=True)

    def open(self, saved=None, part=PART):
        reply = self.host.call("mode.open", {"session": 1, "mode": "flow", "part": part,
                                             "saved": saved})
        self.assertEqual(reply["type"], "response", reply)
        return reply["result"]

    def call(self, method, **params):
        params["session"] = 1
        r = self.host.call(method, params)
        self.assertEqual(r["type"], "response", r)
        return r["result"]

    def refused(self, method, **params):
        params["session"] = 1
        r = self.host.call(method, params)
        self.assertEqual(r["type"], "error", r)
        return r["error"]["message"]

    def measured(self, view=None):
        """The view once the cube's frontal area has been measured (the
        Wind Tunnel selected, whose settings say it): `view` when it
        already says it."""
        if view is not None and any(c.get("id") == "area" and c.get("placeholder")
                                    for c in panel_controls(view.get("settings"))):
            return view
        e = self.host.pump(lambda e: is_view(e) and e[0]["params"]["view"].get("settings")
                           and any(c.get("id") == "area" and c.get("placeholder")
                                   for c in panel_controls(e[0]["params"]["view"]["settings"])))
        return e[0]["params"]["view"]

    def run_to_report(self, tunnel_id):
        self.host.events.clear()
        r = self.call("mode.run", node=tunnel_id)
        done = self.host.pump(lambda e: is_view(e) and not e[0]["params"]["view"]["busy"]
                              and any(n["kind"] == "report" for n in nodes(e[0]["params"]["view"])),
                              timeout=120)
        return r, done[0]["params"]["view"]

    def test_what_cannot_be_done_is_refused_by_what_asked(self):
        """A refusal: the
        view answered carries why and what to do, naming what asked as the
        request did; once, in that answer."""
        view = self.open()
        sim = node(view, kind="simulation")
        v = self.call("mode.add", kind="flight_analysis", node=sim["id"])
        r = v["refusal"]
        self.assertEqual(r["title"], "Unable to add a Flight Analysis")
        self.assertIn("can only be added to a Flight simulation, and General Simulation 001 is a General simulation", r["reason"])
        self.assertIn("New Simulation", r["todo"])
        self.assertEqual(r["on"], {"action": "add", "args": {"kind": "flight_analysis"}}, "the bar's Add")
        self.assertEqual(len(node(v, kind="simulation").get("children") or []), 1, "nothing added")
        # a button of a panel: by its node, action and args
        v = self.call("mode.action", node=sim["id"], action="compare", args=None)
        self.assertEqual(v["refusal"]["title"], "Comparing reports is not supported yet")
        self.assertNotIn("todo", v["refusal"], "nothing honest to do but wait")
        self.assertEqual(v["refusal"]["on"], {"node": sim["id"], "action": "compare", "args": None})
        self.assertNotIn("refusal", self.call("mode.select", node=sim["id"]))
        # what is wrong with a value stays an error, for the status bar
        self.assertIn("Unknown", self.refused("mode.action", node=sim["id"], action="nothing", args=None))

    def test_hello_and_unknown_methods(self):
        hello = self.host.call("extension.hello", {"protocol": 2, "app": "test"})
        self.assertEqual(hello["result"]["name"], "Flow")
        nope = self.host.call("mode.nothing", {})
        self.assertEqual(nope["type"], "error")

    def test_a_new_tab_has_a_general_simulation_and_its_wind_tunnel(self):
        view = self.open()
        sim = node(view, kind="simulation")
        self.assertEqual(sim["label"], "General Simulation 001")
        self.assertEqual(sim["summary"], "No runs")
        self.assertTrue(sim["rename"] and sim["delete"])
        tunnel = node(view, kind="analysis")
        self.assertEqual(tunnel["label"], "Wind Tunnel")
        self.assertEqual(tunnel["summary"], "Coarse")
        self.assertEqual(tunnel["run"]["state"], "idle")
        self.assertFalse(tunnel["run"]["disabled"])
        # the simulation selected: its shared settings float in the view
        self.assertEqual(view["selected"], sim["id"])
        settings = view["settings"]
        self.assertEqual(settings["node"], sim["id"])
        self.assertEqual(settings["subtitle"], "Shared by its analyses")
        side = control(view, "side")
        self.assertEqual((side["type"], side["value"]), ("choice", "front"))
        self.assertEqual(control(view, "body:Pad")["type"], "switch")
        self.assertNotIn("pane", view)
        # the bar: a tab per kind, General showing, Water later
        bar = view["bar"]
        self.assertEqual([t["id"] for t in bar["tabs"]], ["general", "flight", "water"])
        self.assertEqual(bar["tab"], "general")
        general = bar["tabs"][0]
        self.assertEqual(general["new"]["kind"], "general")
        self.assertEqual(general["adds_to"], "General Simulation 001")
        self.assertFalse(general["add"][0]["disabled"])
        flight = bar["tabs"][1]
        self.assertTrue(flight["add"][0]["disabled"], "a Flight analysis needs a Flight simulation")
        self.assertTrue([a for a in flight["add"] if a["kind"] == "flight_analysis"][0]["disabled"])
        self.assertTrue(bar["tabs"][2]["disabled"])
        # a click on the cube takes it out of the simulation
        self.assertEqual(view["pick"], {"Pad": "Leave Boss-Extrude1 out of the simulation"})
        # the flow arrow comes upstream of the part, along +Y (air from the front)
        arrow = self.host.pump(lambda e: e[0]["event"] == "mode.layer"
                               and e[0]["params"]["layer"]["id"] == "arrow")
        layer = arrow[0]["params"]["layer"]
        self.assertGreater(layer["to"][1], layer["from"][1])
        self.assertLess(layer["to"][1], -5)
        # the Wind Tunnel selected: its own settings, simple and advanced
        view = self.call("mode.select", node=tunnel["id"])
        self.assertEqual(view["settings"]["subtitle"], "in General Simulation 001")
        self.assertEqual([s["title"] for s in view["settings"]["sections"]], ["Flow", "Mesh"])
        self.assertIn("Reference", [s["title"] for s in view["settings"]["advanced"]])
        # the streamlines are a report's display, not the run's settings: in neither level
        for gone in ("seeding", "count", "colour"):
            self.assertFalse([c for c in panel_controls(view["settings"]) if c.get("id") == gone], gone)
        self.assertNotIn("reset_seeds", json.dumps(view["settings"]))
        self.assertNotIn("Streamlines", [s["title"] for s in view["settings"]["advanced"]])
        self.assertEqual(view["settings"]["foot"][0]["label"], "Run Wind Tunnel")
        self.assertEqual(view["pick"], {}, "only a simulation takes bodies")
        view = self.measured(view)
        area = control(view, "area")["placeholder"]
        self.assertAlmostEqual(area, 100e-6, delta=2e-6)  # 100 mm², within 2%
        self.assertAlmostEqual(control(view, "length")["placeholder"], 0.010, places=6)
        self.assertGreaterEqual(self.host.mesh_asks, 1)

    def test_settings_go_to_their_node_and_bad_ones_are_refused(self):
        view = self.open()
        sim = node(view, kind="simulation")["id"]
        tunnel = node(view, kind="analysis")["id"]
        v = self.call("mode.input", node=sim, id="fluid", value="water")
        self.assertEqual(control(v, "fluid")["value"], "water")
        self.call("mode.select", node=tunnel)
        v = self.call("mode.input", node=tunnel, id="speed", value=35)
        self.assertEqual(control(v, "speed")["value"], 35)
        self.assertIn("more than 0", self.refused("mode.input", node=tunnel, id="speed", value=-2))
        v = self.call("mode.input", node=tunnel, id="area", value=0.5)
        self.assertEqual(control(v, "area")["value"], 0.5)
        v = self.call("mode.input", node=tunnel, id="area", value=None)
        self.assertIsNone(control(v, "area")["value"])
        v = self.call("mode.input", node=tunnel, id="processors", value=2)
        self.assertEqual(control(v, "processors")["value"], 2)
        self.assertIn("Unknown", self.refused("mode.input", node=tunnel, id="nope", value=1))
        # the state carries both, to be saved with the part
        s = v["state"]["simulations"][0]
        self.assertEqual(s["settings"]["fluid"], "water")
        self.assertEqual(s["analyses"][0]["settings"]["speed"], 35)
        self.assertEqual(s["analyses"][0]["settings"]["processors"], 2)

    def test_the_tree_grows_and_shrinks_by_its_verbs(self):
        self.open()
        # New Simulation: the next of its kind, selected, the bar on its tab
        view = self.call("mode.new", kind="flight")
        flight = node(view, "Flight Simulation 001")
        self.assertEqual(view["selected"], flight["id"])
        self.assertEqual(view["bar"]["tab"], "flight")
        self.assertEqual(flight["icon"], "flight")
        self.assertEqual(view["bar"]["tabs"][1]["adds_to"], "Flight Simulation 001")
        view = self.call("mode.new", kind="general")
        self.assertEqual(node(view, "General Simulation 002")["id"], view["selected"])
        self.assertIn("no", self.refused("mode.new", kind="water"))
        # Add: to the selected simulation (or the one the node is in)
        view = self.call("mode.add", kind="wind_tunnel", node=flight["id"])
        added = [n for n in node(view, "Flight Simulation 001")["children"]]
        self.assertEqual([n["label"] for n in added], ["Wind Tunnel", "Wind Tunnel 2"])
        self.assertEqual(view["selected"], added[1]["id"])
        # the Flight Analysis is greyed in the bar until it is built; under
        # the harness (replay, as here) Add takes it, so its settings can
        # be tried, its Run still greyed
        view = self.call("mode.add", kind="flight_analysis", node=flight["id"])
        fa = node(view, "Flight Analysis")
        self.assertEqual(view["selected"], fa["id"])
        self.assertTrue(fa["run"]["disabled"])
        view = self.call("mode.delete", node=fa["id"])
        # Rename
        view = self.call("mode.rename", node=flight["id"], label="  Glide   tests ")
        self.assertEqual(node(view, label="Glide tests")["id"], flight["id"])
        self.assertIn("empty", self.refused("mode.rename", node=flight["id"], label="  "))
        # Delete: the selection moves to what is beside it
        self.call("mode.select", node=added[1]["id"])
        view = self.call("mode.delete", node=added[1]["id"])
        self.assertEqual(view["selected"], added[0]["id"])
        view = self.call("mode.delete", node=flight["id"])
        self.assertEqual([n["label"] for n in nodes(view) if n["kind"] == "simulation"],
                         ["General Simulation 001", "General Simulation 002"])
        self.assertIn(view["selected"], [n["id"] for n in nodes(view)])
        self.assertIn("no longer in the tree", self.refused("mode.select", node=flight["id"]))
        # a new one does not take a deleted one's name back
        view = self.call("mode.new", kind="flight")
        self.assertTrue(any(n["label"] == "Flight Simulation 002" for n in nodes(view)))

    def test_a_click_on_a_body_takes_it_out_and_puts_it_back(self):
        part = dict(PART, bodies=PART["bodies"] + [
            {"id": "Surface", "name": "Fairing", "kind": "surface", "visible": True}])
        view = self.open(part=part)
        # what is not in the air is a ghost: a surface never is
        self.assertEqual(view["bodies"], {"Surface": "ghost"})
        r = self.call("mode.pick", body="Pad")
        self.assertEqual(r["bodies"], {"Pad": "ghost", "Surface": "ghost"})
        self.assertFalse(control(r, "body:Pad")["value"])
        self.assertEqual(r["pick"]["Pad"], "Put Boss-Extrude1 back in the simulation")
        # nothing in the air: its tunnel cannot run, and says why
        tunnel = node(r, kind="analysis")
        self.assertTrue(tunnel["run"]["disabled"])
        self.assertIn("solid body", tunnel["run"]["tip"])
        r = self.call("mode.pick", body="Pad")
        self.assertEqual(r["bodies"], {"Surface": "ghost"})
        self.assertIn("solid", self.refused("mode.pick", body="Surface"))
        # an analysis selected takes no bodies
        self.call("mode.select", node=tunnel["id"])
        self.assertIn("Select a simulation", self.refused("mode.pick", body="Pad"))

    @unittest.skipUnless(os.path.isdir(CUBE_RECORDING), "the cube's recording is not there")
    def test_a_run_shows_its_progress_and_ends_with_a_report(self):
        view = self.open()
        tunnel = node(view, kind="analysis")["id"]
        self.measured(self.call("mode.select", node=tunnel))
        self.host.call("extension.replay", {"pause_at": 0.5})
        self.host.events.clear()
        r = self.call("mode.run", node=tunnel)
        self.assertTrue(r["busy"])
        row = node(r, kind="analysis")
        self.assertEqual(row["run"]["state"], "running")
        # the pill, and the right pane while the running analysis is selected
        self.assertEqual(r["progress"]["node"], tunnel)
        self.assertEqual(r["progress"]["label"], "Wind Tunnel")
        self.assertEqual(r["pane"]["title"], "Wind Tunnel · running")
        self.assertEqual(r["pane"]["actions"][0]["action"], "stop")
        steps = [c for c in panel_controls(r["pane"]) if c["type"] == "steps"][0]["steps"]
        self.assertEqual([s["label"] for s in steps],
                         ["Mesh around the part", "Solve the flow", "Read the results"])
        self.assertEqual(r["settings"]["foot"][-1]["action"], "stop")
        # half way: solving, the mesh done
        held = self.host.pump(lambda e: is_view(e) and (node(e[0]["params"]["view"], kind="analysis")
                                                         ["run"].get("fraction") or 0) >= 0.45)
        v = held[0]["params"]["view"]
        steps = [c for c in panel_controls(v["pane"]) if c["type"] == "steps"][0]["steps"]
        self.assertEqual(steps[0]["state"], "done")
        self.assertIn("cells", steps[0]["detail"])
        self.assertEqual(steps[1]["state"], "running")
        self.assertIn("Wind Tunnel", v["status"])
        # a setting cannot change while it runs
        self.assertIn("Stop the run", self.refused("mode.input", node=tunnel, id="speed", value=3))
        self.host.call("extension.replay", {"pause_at": None})
        done = self.host.pump(lambda e: is_view(e) and not e[0]["params"]["view"]["busy"]
                              and any(n["kind"] == "report" for n in nodes(e[0]["params"]["view"])),
                              timeout=120)
        view = done[0]["params"]["view"]
        report = node(view, kind="report")
        self.assertEqual(report["label"], "Report · 09:55")
        self.assertTrue(report["headline"]["text"].startswith("drag "))
        # the report is selected: its pane, its first plot in the view,
        # Flow, its tool pane floating
        self.assertEqual(view["selected"], report["id"])
        self.assertEqual([(c["label"], c["kind"]) for c in report["children"]],
                         [("Flow", "plot"), ("Forces", "plot")], "one body: no Drag by Body")
        self.assertEqual(view["settings"]["node"], report["id"] + "/flow")
        self.assertNotIn("progress", view)
        pane = view["pane"]
        self.assertEqual(pane["subtitle"], "General Simulation 001 · Wind Tunnel")
        self.assertEqual([a["label"] for a in pane["actions"]], ["Compare…", "Export"])
        cards = [c for c in panel_controls(pane) if c["type"] == "cards"][0]["cards"]
        self.assertEqual([c["label"] for c in cards], ["Drag", "Lift", "Lift / drag"])
        self.assertEqual(view["part"], "hidden", "the pressure covers it")
        pressure = self.host.pump(lambda e: e[0]["event"] == "mode.layer"
                                  and e[0]["params"]["layer"]["id"] == "pressure")
        metas = {m["name"]: m for m in pressure[0]["attachments"]}
        self.assertEqual(metas["values"]["shape"], [len(self.host.pos) // 3])
        layer = [l for l in view["layers"] if l["id"] == "pressure"][0]
        self.assertEqual(layer["legend"]["palette"], "diverging")
        summary = view["state"]["simulations"][0]["analyses"][0]["reports"][0]["summary"]
        self.assertGreater(summary["coefficients"]["Cd"], 0.5)
        self.assertEqual(node(view, kind="simulation")["summary"], "20 m/s")
        # the simulation selected: no report data in the view
        v = self.call("mode.select", node=node(view, kind="simulation")["id"])
        self.assertEqual(v["part"], "shown")
        self.assertFalse([l for l in v["layers"] if l["id"] == "pressure"])
        # a reopened tab has its report and its fields
        saved = view["state"]
        self.host.call("mode.close", {"session": 1})
        again = self.host.call("mode.open", {"session": 2, "mode": "flow", "part": PART,
                                             "saved": saved})["result"]
        self.assertEqual(node(again, kind="report")["id"], report["id"])
        r2 = self.host.call("mode.select", {"session": 2, "node": report["id"]})["result"]
        self.assertNotIn("banner", r2)
        self.assertEqual(r2["part"], "hidden")

    @unittest.skipUnless(os.path.isdir(CUBE_RECORDING), "the cube's recording is not there")
    def test_runs_wait_their_turn(self):
        view = self.open()
        first = node(view, kind="analysis")["id"]
        sim = node(view, kind="simulation")["id"]
        view = self.call("mode.add", kind="wind_tunnel", node=sim)
        second = view["selected"]
        self.host.call("extension.replay", {"pause_at": 0.3})
        self.call("mode.run", node=first)
        v = self.call("mode.run", node=second)
        rows = {n["id"]: n for n in nodes(v)}
        self.assertEqual(rows[first]["run"]["state"], "running")
        self.assertEqual(rows[second]["run"]["state"], "waiting")
        self.assertEqual(v["progress"]["node"], first)
        # Stop the first: the second goes
        self.call("mode.stop", node=first)
        self.host.call("extension.replay", {"pause_at": None})
        def row(e, id_):
            return {n["id"]: n for n in nodes(e[0]["params"]["view"])}.get(id_) or {}

        e = self.host.pump(lambda e: is_view(e) and row(e, second).get("run", {}).get("state")
                           == "running", timeout=60)
        rows = {n["id"]: n for n in nodes(e[0]["params"]["view"])}
        self.assertEqual(rows[first]["run"]["state"], "idle")
        done = self.host.pump(lambda e: is_view(e) and not e[0]["params"]["view"]["busy"]
                              and row(e, second).get("children"), timeout=120)
        rows = {n["id"]: n for n in nodes(done[0]["params"]["view"])}
        self.assertEqual(len(rows[second]["children"]), 1, "the second ran")
        self.assertEqual(len(rows[first]["children"]), 0, "the first was stopped")

    def test_first_flow_studies_open_as_general_simulations(self):
        old = {"id": "abc123", "setup": {"side": "left", "speed": 25.0, "fluid": "air",
                                         "ground": True, "mesh": "medium", "area": None,
                                         "length": None, "bodies": None},
               "shown": {"pressure": True, "streamlines": True},
               "streamlines": {"seeding": "line", "count": 40},
               "summary": {"coefficients": {"Cd": 1.1, "Cl": 0.0, "Cs": 0.0},
                           "forces": {"drag": 0.0123, "lift": 0.0, "side": 0.0},
                           "setup": {"side": "left", "speed": 25.0, "bodies": None},
                           "when": "2026-10-15 17:20", "cells": 1000, "iterations": 300,
                           "elapsed": 61}}
        view = self.open(saved={"replaced": [{"mode": "study", "state": old},
                                             {"mode": "study", "state": {"setup": {"speed": 10}}}]})
        sims_ = [n for n in nodes(view) if n["kind"] == "simulation"]
        self.assertEqual([s["label"] for s in sims_],
                         ["General Simulation 001", "General Simulation 002"])
        self.assertEqual(sims_[0]["summary"], "25 m/s")
        self.assertEqual(sims_[1]["summary"], "No runs")
        tunnel = sims_[0]["children"][0]
        self.assertEqual((tunnel["label"], tunnel["summary"]), ("Wind Tunnel", "Medium"))
        report = tunnel["children"][0]
        self.assertEqual(report["label"], "Report · Yesterday")
        self.assertEqual(report["headline"]["text"], "drag 0.0123 N")
        s = view["state"]["simulations"][0]
        self.assertEqual(s["settings"]["side"], "left")
        self.assertTrue(s["settings"]["ground"])
        self.assertEqual(s["analyses"][0]["streamlines"]["seeding"], "line")
        self.assertEqual(s["analyses"][0]["reports"][0]["folder"], os.path.join("studies", "abc123"))
        # its fields are not on this computer: the numbers show, the view says so
        v = self.call("mode.select", node=report["id"])
        self.assertEqual(v["banner"]["tone"], "info")
        cards = [c for c in panel_controls(v["pane"]) if c["type"] == "cards"][0]["cards"]
        self.assertEqual(cards[0]["value"], "0.0123")
        # its streamlines were on (the study's toggles start its Flow plot): their section says why there is nothing to
        # place, no controls
        lines = [sec for sec in v["settings"]["sections"]
                 if (sec.get("switch") or {}).get("id") == "streamlines"][0]
        self.assertTrue(lines["switch"]["value"])
        self.assertEqual([(c["type"], c["text"]) for c in lines["controls"]],
                         [("note", ("The flow of this run is not on this computer. Run "
                                    "it again to place the lines."))])
        self.assertNotIn("foot", v["settings"], "no seeds to reset")
        self.assertFalse([l for l in v["layers"] if l["id"] == "seeds"])
        # and the tab saves as a Flow tab from now on
        self.assertEqual(v["state"]["version"], 3)

    @unittest.skipUnless(os.path.isdir(CUBE_RECORDING), "the cube's recording is not there")
    def test_a_changed_part_says_so_and_a_new_tessellation_does_not(self):
        view = self.open()
        tunnel = node(view, kind="analysis")["id"]
        _, view = self.run_to_report(tunnel)
        report = node(view, kind="report")["id"]

        def banner_after(scale, revision):
            self.host.pos = array("f", [v * scale for v in cube()[0]])
            part = dict(PART, revision=revision)
            self.call("mode.part", part=part)
            return self.call("mode.select", node=report).get("banner")

        # the same cube a hair different (a new tessellation): still its run
        self.assertIsNone(banner_after(1.00001, 2))
        # its body renamed: the same body in the same air, its pressure and
        # streamlines still there (every run of a part
        # whose bodies were renamed said the part had changed)
        self.host.body_name = "Fuselage"
        part = dict(PART, revision=3, bodies=[dict(PART["bodies"][0], name="Fuselage")])
        self.call("mode.part", part=part)
        v = self.call("mode.select", node=report)
        self.assertIsNone(v.get("banner"))
        self.assertTrue(any(l["id"] == "pressure" for l in v["layers"]), v["layers"])
        # a bigger cube: the run is of another part, and kept its own: the
        # report shows it as it was, its pressure on it
        banner = banner_after(2.0, 4)
        self.assertIn("as it was", banner["text"])
        self.assertEqual(banner["tone"], "info")
        v = self.call("mode.select", node=report)
        self.assertEqual(v["part"], "hidden")
        self.assertTrue(any(l["id"] == "pressure" for l in v["layers"]), v["layers"])

    def test_a_flight_simulation_weighs_the_part(self):
        self.open()
        self.call("mode.new", kind="flight")
        weighed = self.host.pump(lambda e: is_view(e) and e[0]["params"]["view"].get("settings")
                                 and any(c.get("id") == "weight" and c.get("placeholder")
                                         for c in panel_controls(e[0]["params"]["view"]["settings"])))
        view = weighed[0]["params"]["view"]
        self.assertGreaterEqual(self.host.mass_asks, 1)
        self.assertAlmostEqual(control(view, "weight")["placeholder"], 1.2, places=1)  # g
        # the CG is measured behind the wing root's leading edge: no wing,
        # no CG to measure (test_flight_ui has the wing)
        self.assertIsNone(control(view, "cg")["placeholder"])
        self.assertTrue(control(view, "cg")["disabled"])
        role = control(view, "role:Pad")
        self.assertEqual((role["type"], role["value"]), ("select", "body"))
        self.assertEqual(control(view, "aim")["value"], "allround")
        self.assertEqual(control(view, "air")["type"], "select")
        notes = [c["text"] for c in panel_controls(view["settings"]) if c["type"] == "note"]
        self.assertTrue(any("Wing role" in n for n in notes), notes)
        sim = view["selected"]
        v = self.call("mode.input", node=sim, id="nose", value="back")
        self.assertEqual(control(v, "nose")["value"], "back")
        # a click leaves a body out, as its role
        v = self.call("mode.pick", body="Pad")
        self.assertEqual(control(v, "role:Pad")["value"], "out")
        self.assertEqual(v["bodies"], {"Pad": "ghost"})
        v = self.call("mode.pick", body="Pad")
        self.assertEqual(control(v, "role:Pad")["value"], "body")
        # a typed weight overrides
        v = self.call("mode.input", node=sim, id="weight", value=812)
        self.assertEqual(control(v, "weight")["value"], 812)
        self.assertEqual(node(v, label="Flight Simulation 001")["summary"], "812 g")
        # a body without a material says so, and weighs nothing
        self.host.mass = dict(MASS, mass=0.0, centre=None, unweighed=["Pad"])
        self.host.events.clear()
        self.call("mode.part", part=PART)  # the part changed: it is weighed again
        e = self.host.pump(lambda e: is_view(e) and any(
            "not included in the mass" in c.get("text", "")
            for c in panel_controls(e[0]["params"]["view"].get("settings"))))
        self.assertIsNone(control(e[0]["params"]["view"], "weight").get("placeholder"))

    def lines(self, since):
        """The last streamlines layer sent after event number `since`:
        (polylines' point counts, values, positions)."""
        found = [e for e in self.host.events[since:]
                 if e[0]["event"] == "mode.layer" and e[0]["params"]["layer"]["id"] == "streamlines"]
        self.assertTrue(found, "no streamlines came")
        header, blobs = found[-1]
        if header["params"]["layer"]["kind"] == "none":
            return [], [], array("f")
        names = [m["name"] for m in header["attachments"]]
        counts = array("I")
        counts.frombytes(blobs[names.index("counts")])
        values = array("f")
        values.frombytes(blobs[names.index("values")])
        positions = array("f")
        positions.frombytes(blobs[names.index("positions")])
        return list(counts), list(values), positions

    @staticmethod
    def seeds_layer(view):
        found = [l for l in view["layers"] if l["id"] == "seeds"]
        return found[0] if found else None

    @unittest.skipUnless(os.path.isdir(CUBE_RECORDING), "the cube's recording is not there")
    def test_streamlines_start_near_the_part_and_follow_their_seeds(self):
        view = self.open()
        tunnel = node(view, kind="analysis")["id"]
        _, view = self.run_to_report(tunnel)
        report = node(view, kind="report")["id"]
        flow = report + "/flow"
        # the report selected: its Flow plot, Streamlines off, no handles
        self.assertEqual(view["selected"], report)
        self.assertEqual(view["settings"]["node"], flow)
        self.assertFalse(control(view, "streamlines")["value"])
        self.assertIsNone(self.seeds_layer(view))
        # Streamlines on (the palette's Show Streamlines): the Flow plot
        # selected, its streamlines' settings under their switch, Reset
        # Seeds at its foot, the seeds' handles in the view
        mark = len(self.host.events)
        view = self.call("mode.action", action="streamlines")
        self.assertEqual(view["selected"], flow)
        p = view["settings"]
        self.assertEqual((p["node"], p["title"], p["icon"]), (flow, "Flow", "flow-plot"))
        self.assertNotIn("advanced", p)
        self.assertEqual([c.get("id") or c.get("action") or c["type"] for c in panel_controls(p)],
                         ["pressure", "range", "streamlines", "seeding", "count", "colour", "note",
                          "slice", "tunnel", "reset_seeds"])
        self.assertIn("box's handles", [c for c in panel_controls(p) if c["type"] == "note"][0]["text"])
        self.assertEqual(control(view, "seeding")["value"], "part")
        self.assertEqual(control(view, "count")["value"], 100.0)
        self.assertEqual(control(view, "colour")["value"], "pressure")
        self.assertIn("pane", view, "the report stays in the right pane")
        sections = {sec.get("title"): sec for sec in view["pane"]["sections"]}
        self.assertTrue(sections["Streamlines"]["shown"] and sections["Pressure"]["shown"])
        self.assertEqual(sections["Streamlines"]["plot"], flow)
        layer = [l for l in view["layers"] if l["id"] == "streamlines"][0]
        self.assertEqual(layer["legend"]["palette"], "diverging")
        counts, values, positions = self.lines(mark)
        self.assertGreater(len(counts), 60)
        # every line passes the cube (10 mm, centred): within 6 mm of it
        at = 0
        for n in counts:
            near = min(max(abs(positions[3 * k]), abs(positions[3 * k + 1]), abs(positions[3 * k + 2]))
                       for k in range(at, at + n))
            self.assertLess(near, 5.0 + 6.0)
            at += n
        # the pressure along them: the stagnation's ahead, the suction round the sides
        self.assertGreater(max(values), 0.4)
        self.assertLess(min(values), -0.3)
        # the seed box round the cube, a handle on each face moving along its axis
        seeds = self.seeds_layer(view)
        self.assertEqual(seeds["input"], "seeds")
        faces = {h["id"]: h for h in seeds["handles"]}
        self.assertEqual(sorted(faces), ["x+", "x-", "y+", "y-", "z+", "z-"])
        self.assertEqual(faces["z+"]["along"], [0.0, 0.0, 1.0])
        self.assertAlmostEqual(faces["z+"]["at"][2], 5.5, places=3)
        box = self.host.pump(lambda e: e[0]["event"] == "mode.layer"
                             and e[0]["params"]["layer"]["id"] == "seeds")
        self.assertEqual(box[0]["params"]["layer"]["kind"], "box")
        # the bottom face raised to just above the cube's middle: the lines
        # now start near its top only, and come with the answer
        mark = len(self.host.events)
        view = self.call("mode.input", node=flow, id="seeds",
                         value={"handle": "z-", "at": [0.0, 0.0, 3.0], "done": False})
        faces = {h["id"]: h for h in self.seeds_layer(view)["handles"]}
        self.assertAlmostEqual(faces["z-"]["at"][2], 3.0)
        counts2, _, _ = self.lines(mark)
        self.assertTrue(counts2)
        self.assertNotEqual(counts2, counts)
        # kept with the report, and as the analysis's for its next
        a = view["state"]["simulations"][0]["analyses"][0]
        self.assertEqual(a["reports"][0]["plots"]["flow"]["box"][0][2], 3.0)
        self.assertEqual(a["streamlines"]["box"][0][2], 3.0)
        # the fastest air along them, in the report
        fastest = [r for r in panel_controls(view["pane"]) if r["type"] == "values"
                   and any(x["label"].startswith("Fastest air") for x in r["rows"])]
        self.assertTrue(fastest, "where the air runs fastest")
        # by speed, from the pane: the slice's palette
        view = self.call("mode.input", node=flow, id="colour", value="speed")
        self.assertEqual(control(view, "colour")["value"], "speed")
        layer = [l for l in view["layers"] if l["id"] == "streamlines"][0]
        self.assertEqual(layer["legend"]["palette"], "sequential")
        self.assertEqual(layer["legend"]["min"], 10.0)
        # along a line across the flow: a rake upstream, lines from it downstream only
        mark = len(self.host.events)
        view = self.call("mode.input", node=flow, id="seeding", value="line")
        self.assertIn("line's ends", [c for c in panel_controls(view["settings"])
                                      if c["type"] == "note"][0]["text"])
        view = self.call("mode.input", node=flow, id="count", value=20)
        self.assertEqual(control(view, "count")["text"], "20")
        handles = {h["id"]: h for h in self.seeds_layer(view)["handles"]}
        self.assertEqual(sorted(handles), ["a", "b", "mid"])
        # (the cube's recording ran with the air along +x)
        self.assertEqual(handles["a"]["plane"], [1.0, 0.0, 0.0])  # across the flow (+x)
        counts3, _, positions3 = self.lines(mark)
        self.assertEqual(len(counts3), 20)
        start = handles["a"]["at"][0]
        self.assertLess(start, -5.0)
        self.assertTrue(all(positions3[3 * k] >= start - 1e-3 for k in range(len(positions3) // 3)))
        # its middle dragged up: the line goes up, staying where it was along the flow
        view = self.call("mode.input", node=flow, id="seeds", value={
            "handle": "mid", "at": [start + 4.0, 0.0, 3.0], "done": True})
        moved = {h["id"]: h for h in self.seeds_layer(view)["handles"]}
        self.assertAlmostEqual(moved["mid"]["at"][2], handles["mid"]["at"][2] + 3.0, places=4)
        self.assertAlmostEqual(moved["mid"]["at"][0], start, places=4)
        # Reset Seeds, the pane's button, puts it back
        view = self.call("mode.action", node=flow, action="reset_seeds")
        back = {h["id"]: h for h in self.seeds_layer(view)["handles"]}
        self.assertEqual(back["mid"]["at"], handles["mid"]["at"])
        # a handle the seeds do not have is refused in words
        self.refused("mode.input", node=flow, id="seeds", value={"handle": "q", "at": [0, 0, 0]})
        # the analysis selected: no plot shows, its own settings
        view = self.call("mode.select", node=tunnel)
        self.assertEqual(view["settings"]["node"], tunnel)
        self.assertNotIn("count", [c.get("id") for c in panel_controls(view["settings"])])
        self.assertFalse([l for l in view["layers"] if l["id"] == "streamlines" and l["visible"]])
        self.assertIsNone(self.seeds_layer(view))
        # the report again: its Flow plot as it was left
        view = self.call("mode.select", node=report)
        self.assertEqual(view["settings"]["title"], "Flow")
        self.assertEqual(control(view, "seeding")["value"], "line", "kept with the report")
        self.assertEqual(control(view, "count")["value"], 20.0)
        # Streamlines off: their settings and the handles go
        mark = len(self.host.events)
        view = self.call("mode.input", node=flow, id="streamlines", value=False)
        self.assertNotIn("seeding", [c.get("id") for c in panel_controls(view["settings"])])
        self.assertNotIn("foot", view["settings"])
        self.assertIsNone(self.seeds_layer(view))
        cleared = [e for e in self.host.events[mark:] if e[0]["event"] == "mode.layer"
                   and e[0]["params"]["layer"]["id"] == "seeds"]
        self.assertEqual(cleared[-1][0]["params"]["layer"]["kind"], "none", "the seed box goes")
        # the pressure's range typed: its legend follows
        view = self.call("mode.input", node=flow, id="cp_max", value=0.5)
        layer = [l for l in view["layers"] if l["id"] == "pressure"][0]
        self.assertEqual((layer["legend"]["min"], layer["legend"]["max"]), (-1.0, 0.5))
        # Forces: drag and lift as arrows at the part, in their tones
        view = self.call("mode.select", node=report + "/forces")
        lids = {l["id"]: l for l in view["layers"]}
        self.assertEqual((lids["force_drag"]["tone"], lids["force_lift"]["tone"]), ("warning", "good"))
        self.assertNotIn("pressure", lids)
        self.assertEqual(view["part"], "shown")
        # the simulation selected: its settings, nothing of the report's
        view = self.call("mode.select", node=node(view, kind="simulation")["id"])
        self.assertEqual(view["settings"]["subtitle"], "Shared by its analyses")
        self.assertIsNone(self.seeds_layer(view))

    @unittest.skipUnless(os.path.isdir(CUBE_RECORDING), "the cube's recording is not there")
    def test_saved_streamline_settings_load_into_the_reports_pane(self):
        """A part saved before the pane keeps its
        streamlines' settings under its analysis, as now: they load."""
        view = self.open()
        tunnel = node(view, kind="analysis")["id"]
        _, view = self.run_to_report(tunnel)
        report = node(view, kind="report")["id"]
        saved = view["state"]
        a = saved["simulations"][0]["analyses"][0]
        a["streamlines"] = {"seeding": "line", "count": 40, "colour": "speed",
                            "line": [[-12.0, 0.0, -3.0], [-12.0, 0.0, 4.0]]}
        # as a part saved before plots has it: the bar's toggles, no plots
        saved["show"] = {"pressure": True, "streamlines": True}
        for r in a["reports"]:
            r.pop("plots", None)
        self.host.close()
        self.host = Host(self.data)
        view = self.open(saved=saved)
        view = self.call("mode.select", node=report)
        p = view["settings"]
        self.assertEqual((p["node"], p["title"]), (report + "/flow", "Flow"))
        self.assertTrue(control(view, "streamlines")["value"], "the bar's toggle starts the plot")
        self.assertEqual(control(view, "seeding")["value"], "line")
        self.assertEqual(control(view, "count")["value"], 40.0)
        self.assertEqual(control(view, "colour")["value"], "speed")
        handles = {h["id"]: h for h in self.seeds_layer(view)["handles"]}
        self.assertEqual(handles["a"]["at"], [-12.0, 0.0, -3.0])
        self.assertEqual(handles["b"]["at"], [-12.0, 0.0, 4.0])
        # saved back as they came
        self.assertEqual(view["state"]["simulations"][0]["analyses"][0]["streamlines"]["count"], 40)
        # a value no longer offered falls back to the default
        a["streamlines"] = {"seeding": "everywhere", "colour": "vorticity"}
        for r in a["reports"]:
            r.pop("plots", None)
        self.host.close()
        self.host = Host(self.data)
        self.open(saved=saved)
        view = self.call("mode.select", node=report)
        self.assertEqual(control(view, "seeding")["value"], "part")
        self.assertEqual(control(view, "colour")["value"], "pressure")

    def test_it_exits_when_the_app_goes(self):
        self.open()
        self.host.p.stdin.close()
        self.assertIsNotNone(self.host.p.wait(timeout=10))


if __name__ == "__main__":
    unittest.main()
