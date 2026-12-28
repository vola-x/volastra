"""Record real AVL outputs for the tests that run without AVL
(test_flight_avl): the showcase's stability case at 12 m/s with a
uniform profile drag, and a polar with the pitch input set.

    python3 -I extensions/flow/tests/fixtures/avl/make_fixtures.py

Needs AVL (CAD_AVL, PATH or ~/.local/bin/avl). Writes into the
folder of this file; the logs lose the paths of the run."""

import os
import shutil
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(os.path.dirname(HERE)))  # extensions/flow/tests
import flight_helpers  # noqa: E402
from flight_helpers import showcase_aircraft  # noqa: E402

from flight.avl import AVL  # noqa: E402
from flight.engine import PolarCase, StabilityCase  # noqa: E402
from flight.model import Air  # noqa: E402
from flight.planform import reference  # noqa: E402

DRAG = 0.0097  # flow5's profile drag on the showcase at 4 degrees


def main():
    avl = AVL.require()
    ac = showcase_aircraft()
    ac.reference = reference(ac)
    work = tempfile.mkdtemp(prefix="cad-avl-")
    try:
        drag = {"Wing": [(-0.45, DRAG), (0.45, DRAG)]}
        cases = [
            StabilityCase("stability", {"pitch": -4.47}, True, "quick", drag, 12.0),
            PolarCase("polar", [0.0, 4.0, 8.0], 12.0, {"pitch": -4.0}, viscous=False),
        ]
        out = avl.run(ac, Air(), cases, work)
        for k, r in out.items():
            assert not r.error, (k, r.error)
        for case, names in (
            ("stability", ["aircraft.avl", "aircraft.mass", "trim.txt", "st.txt", "ft.txt", "fs.txt", "eigen.txt",
                           "trim.in", "stability.in", "stability.log"]),
            ("polar", ["polar.in"] + ["ft%d.txt" % i for i in range(3)] + ["fs%d.txt" % i for i in range(3)]),
        ):
            folder = os.path.join(HERE, case)
            os.makedirs(folder, exist_ok=True)
            for name in names:
                src = os.path.join(work, "avl-" + case, name)
                with open(src, encoding="utf-8", errors="replace") as f:
                    text = f.read()
                text = text.replace(os.path.join(work, "avl-" + case), "<case>").replace(avl.binary, "avl")
                with open(os.path.join(folder, name), "w", encoding="utf-8") as f:
                    f.write(text)
        print("AVL %s: recorded into %s" % (avl.version, HERE))
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
