"""The wind tunnel over angles (``flight.sweep``) without OpenFOAM: what
it writes (free-stream boundaries all round, the force axes turned with
the air, the moments about the centre of gravity, each angle from the
latest time), the free stream turned in the solution between angles,
and a whole sweep against stand-in programs. The stand-in solver reads
the air's direction from the solution's ``U`` and the force axes from
the function objects, refuses them when they disagree, and answers with
made-up linear aerodynamics, so the polar that comes back proves each
angle was run at its angle, about the centre asked for."""

from __future__ import annotations

import json
import math
import os
import re
import stat
import sys
import tempfile
import threading
import unittest

import flight_helpers
from test_run import FORBIDDEN, MPIRUN, OK, SNAPPY

from flight.model import Reference
from flight.sweep import (
    SweepRun,
    SweepSetup,
    _settled,
    free_stream,
    set_free_stream,
    sweep_control,
    sweep_fields,
    sweep_functions,
    wind_axes,
)
from flow.case import layout
from flow.foam import Foam, RunFailed

REF = Reference(0.16, 0.8, 0.2, (0.0, 0.0, 0.0))

# The stand-in solver: CL = 0.08 (alpha + 1) per degree, CD = 0.02 + 0.05
# CL^2, the neutral point at x = 0.03 m (Cm = 0.01 + (x_cofr - 0.03) / c
# CL), a little side force, roll and yaw. It runs from the latest time to
# endTime and writes the solution there, as the solver does.
SOLVER = r'''import glob, math, os, re, sys
cd = open(os.path.join("system", "controlDict")).read()
end = int(re.search(r"endTime\s+(\d+);", cd).group(1))
assert re.search(r"startFrom\s+latestTime;", cd), "not from the latest time"
# the ranks' folders when the run is parallel (they then hold the start)
ranks = sorted(glob.glob("processor*")) if os.path.isdir(os.path.join("processor0", "0")) else ["."]
def times(d):
    out = []
    for n in os.listdir(d):
        try:
            out.append((float(n), n))
        except ValueError:
            pass
    return sorted(out)
start = times(ranks[0])[-1][1]
u = open(os.path.join(ranks[0], start, "U"), "rb").read()
m = re.search(rb"freestreamValue\s+uniform\s+\(([^)]*)\)", u)
ux, uy, uz = [float(v) for v in m.group(1).split()]
alpha = math.degrees(math.atan2(uz, ux))
fo = open(os.path.join("system", "functions")).read()
coeffs = fo[fo.index("coefficients"):fo.index("force_")]
vec = lambda name: [float(v) for v in re.search(name + r"\s+\(([^)]*)\)", coeffs).group(1).split()]
drag, lift, cofr = vec("dragDir"), vec("liftDir"), vec("CofR")
lref = float(re.search(r"lRef\s+([^;]+);", coeffs).group(1))
aref = float(re.search(r"Aref\s+([^;]+);", coeffs).group(1))
speed = float(re.search(r"magUInf\s+([^;]+);", coeffs).group(1))
want = (math.cos(math.radians(alpha)), 0.0, math.sin(math.radians(alpha)))
if max(abs(a - b) for a, b in zip(drag, want)) > 1e-6:
    print("FOAM FATAL ERROR: the drag direction is not the air's")
    sys.exit(1)
if "slice0" in fo:
    print("FOAM FATAL ERROR: a sweep keeps no slices")
    sys.exit(1)
if os.environ.get("STANDIN_FAIL_AT") and abs(alpha - float(os.environ["STANDIN_FAIL_AT"])) < 1e-6:
    print("Time = %d" % (int(float(start)) + 1))
    print("Floating point exception")
    sys.exit(1)
cl = 0.08 * (alpha + 1.0)
cdv = 0.02 + 0.05 * cl * cl
cm = 0.01 + (cofr[0] - 0.03) / lref * cl
cs, croll, cyaw = 0.003, 0.002, -0.001
post = os.path.join("postProcessing", "coefficients", start)
os.makedirs(post, exist_ok=True)
fpost = os.path.join("postProcessing", "force_body0", start)
os.makedirs(fpost, exist_ok=True)
q = 0.5 * 1.225 * speed * speed * aref
force = [q * (cdv * drag[i] + cl * lift[i] + cs * (0.0, 1.0, 0.0)[i]) for i in range(3)]
with open(os.path.join(post, "coefficient.dat"), "w") as f, open(os.path.join(fpost, "force.dat"), "w") as g:
    f.write("# Force and moment coefficients\n")
    f.write("# Time Cd Cd(f) Cd(r) Cl Cl(f) Cl(r) CmPitch CmRoll CmYaw Cs Cs(f) Cs(r)\n")
    g.write("# Time total_x total_y total_z pressure_x pressure_y pressure_z\n")
    for it in range(int(float(start)) + 1, end + 1):
        print("Time = %d" % it)
        print("smoothSolver:  Solving for Ux, Initial residual = 0.001, Final residual = 1e-05, No Iterations 2")
        row = [cdv, 0, 0, cl, 0, 0, cm, croll, cyaw, cs, 0, 0]
        f.write("%d %s\n" % (it, " ".join("%.10g" % v for v in row)))
        g.write("%d %.10g %.10g %.10g 0 0 0\n" % (it, force[0], force[1], force[2]))
        f.flush()
for r in ranks:
    os.makedirs(os.path.join(r, str(end)), exist_ok=True)
    with open(os.path.join(r, str(end), "U"), "wb") as f:
        f.write(open(os.path.join(r, start, "U"), "rb").read())
print("End")
'''

# A rank's solution as OpenFOAM writes it in binary: text dictionaries,
# binary lists (here with a ')' among the bytes), an empty list where a
# rank has none of a patch's faces.
BINARY_U = (
    b"FoamFile\n{\n    format      binary;\n    class       volVectorField;\n}\n"
    b"internalField   nonuniform List<vector> 2(" + bytes(range(40, 88)) + b");\n"
    b"boundaryField\n{\n"
    b"    inlet\n    {\n        type            freestreamVelocity;\n"
    b"        freestreamValue uniform (20 0 0);\n        value           nonuniform List<vector> 1("
    + b")" * 24 + b");\n    }\n"
    b"    top\n    {\n        type            freestreamVelocity;\n"
    b"        freestreamValue nonuniform List<vector> 0();\n        value nonuniform List<vector> 0();\n    }\n"
    b"    outlet\n    {\n        type            freestreamVelocity;\n"
    b"        freestreamValue uniform (20 0 0);\n    }\n}\n"
)


def setup(**kw):
    args = dict(speed=20.0, direction="+x", reference=REF, cg=(0.05, 0.0, 0.0), angles=[0.0, 4.0, 8.0],
                first_iterations=40, restart_iterations=25)
    args.update(kw)
    return SweepSetup(**args)


class Writing(unittest.TestCase):
    def test_the_air_and_the_axes(self):
        for a in (-4.0, 0.0, 7.5):
            u = free_stream(12.0, a)
            self.assertAlmostEqual(math.hypot(u[0], u[2]), 12.0, places=12)
            self.assertAlmostEqual(math.degrees(math.atan2(u[2], u[0])), a, places=12)
            drag, lift = wind_axes(a)
            self.assertAlmostEqual(sum(d * l for d, l in zip(drag, lift)), 0.0, places=15)
            # lift along e3, drag e1: OpenFOAM's e2 = e3 x e1 is the right wing (+y)
            e2 = (lift[1] * drag[2] - lift[2] * drag[1], lift[2] * drag[0] - lift[0] * drag[2],
                  lift[0] * drag[1] - lift[1] * drag[0])
            self.assertAlmostEqual(e2[1], 1.0, places=12)

    def test_free_stream_boundaries_all_round(self):
        fields = sweep_fields(setup(), 6.0)
        self.assertEqual(set(fields), {"U", "p", "k", "omega", "nut"})
        u = fields["U"][1]
        self.assertIn('"(inlet|outlet|sides|top|floor)"', u)
        self.assertIn("type freestreamVelocity;", u)
        ux, _, uz = free_stream(20.0, 6.0)
        self.assertIn("internalField   uniform (%.9g 0 %.9g);" % (ux, uz), u)
        self.assertIn("freestreamValue uniform (%.9g 0 %.9g);" % (ux, uz), u)
        self.assertIn("type freestreamPressure;", fields["p"][1])
        self.assertIn("type freestream;", fields["k"][1])
        self.assertIn("type freestream;", fields["omega"][1])
        for name, (_, body) in fields.items():
            self.assertNotIn("slip", body)
            self.assertIn("bodies", body)

    def test_function_objects_turned_and_about_the_centre_of_gravity(self):
        sw = setup(cg=(0.012, 0.0, -0.003))
        lay = layout(sw.case_setup(), flight_helpers.wing_mesh(), 1)
        text = sweep_functions(sw, lay, 10.0)
        c, s = math.cos(math.radians(10.0)), math.sin(math.radians(10.0))
        self.assertIn("dragDir         (%.9g 0 %.9g);" % (c, s), text)
        self.assertIn("liftDir         (%.9g 0 %.9g);" % (-s, c), text)
        self.assertIn("CofR            (0.012 0 -0.003);", text)
        self.assertIn("Aref            0.16;", text)
        self.assertIn("lRef            0.2;", text)
        self.assertNotIn("slice0", text)
        self.assertIn("partPressure", text)
        self.assertIn("field", text)

    def test_cells_counted_from_the_mean_chord(self):
        """The background cells' faces at the mean chord's height plus half
        the finest cell, up and down (a Flow study counts from the part's
        lowest corner: a thin wing then lifts at zero angle)."""
        from flow.case import LATERAL
        from flight.sweep import flight_layout

        ref = Reference(0.16, 0.8, 0.2, (0.0, 0.0, 0.0035))
        mesh = flight_helpers.wing_mesh(240.0, 600.0)
        lay = flight_layout(setup(reference=ref), mesh, 1)
        finest = lay.cell_at(max(lay.levels.surface[1], lay.levels.features))
        anchor = 0.0035 + 0.5 * finest
        for z in (lay.domain.lo[2], lay.domain.hi[2]):
            k = (z - anchor) / lay.cell
            self.assertAlmostEqual(k, round(k), places=9)
        lo, hi = lay.part.lo, lay.part.hi
        self.assertLessEqual(lay.domain.lo[2], lo[2] - LATERAL * lay.size + 1e-12)
        self.assertGreaterEqual(lay.domain.hi[2], hi[2] + LATERAL * lay.size - 1e-12)
        self.assertEqual(lay.divisions[2], round((lay.domain.hi[2] - lay.domain.lo[2]) / lay.cell))
        self.assertEqual(lay.floor, lay.domain.lo[2])
        # the same tunnel otherwise
        study = layout(setup(reference=ref).case_setup(), mesh, 1)
        self.assertEqual(lay.domain.lo[:2], study.domain.lo[:2])
        self.assertEqual(lay.levels, study.levels)

    def test_each_angle_from_the_latest_time_written_at_its_end(self):
        text = sweep_control(312, 150)
        self.assertIn("startFrom       latestTime;", text)
        self.assertIn("endTime         462;", text)
        self.assertIn("writeControl    runTime;", text)
        self.assertIn("writeInterval   150;", text)
        self.assertIn("stopAt          writeNow;", sweep_control(312, 150, "writeNow"))

    def test_the_free_stream_turned_in_a_binary_solution(self):
        with tempfile.TemporaryDirectory() as tmp:
            for r in range(2):
                d = os.path.join(tmp, "processor%d" % r, "312")
                os.makedirs(d)
                with open(os.path.join(d, "U"), "wb") as f:
                    f.write(BINARY_U)
            n = set_free_stream(tmp, 2, "312", free_stream(20.0, 2.0))
            self.assertEqual(n, 4)  # two patches with faces, on each rank
            with open(os.path.join(tmp, "processor1", "312", "U"), "rb") as f:
                data = f.read()
            ux, _, uz = free_stream(20.0, 2.0)
            self.assertEqual(data.count(("uniform (%.9g 0 %.9g)" % (ux, uz)).encode()), 2)
            # the binary lists and the empty one untouched
            self.assertIn(bytes(range(40, 88)), data)
            self.assertIn(b")" * 24, data)
            self.assertIn(b"freestreamValue nonuniform List<vector> 0();", data)
            with self.assertRaises(RunFailed):
                set_free_stream(tmp, 2, "400", (1.0, 0.0, 0.0))

    def test_the_moment_settles_too(self):
        steady = {"Cd": [0.02] * 300, "Cl": [0.3] * 300, "Cs": [0.0] * 300, "Cm": [0.01] * 300}
        self.assertTrue(_settled(steady, 100))
        drifting = dict(steady, Cm=[0.01 + 0.0001 * i for i in range(300)])
        self.assertFalse(_settled(drifting, 100))
        self.assertFalse(_settled(steady, 101))  # three windows first

    def test_setup_checked_and_saved(self):
        sw = setup()
        self.assertEqual(SweepSetup.from_json(json.loads(json.dumps(sw.to_json()))), sw)
        for bad in (dict(angles=[]), dict(angles=[0.0, 0.0]), dict(angles=[45.0]), dict(speed=0.0)):
            with self.assertRaises(ValueError):
                setup(**bad).check()


class StandIns(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.bin = os.path.join(self.tmp.name, "bin")
        os.makedirs(self.bin)
        for name in ("surfaceFeatureExtract", "blockMesh", "decomposePar", "potentialFoam"):
            self.program(name, OK)
        self.program("mpirun", MPIRUN)
        self.program("snappyHexMesh", SNAPPY)
        self.program("simpleFoam", SOLVER)
        self.foam = Foam("/nonexistent/openfoam", "v0000")
        env = dict(os.environ)
        env["PATH"] = self.bin + os.pathsep + env.get("PATH", "")
        env["WM_PROJECT_DIR"] = self.tmp.name
        env.pop("STANDIN_FAIL_AT", None)
        self.foam._env = env
        self.env = env

    def program(self, name, body):
        path = os.path.join(self.bin, name)
        with open(path, "w") as f:
            f.write("#!%s\n%s" % (sys.executable, body))
        os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)

    def sweep(self, processors=1, **kw):
        self.env["STANDIN_RANKS"] = str(processors)
        events = []
        run = SweepRun(self.foam, setup(**kw), flight_helpers.wing_mesh(), os.path.join(self.tmp.name, "case"),
                       events.append, threading.Event(), processors=processors)
        return run, events

    def test_a_sweep_runs_each_angle_at_its_angle(self):
        for ranks in (1, 2):
            run, events = self.sweep(processors=ranks)
            out = run.run()
            self.assertEqual([p.alpha for p in out.points], [0.0, 4.0, 8.0])
            for p in out.points:
                cl = 0.08 * (p.alpha + 1.0)
                self.assertAlmostEqual(p.CL, cl, places=7)
                self.assertAlmostEqual(p.CD, 0.02 + 0.05 * cl * cl, places=7)
                # about the CG asked for (x = 0.05), on the mean chord
                self.assertAlmostEqual(p.Cm, 0.01 + (0.05 - 0.03) / 0.2 * cl, places=7)
                # OpenFOAM's side force is to the right, its roll and yaw the other way round
                self.assertAlmostEqual(p.CY, 0.003, places=12)
                self.assertAlmostEqual(p.Cl, -0.002 * 0.2 / 0.8, places=12)
                self.assertAlmostEqual(p.Cn, 0.001 * 0.2 / 0.8, places=12)
                self.assertEqual(p.speed, 20.0)
            # each angle's own tunnel results, the forces by body in wind axes
            q = 0.5 * 1.225 * 20.0 ** 2 * 0.16
            for p, res in zip(out.points, out.angles):
                self.assertEqual(res.setup["angle"], p.alpha)
                self.assertAlmostEqual(res.coefficients["Cl"], p.CL, places=12)
                self.assertAlmostEqual(res.forces["lift"], p.CL * q, places=6)
                body = res.by_body[0]
                self.assertEqual(body["body"], "Wing")
                self.assertAlmostEqual(body["lift"], p.CL * q, places=6)
                self.assertAlmostEqual(body["drag"], p.CD * q, places=6)
                self.assertAlmostEqual(body["side"], -0.003 * q, places=6)  # the study's: to the left
                fx, _, fz = res.flow_axis
                self.assertAlmostEqual(math.degrees(math.atan2(fz, fx)), p.alpha, places=7)
            self.assertEqual([r["iterations"] for r in out.runs], [40, 25, 25])
            self.assertEqual(out.cells, 1234)
            kinds = [e["kind"] for e in events]
            self.assertEqual(kinds.count("angle"), 3)
            angle_events = [e for e in events if e["kind"] == "angle"]
            self.assertEqual([e["angle"] for e in angle_events], [0.0, 4.0, 8.0])
            self.assertEqual(angle_events[1]["count"], 3)
            json.dumps(events, allow_nan=False)
            fractions = [e["fraction"] for e in events if "fraction" in e]
            self.assertEqual(fractions, sorted(fractions))
            self.assertEqual(events[-1]["message"], "Done")
            messages = [e["message"] for e in events if e["kind"] == "stage"]
            self.assertIn("Solving at 4° (2 of 3)", messages)
            for msg in messages:
                self.assertIsNone(FORBIDDEN.search(msg), msg)
            # only the latest solution is kept between angles (and the start)
            first = os.path.join(self.tmp.name, "case", "processor0" if ranks > 1 else "")
            kept = sorted(n for n in os.listdir(first) if re.fullmatch(r"\d+", n))
            self.assertEqual(kept, ["0", "90"])

    def test_a_failure_at_an_angle_in_plain_words(self):
        self.env["STANDIN_FAIL_AT"] = "4.0"
        run, events = self.sweep()
        with self.assertRaises(RunFailed) as caught:
            run.run()
        self.assertIn("became unstable", caught.exception.message)
        self.assertEqual([e["angle"] for e in events if e["kind"] == "angle"], [0.0])


if __name__ == "__main__":
    unittest.main()
