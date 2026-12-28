"""A stand-in for AVL, for the tests: it reads commands on stdin as AVL
does, and answers each request for a file (``ST``, ``FT``, ``FS`` and
``MODE``'s ``W``, the name on the next line) with what real AVL 3.40
wrote for the showcase (``stability/`` and ``polar/`` beside this file),
its eigenmodes on stdout at ``MODE``'s ``N``. Status 0 on ``QUIT``, 2
when the commands run out first, as AVL.

FAKE_AVL_SLEEP=<s>: wait that long first (cancel and timeout tests).
FAKE_AVL_FAIL=1: complain about the geometry and write nothing.
It writes the DISPLAY it was given (or "none") to ``fake_avl_display``.
"""

import os
import re
import shutil
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))


def recorded(name):
    for folder in ("stability", "polar"):
        path = os.path.join(HERE, folder, name)
        if os.path.isfile(path):
            return path
    # more angles than were recorded: the last one's
    return os.path.join(HERE, "polar", re.sub(r"\d+\.txt$", "", name) + "2.txt")


def modes_text():
    with open(os.path.join(HERE, "stability", "stability.log"), encoding="utf-8") as f:
        text = f.read()
    start = text.find("  mode 1:")
    end = text.find("Run-case parameters", start)
    apparent = text.find(" Apparent mass, inertia")
    return text[apparent : text.find("Use MSET", apparent)] + text[start:end]


def main():
    print(" Athena Vortex Lattice  Program      Version  3.40", flush=True)
    wait = float(os.environ.get("FAKE_AVL_SLEEP", "0") or 0)
    if wait:
        time.sleep(wait)
    if os.environ.get("FAKE_AVL_FAIL") == "1":
        print(" ** Error reading file aircraft.avl: SECTION data", flush=True)
        return 2
    lines = sys.stdin.read().splitlines()
    if "LOAD aircraft.avl" in lines:  # a case's folder, not a version check
        with open("fake_avl_display", "w") as f:
            f.write(os.environ.get("DISPLAY", "none"))
    i = 0
    while i < len(lines):
        word = lines[i].strip()
        if word in ("ST", "FT", "FS", "W") and i + 1 < len(lines):
            name = lines[i + 1].strip()
            shutil.copy(recorded(name), name)
            i += 2
            continue
        if word == "N":
            print(modes_text(), flush=True)
        if word == "QUIT":
            return 0
        i += 1
    return 2


if __name__ == "__main__":
    sys.exit(main())
