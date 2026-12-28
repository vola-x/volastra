"""Flight in the Flow tab, over the wire as the app speaks it: ``main.py`` run as a process, the host played by
``test_main.Host`` with the surface showcase's bodies, its sections as
the app's FreeCAD cut them (``fixtures/showcase-sections.json``: the
Flight Analysis's), and for its mesh the wing's, the elevons' and the
winglets' as the app meshed them (the Flight Analysis's recording keeps
them, ``flight_recording.load_mesh``: the balance cuts them) and a small box for each other body, below the aircraft.

Checks: a Flight simulation cuts its wing from the part's mesh in Flow,
asking the engine for no sections, and shows its static
margin on its band, the neutral point and the CG range, in the panel,
the tree and the view (the CG with its handle, the neutral point, the
mean chord with the range); selected again it neither cuts nor weighs
again; dragging the CG moves the margin at once; Aim for moves the CG to
aim for; the toggle hides the gizmos.
Its Wind Tunnel sweeps angles: its settings, a replayed sweep's
progress per angle in the row, the pill and the pane (each angle ticked
with its lift, the lift points filling in), its report laid out as the
Flight report with the tunnel's own (an angle picked, its pressure in
the view).
"""

from __future__ import annotations

import json
import os
import shutil
import tempfile
import unittest
from array import array

import helpers  # noqa: F401

from test_main import Host, control, is_view, node, panel_controls

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
SECTIONS = os.path.join(HERE, "fixtures", "showcase-sections.json")
SWEEP = os.path.join(ROOT, "recordings", "flying-wing-sweep")
# the showcase's solids as the app names them (the sweep's recording's)
BODIES = ["Wing", "Elevon L", "Elevon R", "Winglet L", "Winglet R", "Pitot", "Camera", "GPS", "Motor",
          "Pod", "Canopy"]
# the bodies' engine names in the sections' recording
ENGINE = {"Cut": "Wing", "Loft001": "Elevon L", "Loft002": "Elevon R"}


def ident(name):
    return name.lower().replace(" ", "_")


PART = {
    "label": "Surface Showcase",
    "revision": 1,
    "units": "mm",
    "bodies": [{"id": ident(b), "name": b, "kind": "solid", "visible": True} for b in BODIES],
    "bbox": [[-490, -345, -25], [490, 290, 130]],
}


_MESHES = {}


def body_meshes():
    """Each body's mesh by name, (positions, triangles) from 0: the wing,
    the elevons and the winglets as the app meshed them (the Flight
    Analysis's recording, ``balance-mesh.bin.gz``); a 10 mm box for each
    other body, apart and below the aircraft (none inside another, nor in
    the wing: they would be weight only)."""
    if _MESHES:
        return _MESHES
    import flight_recording

    got = flight_recording.load_mesh(os.path.join(ROOT, "recordings", "flying-wing-analysis"))
    if got is not None:
        names, pos, tri, owner = got
        for k, name in enumerate(names):
            p, t, new = array("f"), array("I"), {}
            for n, b in enumerate(owner):
                if b != k:
                    continue
                for v in tri[3 * n:3 * n + 3]:
                    w = new.get(v)
                    if w is None:
                        w = new[v] = len(p) // 3
                        p.extend(pos[3 * v:3 * v + 3])
                    t.append(w)
            _MESHES[name] = (p, t)
    for k, name in enumerate(BODIES):
        if name in _MESHES:
            continue
        x0 = -400.0 + 80.0 * k
        p = array("f", [c for x in (x0, x0 + 10) for y in (0, 10) for z in (-200, -190) for c in (x, y, z)])
        t = array("I", [v for f in ((0, 1, 3), (0, 3, 2), (4, 6, 7), (4, 7, 5), (0, 4, 5), (0, 5, 1),
                                    (2, 3, 7), (2, 7, 6), (0, 2, 6), (0, 6, 4), (1, 5, 7), (1, 7, 3)) for v in f])
        _MESHES[name] = (p, t)
    return _MESHES


def mesh_answer(asked=None):
    """``part.mesh``'s answer for the bodies ``asked`` (ids; None: every
    one): its result and its three arrays (positions, triangles, each
    triangle's body)."""
    meshes = body_meshes()
    asked = asked or [ident(b) for b in BODIES]
    keep = [b for b in BODIES if ident(b) in asked]
    pos, tri, owner = array("f"), array("I"), array("I")
    for j, name in enumerate(keep):
        p, t = meshes[name]
        base = len(pos) // 3
        pos.extend(p)
        tri.extend(base + v for v in t)
        owner.extend([j] * (len(t) // 3))
    result = {"revision": 1, "bodies": [{"id": ident(b), "name": b, "triangles": owner.tolist().count(j)}
                                        for j, b in enumerate(keep)]}
    return result, (pos, tri, owner)


class ShowcaseHost(Host):
    """The host with the showcase: its mesh (``mesh_answer``), its mass
    (800 g with its CG 174 mm behind the wing root's leading edge) and its
    sections (the Flight Analysis's); what it is asked, counted."""

    def __init__(self, data_dir):
        super().__init__(data_dir)
        with open(SECTIONS) as f:
            cut = json.load(f)
        for st in cut["stations"]:
            for o in st["outlines"]:
                o["body"] = ident(ENGINE[o["body"]])
        self.sections = cut
        self.section_asks = []
        self.mesh_bodies = []
        # the part as it is now: 1 the showcase, more a bigger one
        self.stretch = 1.0
        self.mass = {"revision": 1, "bodies": [], "mass": 0.8, "centre": [0.0, 4.0, 4.0], "inertia": None,
                     "unweighed": []}

    def mesh_frame(self, header):
        """``part.mesh``'s answer to ``header`` as it is now: the frame's
        header and its blobs."""
        result, (pos, tri, owner) = mesh_answer(header["params"].get("bodies"))
        if self.stretch != 1.0:
            pos = array("f", (v * self.stretch for v in pos))
        n = len(tri) // 3
        metas = [
            {"name": "positions", "dtype": "f32", "shape": [len(pos) // 3, 3], "len": len(pos) * 4},
            {"name": "triangles", "dtype": "u32", "shape": [n, 3], "len": len(tri) * 4},
            {"name": "bodies", "dtype": "u32", "shape": [n], "len": n * 4},
        ]
        return ({"type": "response", "id": header["id"], "result": result, "attachments": metas},
                [pos.tobytes(), tri.tobytes(), owner.tobytes()])

    def answer(self, header):
        if header["method"] == "part.sections":
            self.section_asks.append(header["params"])
            cut = self.sections
            if (header["params"].get("span") or [0, 0, 0])[2] > 0.9:
                cut = fin_sections()  # the winglets, cut along their own span
            self.frame({"type": "response", "id": header["id"], "result": dict(cut, revision=1)})
            return
        if header["method"] == "part.mesh":
            self.mesh_asks += 1
            self.mesh_bodies.append(header["params"].get("bodies"))
            self.frame(*self.mesh_frame(header))
            return
        super().answer(header)


def fin_sections():
    """The winglets as the app's FreeCAD cut them along their span
    (``part.sections`` up the aircraft), kept with the
    Flight Analysis's recording (``make flight-recording``), the bodies by
    this host's ids; none when the recording has none."""
    path = os.path.join(ROOT, "recordings", "flying-wing-analysis", "fin-sections.json")
    if not os.path.isfile(path):
        return {"span": [0.0, 0.0, 1.0], "extent": [0.0, 0.0], "kinks": [], "stations": []}
    with open(path) as f:
        cut = json.load(f)
    for st in cut["stations"]:
        for o in st["outlines"]:
            o["body"] = ident(o["body"])
    return cut


def flight_tunnel(view):
    """The Flight simulation's Wind Tunnel (the tab opened with a General
    simulation's first)."""
    sim = node(view, label="Flight Simulation 001")
    return [c for c in sim["children"] if c["label"] == "Wind Tunnel"][0]


def scale_of(view):
    found = [c for c in panel_controls(view.get("settings")) if c.get("type") == "scale"]
    return found[0] if found else None


def layer(view, lid):
    found = [l for l in view.get("layers") or [] if l["id"] == lid]
    return found[0] if found else None


class FlightTests(unittest.TestCase):
    def setUp(self):
        self.data = tempfile.mkdtemp(prefix="flow flight ")
        self.host = ShowcaseHost(self.data)

    def tearDown(self):
        self.host.close()
        shutil.rmtree(self.data, ignore_errors=True)

    def call(self, method, **params):
        params["session"] = 1
        r = self.host.call(method, params)
        self.assertEqual(r["type"], "response", r)
        return r["result"]

    def flight(self):
        """A Flight simulation, once its balance is known."""
        self.call("mode.open", mode="flow", part=PART, saved=None)
        self.call("mode.new", kind="flight")
        e = self.host.pump(lambda e: is_view(e) and scale_of(e[0]["params"]["view"]) is not None
                           and "margin 16%" in json.dumps(scale_of(e[0]["params"]["view"])).lower())
        return e[0]["params"]["view"]

    def test_the_balance_in_the_panel_the_tree_and_the_view(self):
        view = self.flight()
        # the wing, the elevons and the winglets (along their own span, up, 16 mm further back than the wing alone) cut
        # in Flow from the part's mesh, every solid's in one ask; the
        # engine asked for no sections
        self.assertEqual(self.host.section_asks, [])
        self.assertIn(sorted(ident(b) for b in BODIES), [sorted(b or []) for b in self.host.mesh_bodies])
        self.assertEqual(self.host.mass_asks, 1)
        sc = scale_of(view)
        self.assertEqual((sc["label"], sc["verdict"], sc["tone"]), ("Static margin 16%", "very stable", "warning"))
        # the winglets from above their curl (212.3 mm from the mesh, the
        # engine's exact cut 212.5; 213 with the old work-round's three NACA
        # stations)
        self.assertEqual(sc["detail"], "Neutral point 212 mm · CG range 177–201 mm. Neutral point from a quick "
                                       "estimate. Run a Flight Analysis for a better value.")
        self.assertEqual([z["tone"] for z in sc["zones"]], ["error", "warning", "good", "warning"])
        self.assertAlmostEqual(control(view, "cg")["placeholder"], 174.0, places=1)
        self.assertAlmostEqual(control(view, "weight")["placeholder"], 800.0, places=1)
        notes = [c["text"] for c in panel_controls(view["settings"]) if c["type"] == "note"]
        self.assertIn("All-round: balance it at 189 mm", notes)
        sim = node(view, label="Flight Simulation 001")
        self.assertEqual(sim["headline"], {"text": "16%", "tone": "warning"})
        # the view: the CG with its handle on the root, the neutral point
        bal = layer(view, "balance")
        marks = {m["id"]: m for m in bal["marks"]}
        self.assertEqual(marks["cg"]["label"], "CG 174 mm")
        self.assertEqual([round(v, 3) for v in marks["cg"]["at"]], [0.0, 4.0, 4.0])
        self.assertEqual(marks["neutral"]["label"], "Neutral point 212 mm")
        self.assertEqual(bal["handles"][0]["along"], [0.0, 1.0, 0.0])
        self.assertEqual(layer(view, "cg_range")["tone"], "good")
        sent = {e[0]["params"]["layer"]["id"] for e in self.host.events if e[0]["event"] == "mode.layer"}
        self.assertTrue({"cg_band", "cg_range", "mean_chord", "neutral_tick", "cg_target"} <= sent, sent)
        # the bar's CG and Neutral Point, now the simulation's switch
        bar = [t for t in view["bar"]["tabs"] if t["id"] == "flight"][0]
        self.assertEqual([i.get("action") for i in bar["items"]], ["run", "stop"])
        self.assertTrue(control(view, "show_balance")["value"])

        # the CG dragged back along the root: the margin follows at once
        v = self.call("mode.input", node=sim["id"], id="cg_handle",
                      value={"handle": "cg", "at": [0.0, 14.0, 4.0], "done": False})
        self.assertEqual(control(v, "cg")["value"], 184.0)
        self.assertEqual(scale_of(v)["label"], "Static margin 12%")
        self.assertEqual({m["id"]: m for m in layer(v, "balance")["marks"]}["cg"]["label"], "CG 184 mm")
        v = self.call("mode.input", node=sim["id"], id="cg_handle",
                      value={"handle": "cg", "at": [0.0, 50.0, 4.0], "done": True})
        sc = scale_of(v)
        self.assertEqual((sc["verdict"], sc["tone"]), ("unstable", "error"))
        self.assertEqual(node(v, label="Flight Simulation 001")["headline"]["tone"], "error")
        # typed, the same
        v = self.call("mode.input", node=sim["id"], id="cg", value=None)
        self.assertEqual(scale_of(v)["label"], "Static margin 16%")
        # Aim for moves the CG to aim for
        v = self.call("mode.input", node=sim["id"], id="aim", value="lively")
        notes = [c["text"] for c in panel_controls(v["settings"]) if c["type"] == "note"]
        self.assertIn("Lively: balance it at 201 mm", notes)
        # the switch hides the gizmos, and saves; an analysis selected has none
        v = self.call("mode.input", node=sim["id"], id="show_balance", value=False)
        self.assertIsNone(layer(v, "balance"))
        self.assertFalse([x for x in v["state"]["simulations"] if x["id"] == sim["id"]][0]["settings"]["show_balance"])
        v = self.call("mode.input", node=sim["id"], id="show_balance", value=True)
        self.assertIsNotNone(layer(v, "balance"))
        v = self.call("mode.select", node=flight_tunnel(v)["id"])
        self.assertIsNone(layer(v, "balance"))
        # selected again: the part is not weighed again, nor its wing cut
        # (the engine weighs a real aircraft in 4 s)
        meshes = self.host.mesh_asks
        v = self.call("mode.select", node=sim["id"])
        self.assertEqual(scale_of(v)["label"], "Static margin 16%")
        self.assertEqual((self.host.mass_asks, self.host.mesh_asks, self.host.section_asks), (1, meshes, []))

    def test_the_wind_tunnel_sweeps_angles(self):
        view = self.flight()
        wt = flight_tunnel(view)
        self.assertEqual(wt["summary"], "−4° to 12°")
        v = self.call("mode.select", node=wt["id"])
        s = v["settings"]
        simple = [c.get("id") for sec in s["sections"] for c in sec["controls"]]
        advanced = [c.get("id") for sec in s["advanced"] for c in sec["controls"]]
        for want in ("angle_from", "angle_to", "flight_speed", "mesh"):
            self.assertIn(want, simple)
        for want in ("angle_step", "sideslip", "processors", "keep_case"):
            self.assertIn(want, advanced)
        self.assertNotIn("angle_step", simple)
        # the streamlines are the report's
        for gone in ("seeding", "count", "colour"):
            self.assertNotIn(gone, simple + advanced)
        self.assertNotIn("Streamlines", [sec.get("title") for sec in s["sections"] + s["advanced"]])
        self.assertTrue(control(v, "sideslip")["disabled"])
        speed = control(v, "flight_speed")
        self.assertEqual(speed["placeholder"], 12.1, "cruising at 800 g: 12.06 m/s")
        notes = [c["text"] for c in panel_controls(s) if c["type"] == "note"]
        self.assertIn("9 angles, about 5 minutes", notes)
        self.assertIn("Cruising at 800 g, from the simulation. Type another weight to change it.", notes)
        # settings checked in words
        r = self.host.call("mode.input", {"session": 1, "node": wt["id"], "id": "angle_to", "value": -10})
        self.assertEqual(r["type"], "error")
        v = self.call("mode.input", node=wt["id"], id="angle_step", value=1.0)
        self.assertIn("17 angles", json.dumps(v["settings"]))
        v = self.call("mode.input", node=wt["id"], id="angle_step", value=2.0)

    @unittest.skipUnless(os.path.isdir(SWEEP), "the sweep's recording is not there")
    def test_a_sweep_runs_and_reads_as_a_flight_report(self):
        view = self.flight()
        wt = flight_tunnel(view)["id"]
        self.call("mode.select", node=wt)
        self.call("extension.replay", pause_at=0.6)
        self.call("mode.run", node=wt)
        # held at 60%: the row, the pill and the pane say where it is
        e = self.host.pump(lambda e: is_view(e) and (e[0]["params"]["view"].get("progress") or {}).get(
            "fraction", 0) >= 0.55)
        v = e[0]["params"]["view"]
        row = flight_tunnel(v)
        self.assertEqual(row["run"]["state"], "running")
        self.assertRegex(row["run"]["step"], r"^Solving angle \d of 9$")
        self.assertEqual(v["progress"]["step"], row["run"]["step"])
        pane = v["pane"]
        steps = [c for sec in pane["sections"] for c in sec["controls"] if c["type"] == "steps"][0]["steps"]
        self.assertEqual(steps[0]["state"], "done")
        done = [st for st in steps[1:] if st["state"] == "done"]
        self.assertGreaterEqual(len(done), 4)
        self.assertTrue(done[0]["label"] == "Angle −4°" and done[0]["detail"].startswith("lift −0.2"),
                        done[0])
        self.assertEqual([st["state"] for st in steps][-2:], ["running", "waiting"])
        chart = [c for sec in pane["sections"] for c in sec["controls"] if c["type"] == "chart"][0]
        self.assertEqual(chart["x_range"], [-4.0, 12.0])
        self.assertTrue(chart["series"][0]["dots"])
        self.assertEqual(len(chart["series"][0]["points"]), len(done))
        self.call("extension.replay", pause_at=None)
        e = self.host.pump(lambda e: is_view(e) and not e[0]["params"]["view"].get("progress")
                           and any(n["kind"] == "report" for n in _nodes(e[0]["params"]["view"])))
        v = e[0]["params"]["view"]
        report = [n for n in _nodes(v) if n["kind"] == "report"][0]
        self.assertEqual(v["selected"], report["id"], "its report selected")
        self.assertRegex(report["headline"]["text"], r"^best glide 1:1\d$")
        pane = v["pane"]
        self.assertEqual(pane["subtitle"], "Flight Simulation 001 · Wind Tunnel · −4° to 12°")
        controls = [c for sec in pane["sections"] for c in sec["controls"]]
        margin = [c for c in controls if c["type"] == "scale"][0]
        self.assertEqual(margin["label"], "Static margin 13%", "the tunnel's neutral point, further back")
        cards = [c for c in controls if c["type"] == "cards"][0]["cards"]
        self.assertEqual([c["label"] for c in cards], ["Trims at", "Best glide", "Slowest sink"])
        self.assertEqual(cards[0]["value"], "12.1", "at the cruise, 12.06 m/s")
        self.assertIn("elevons", cards[0]["detail"])
        titles = [sec.get("title") for sec in pane["sections"]]
        for t in ("Speed Range", "Lift and pitch against angle", "Drag polar", "Sink against speed",
                  "Elevons to trim against speed", "Pressure and streamlines", "The run"):
            self.assertIn(t, titles)
        angle = [c for c in controls if c.get("id") == "angle"][0]
        self.assertEqual((angle["max"], angle["text"]), (8.0, "4°"))
        # its plots: Flow (its row shows it), Balance
        self.assertEqual([c["label"] for c in report["children"]], ["Flow", "Balance"])
        # its pressure in the view, at the angle picked; its Balance plot:
        # its CG and the tunnel's neutral point, further back than the
        # quick engine's
        self.assertTrue(layer(v, "pressure") and layer(v, "pressure")["visible"])
        self.assertIsNone(layer(v, "report_balance"), "one plot at a time")
        v = self.call("mode.select", node=report["id"] + "/balance")
        self.assertIsNone(layer(v, "pressure"))
        marks = {m["id"]: m for m in layer(v, "report_balance")["marks"]}
        self.assertEqual(marks["cg"]["label"], "CG 174 mm")
        self.assertEqual(marks["neutral"]["label"], "Neutral point 204 mm", "30.5% of the mean chord")
        self.assertNotIn("handles", layer(v, "report_balance"))
        # the report's row again (its Flow plot): the angle on its slider
        self.call("mode.select", node=report["id"])
        mark = len(self.host.events)
        v = self.call("mode.input", node=report["id"], id="angle", value=0)
        self.assertEqual([c for sec in v["pane"]["sections"] for c in sec["controls"]
                          if c.get("id") == "angle"][0]["text"], "−4°")
        sent = [e for e in self.host.events[mark:] if e[0]["event"] == "mode.layer"
                and e[0]["params"]["layer"]["id"] == "pressure"]
        self.assertTrue(sent, "the pressure at −4° sent")
        # a CG moved after the run: the report keeps the CG its run had, its
        # margin and its Balance's CG as they were
        sim = node(v, label="Flight Simulation 001")["id"]
        self.call("mode.input", node=sim, id="cg", value=190.0)
        v = self.call("mode.select", node=report["id"])
        margin = [c for sec in v["pane"]["sections"] for c in sec["controls"] if c["type"] == "scale"][0]
        self.assertEqual(margin["label"], "Static margin 13%")
        v = self.call("mode.select", node=report["id"] + "/balance")
        marks = {m["id"]: m for m in layer(v, "report_balance")["marks"]}
        self.assertEqual(marks["cg"]["label"], "CG 174 mm")

    @unittest.skipUnless(os.path.isdir(SWEEP), "the sweep's recording is not there")
    def test_a_sweeps_streamlines_float_at_the_angle_picked(self):
        """The report selected with Streamlines on: their pane at the
        view's bottom left, traced in the picked angle's flow (its
        subtitle says which), the seeds' handles in the view; a new angle
        retraces them."""
        view = self.flight()
        wt = flight_tunnel(view)["id"]
        self.call("mode.select", node=wt)
        self.call("mode.run", node=wt)
        e = self.host.pump(lambda e: is_view(e) and not e[0]["params"]["view"].get("progress")
                           and any(n["kind"] == "report" for n in _nodes(e[0]["params"]["view"])))
        v = e[0]["params"]["view"]
        report = [n for n in _nodes(v) if n["kind"] == "report"][0]["id"]
        flow = report + "/flow"
        self.assertEqual(v["selected"], report)
        self.assertEqual(v["settings"]["node"], flow, "its row shows its Flow plot")
        self.assertIsNone(layer(v, "seeds"), "Streamlines off: no handles")
        v = self.call("mode.action", action="streamlines")
        p = v["settings"]
        self.assertEqual((p["node"], p["title"]), (flow, "Flow"))
        ids = [c.get("id") or c.get("action") for c in panel_controls(p)]
        self.assertEqual([i for i in ids if i], ["angle", "pressure", "streamlines", "seeding", "count",
                                                 "colour", "slice", "tunnel", "reset_seeds"])
        angle = control(v, "angle")
        self.assertEqual(angle["text"], "4°")
        notes = [c["text"] for c in panel_controls(p) if c["type"] == "note"]
        self.assertIn("Traced at 4°", notes)
        self.assertTrue(v["pane"]["title"], "the report stays in the right pane")
        seeds = layer(v, "seeds")
        self.assertEqual(sorted(h["id"] for h in seeds["handles"]), ["x+", "x-", "y+", "y-", "z+", "z-"])
        # another angle, from the tool pane: it says it, the lines come
        # again in its flow
        mark = len(self.host.events)
        v = self.call("mode.input", node=flow, id="angle", value=0)
        self.assertIn("Traced at −4°", [c["text"] for c in panel_controls(v["settings"]) if c["type"] == "note"])
        sent = [e for e in self.host.events[mark:] if e[0]["event"] == "mode.layer"
                and e[0]["params"]["layer"]["id"] == "streamlines"]
        self.assertTrue(sent, "the lines at −4° sent")
        # the pane's controls work: a seed line, its middle dragged
        v = self.call("mode.input", node=flow, id="seeding", value="line")
        self.assertEqual(control(v, "seeding")["value"], "line")
        mid = {h["id"]: h for h in layer(v, "seeds")["handles"]}["mid"]["at"]
        v = self.call("mode.input", node=flow, id="seeds",
                      value={"handle": "mid", "at": [mid[0], mid[1], mid[2] + 20.0], "done": True})
        moved = {h["id"]: h for h in layer(v, "seeds")["handles"]}["mid"]["at"]
        self.assertAlmostEqual(moved[2], mid[2] + 20.0, places=3)
        tunnel = [a for a in v["state"]["simulations"][1]["analyses"] if a["id"] == wt][0]
        self.assertEqual(tunnel["streamlines"]["seeding"], "line")
        self.assertEqual(tunnel["reports"][0]["plots"]["flow"]["seeding"], "line")
        v = self.call("mode.action", node=flow, action="reset_seeds")
        self.assertEqual({h["id"]: h for h in layer(v, "seeds")["handles"]}["mid"]["at"], mid)
        # off: the handles go, the plot's pane stays
        v = self.call("mode.action", action="streamlines")
        self.assertEqual(v["settings"]["node"], flow)
        self.assertIsNone(layer(v, "seeds"))


def _nodes(view):
    out = []

    def walk(ns):
        for n in ns:
            out.append(n)
            walk(n.get("children") or [])

    walk(view["tree"]["nodes"])
    return out


if __name__ == "__main__":
    unittest.main()
