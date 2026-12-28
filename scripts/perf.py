#!/usr/bin/env python3
"""The performance suite: `make perf`.

Plays each script in tests/perf/ in a release build of the app on
the app's engine (release too), against a generated big part (`make big-part`) and a part
of many features and sketches (`make perf-part`), made here when missing, and holds it to two budgets:

- no click, command or tick holds the window past the click budget
  (`perf::BUDGET`, 100 ms; the harness's `slow` list), and
- each step settles, the app idle again with the kernel's replies taken,
  within its `budget_ms` (default DEFAULT_MS: under the half second after
  which a job shows Loading; `check` and `wait` steps have none).

Each run is kept in target/perf/<script>.json and compared with the one
before (target/perf/<script>.last.json): a step much slower than last
time is reported, so a command that gets slower is seen before it is
slow. Standard library only.

    make perf                  # every script
    make perf FILTER=big-part  # those whose name has it
"""

import json
import os
import shutil
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SCRIPTS = os.path.join(ROOT, "tests", "perf")
OUT = os.path.join(ROOT, "target", "perf")
DEFAULT_MS = 500.0
# slower than last time by this much, and by more than SLOWER_MS: said
SLOWER = 1.5
SLOWER_MS = 50.0
UNBUDGETED = ("check ", "wait ")


def main() -> int:
    wanted = os.environ.get("FILTER", "")
    names = sorted(n[:-5] for n in os.listdir(SCRIPTS) if n.endswith(".json") and wanted in n)
    if not names:
        print(f"perf: no script in tests/perf matches {wanted!r}")
        return 2
    os.makedirs(OUT, exist_ok=True)
    if not os.path.exists(os.path.join(ROOT, "target", "big-part.step")):
        subprocess.run(["make", "big-part"], cwd=ROOT, check=True)
    # many features and sketches
    if not os.path.exists(os.path.join(ROOT, "target", "perf-part.volapart")):
        subprocess.run(["make", "perf-part"], cwd=ROOT, check=True)
    subprocess.run(["cargo", "build", "-q", "--release", "-p", "cad-app", "--features", "harness",
                    "-p", "cad-engine"], cwd=ROOT, check=True)
    failed = []
    for name in names:
        failed += play(name)
    if failed:
        print(f"\nperf: {len(failed)} over budget")
        for f in failed:
            print(f"  {f}")
        return 1
    print("\nperf: every step within its budget")
    return 0


def play(name: str) -> list:
    with open(os.path.join(SCRIPTS, name + ".json"), encoding="utf-8") as f:
        script = json.load(f)
    steps, budgets = [], []
    for step in script["steps"]:
        if isinstance(step, dict):
            step = dict(step)
            budgets.append(step.pop("budget_ms", None))
        else:
            budgets.append(None)
        steps.append(step)
    played = os.path.join(OUT, name + ".steps.json")
    with open(played, "w", encoding="utf-8") as f:
        json.dump(steps, f, indent=1)
    report = os.path.join(OUT, name + ".json")
    last = os.path.join(OUT, name + ".last.json")
    if os.path.exists(report):
        shutil.copyfile(report, last)
        os.remove(report)
    print(f"perf: {name}: playing {len(steps)} steps")
    run = subprocess.run(
        ["cargo", "run", "-q", "--release", "-p", "cad-app", "--features", "harness", "--",
         "--offscreen", "--size", "1920x1080", "--script", played, "--perf", report],
        cwd=ROOT, capture_output=True, text=True,
        env=dict(os.environ, CAD_ENGINE_BIN=os.path.join(ROOT, "target", "release", "cad-engine")))
    if run.returncode != 0 or not os.path.exists(report):
        tail = "\n".join((run.stderr or "").splitlines()[-15:])
        return [f"{name}: the script did not finish (exit {run.returncode})\n{tail}"]
    with open(report, encoding="utf-8") as f:
        got = json.load(f)
    before = {}
    if os.path.exists(last):
        with open(last, encoding="utf-8") as f:
            before = {s["n"]: s["ms"] for s in json.load(f).get("steps", [])}
    failed = []
    print(f"  {'step':>4}  {'what':<28} {'ms':>8}  {'budget':>7}  {'last':>8}")
    for s in got["steps"]:
        budget = budgets[s["n"] - 1]
        if budget is None and not s["step"].startswith(UNBUDGETED):
            budget = DEFAULT_MS
        was = before.get(s["n"])
        note = ""
        if budget is not None and s["ms"] > budget:
            note = "  OVER"
            failed.append(f"{name}: step {s['n']} {s['step']} settled in {s['ms']:.0f} ms (budget {budget:.0f})")
        elif was is not None and s["ms"] > SLOWER * was and s["ms"] - was > SLOWER_MS:
            note = "  slower"
        print(f"  {s['n']:>4}  {s['step'][:28]:<28} {s['ms']:>8.1f}  {budget or '':>7}  "
              f"{'' if was is None else f'{was:.1f}':>8}{note}")
    for h in got.get("slow", []):
        failed.append(f"{name}: {h['what']} held the window {h['ms']:.0f} ms (click budget 100)")
    return failed


if __name__ == "__main__":
    sys.exit(main())
