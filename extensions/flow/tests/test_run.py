"""The stages of a run against stand-in OpenFOAM programs (small Python
scripts named like OpenFOAM's), so the order of the stages, the progress
and the plain-words failures are checked without OpenFOAM."""

from __future__ import annotations

import json
import os
import re
import stat
import sys
import tempfile
import threading
import unittest

import helpers  # noqa: F401

from flow import Run, RunFailed, Setup, box_mesh
from flow.foam import Foam

FORBIDDEN = re.compile(
    r"snappy|simpleFoam|blockMesh|potentialFoam|decomposePar|surfaceFeature|mpirun|\bpatch|dict\b|Dict|foam",
    re.I,
)

OK = "import sys\nprint('stand-in', sys.argv[1:])\n"

MPIRUN = """import os, sys
args = sys.argv[1:]
if args[0] == '-np':
    args = args[2:]
os.execv(args[0], args)
"""

SNAPPY = """import os, sys
print('Feature refinement iteration 0')
print('Surface refinement iteration 0')
print('Shell refinement iteration 0')
print('Morph iteration 0')
print('Snapped mesh : cells:1234  faces:5  points:6')
print('Finished meshing in = 0.1 s.')
faces = int(os.environ.get('STANDIN_BODY_FACES', '10'))
for i in range(int(os.environ.get('STANDIN_RANKS', '1'))):
    d = os.path.join('processor%d' % i, 'constant', 'polyMesh')
    os.makedirs(d, exist_ok=True)
    with open(os.path.join(d, 'boundary'), 'w') as f:
        f.write('3\\n(\\n    inlet\\n    {\\n        type patch;\\n        nFaces 4;\\n    }\\n'
                '    body0\\n    {\\n        type wall;\\n        nFaces %d;\\n    }\\n)\\n' % faces)
os.makedirs(os.path.join('constant', 'polyMesh'), exist_ok=True)
with open(os.path.join('constant', 'polyMesh', 'boundary'), 'w') as f:
    f.write('1\\n(\\n    body0\\n    {\\n        type wall;\\n        nFaces %d;\\n    }\\n)\\n' % faces)
"""

SNAPPY_FAILS = "import sys\nprint('Surface refinement iteration 0')\nprint('FOAM FATAL ERROR')\nsys.exit(1)\n"

DIVERGES = """import sys
print('Time = 1')
print('smoothSolver:  Solving for Ux, Initial residual = 1, Final residual = 0.1, No Iterations 3')
print('Time = 2')
print('smoothSolver:  Solving for Ux, Initial residual = nan, Final residual = nan, No Iterations 1000')
print('Floating point exception')
sys.exit(1)
"""


class StandIns(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.bin = os.path.join(self.tmp.name, "bin")
        os.makedirs(self.bin)
        for name in ("surfaceFeatureExtract", "blockMesh", "decomposePar", "potentialFoam", "simpleFoam"):
            self.program(name, OK)
        self.program("mpirun", MPIRUN)
        self.program("snappyHexMesh", SNAPPY)
        self.foam = Foam("/nonexistent/openfoam", "v0000")
        env = dict(os.environ)
        env["PATH"] = self.bin + os.pathsep + env.get("PATH", "")
        env["WM_PROJECT_DIR"] = self.tmp.name
        self.foam._env = env
        self.env = env

    def program(self, name, body):
        path = os.path.join(self.bin, name)
        with open(path, "w") as f:
            f.write("#!%s\n%s" % (sys.executable, body))
        os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)

    def run_study(self, processors=1):
        self.env["STANDIN_RANKS"] = str(processors)
        events = []
        mesh = box_mesh([-5, -5, -5], [5, 5, 5])
        run = Run(
            self.foam,
            Setup(20.0, "+x", "air", False, "coarse", 1e-4, 0.01),
            mesh,
            os.path.join(self.tmp.name, "case"),
            events.append,
            threading.Event(),
            processors=processors,
        )
        try:
            run.run()
        except RunFailed as e:
            return events, e
        self.fail("the stand-in run should fail")

    def test_mesher_failure_in_plain_words(self):
        self.program("snappyHexMesh", SNAPPY_FAILS)
        events, err = self.run_study()
        self.assertEqual(err.message, ("The mesh around the part could not be made. "
                                       "Check that the part does not have gaps."))
        self.assertTrue(err.log_path.endswith("log.mesh"))
        self.assertTrue(os.path.isfile(err.log_path))
        with open(err.log_path) as f:
            self.assertIn("FOAM FATAL ERROR", f.read())
        self.assertIn("Refining near the surface", [e.get("message") for e in events])

    def test_a_folder_openfoam_cannot_use_says_so_before_anything_runs(self):
        events = []
        run = Run(
            self.foam,
            Setup(20.0, "+x", "air", False, "coarse", 1e-4, 0.01),
            box_mesh([-5, -5, -5], [5, 5, 5]),
            os.path.join(self.tmp.name, "Application Support", "case"),
            events.append,
            threading.Event(),
        )
        with self.assertRaises(RunFailed) as caught:
            run.run()
        self.assertIn("a space or a quote in its path", caught.exception.message)
        self.assertFalse(os.path.exists(os.path.join(self.tmp.name, "Application Support")))

    def test_mesh_that_misses_the_part(self):
        self.env["STANDIN_BODY_FACES"] = "0"
        events, err = self.run_study()
        self.assertIn("too small or too thin", err.message)

    def test_divergence_in_plain_words(self):
        self.program("simpleFoam", DIVERGES)
        for ranks in (1, 2):
            events, err = self.run_study(processors=ranks)
            self.assertIn("became unstable", err.message)
            self.assertTrue(err.log_path.endswith("log.solve"))
            kinds = [e["kind"] for e in events]
            self.assertIn("mesh", kinds)
            json.dumps(events, allow_nan=False)  # a NaN residual goes out as null
            last = [e for e in events if e["kind"] == "iteration"][-1]
            self.assertEqual(last["iteration"], 2)
            self.assertIsNone(last["residuals"]["Ux"])
            self.assertEqual([e for e in events if e["kind"] == "mesh"][0]["cells"], 1234)
            stages = [e["stage"] for e in events if e["kind"] == "stage"]
            self.assertEqual(stages[0], "mesh")
            self.assertIn("solve", stages)
            fractions = [e["fraction"] for e in events if e["kind"] == "stage"]
            self.assertEqual(fractions, sorted(fractions))
            for e in events:
                if e["kind"] == "stage":
                    self.assertIsNone(FORBIDDEN.search(e["message"]), e["message"])
            if ranks > 1:
                self.assertIn("Sharing the work across 2 cores", [e.get("message") for e in events])
            # the folder is reused by the next run
            self.assertTrue(os.path.exists(os.path.join(self.tmp.name, "case", ".flow-case")))

    def test_refuses_a_folder_it_did_not_make(self):
        d = os.path.join(self.tmp.name, "case")
        os.makedirs(d)
        with open(os.path.join(d, "precious.txt"), "w") as f:
            f.write("keep me")
        events, err = self.run_study()
        self.assertIn("not from Flow", err.message)
        self.assertTrue(os.path.exists(os.path.join(d, "precious.txt")))


if __name__ == "__main__":
    unittest.main()
