#!/usr/bin/env python3
"""Turns a harness script's window pixels into named targets.

A script's `{"click": [940, 690]}` clicks whatever the layout puts there today;
`{"click": {"on": "bar/feature.extrude"}}` clicks that button wherever it is.
 The app, played with `--names <out.json>`
(`cad-visual run --names <dir>` for a suite), writes each window-pixel
point of a pointer step with what it landed on; this rewrites the script's
points as those names, in the script's own text, nothing else of it touched.

    scripts/name-targets.py <names dir> <script.json>...

Each script's names are `<names dir>/<script name>.json`. A point is matched
to its record by order and by its pixels (the runner may add steps of its
own, never pointer steps); a point that landed on nothing named, or that the
run never reached (it failed first), stays as it is and is listed. A click
anywhere on a small target (a button, an icon: at most 64 by 40) names it
alone, its middle, for a click or a hover (where a drag's ends land on an
icon decides where it drops, so they keep theirs); a point on a drawing's sheet is a point of its paper
(`{"paper": [x, y]}`); a click on the model, a drag's start there, the
wheel's point and a hover just before a click on the same pixel, the point of
its faces under it (`{"world": [x, y, z]}`); anything else keeps where in it
the point was, `by` pixels from its middle, so it does today exactly what it
did.

Standard library only.
"""

import json
import re
import sys
from pathlib import Path

NUMBER = r"-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?"
SMALL = (64.0, 40.0)


def points(steps):
    """The window-pixel points of a script's steps, in order: (kind, [x, y],
    whether it is a click or a hover: what lands the same anywhere on a
    button, where a drag's ends land on one decides what it does)."""
    px = lambda v: (
        isinstance(v, list) and len(v) == 2 and all(isinstance(x, (int, float)) for x in v)
    )
    out = []
    for s in steps:
        if not isinstance(s, dict):
            continue
        for k in ("move", "click", "release"):
            if k in s and px(s[k]):
                out.append((k, s[k], k == "click" or (k == "move" and not s.get("held"))))
        if isinstance(s.get("drag"), dict):
            for k in ("from", "to"):
                if px(s["drag"].get(k)):
                    out.append((k, s["drag"][k], False))
        if isinstance(s.get("scroll"), dict) and px(s["scroll"].get("at")):
            out.append(("at", s["scroll"]["at"], True))
    return out


def number(v, places=2):
    v = round(float(v), places)
    return str(int(v)) if v == int(v) else f"{v:.{places}f}".rstrip("0")


def target(rec, anywhere, world):
    """The named point a record stands for, as JSON text: a point on a
    drawing's sheet as a point of its paper, what a drawing's click is; a
    click on the model where its faces are (`world`, when it is to be)."""
    if world:
        x, y, z = world
        return '{"world": [%s, %s, %s]}' % (number(x, 3), number(y, 3), number(z, 3))
    if "paper" in rec:
        x, y = rec["paper"]
        sheet = rec.get("sheet", 1)
        more = "" if sheet == 1 else ', "sheet": %d' % sheet
        return '{"paper": [%s, %s]%s}' % (number(x, 3), number(y, 3), more)
    w, h = rec.get("size", [1e9, 1e9])
    by = rec["by"]
    small = anywhere and not rec["region"] and w <= SMALL[0] and h <= SMALL[1]
    name = json.dumps(rec["on"], ensure_ascii=False)
    if small or (abs(by[0]) < 0.005 and abs(by[1]) < 0.005):
        return '{"on": %s}' % name
    return '{"on": %s, "by": [%s, %s]}' % (name, number(by[0]), number(by[1]))


def same(a, b):
    """Two points alike: the app records its pixels as f32."""
    return all(abs(float(x) - float(y)) < 1e-3 for x, y in zip(a, b))


def rewrite(text, steps, records):
    """`text` with each point named; and what stayed as it was, and why."""
    pts = points(steps)
    kept = []
    # the steps' own text, past the description
    at = text.find('"steps"')
    cursor = at if at >= 0 else 0
    out = [text[:cursor]]
    recs = list(records)
    for i, (kind, xy, anywhere) in enumerate(pts):
        pattern = re.compile(
            r'"%s"\s*:\s*\[\s*(%s)\s*,\s*(%s)\s*\]' % (kind, NUMBER, NUMBER)
        )
        m = None
        for cand in pattern.finditer(text, cursor):
            if same((cand.group(1), cand.group(2)), xy):
                m = cand
                break
        if m is None:
            kept.append(f"point {i + 1} ({kind} {xy}): not found in the text")
            continue
        rec = recs[i] if i < len(recs) else None
        if rec is None:
            kept.append(f"point {i + 1} ({kind} {xy}): the run never reached it")
        elif rec["point"] != kind or not same(rec["px"], xy):
            kept.append(
                f"point {i + 1} ({kind} {xy}): the run's point {i + 1} was {rec['point']} {rec['px']}"
            )
            # the rest cannot be trusted to line up
            recs = recs[:i]
        elif rec.get("on") is None:
            kept.append(f"point {i + 1} ({kind} {xy}): on nothing named")
        else:
            # on the model: a click, a drag's start, the wheel's point, and
            # a hover just before a click on the same pixel (what it lights
            # is what is clicked); a pointer parked keeps its place in the view
            world = rec.get("world") if kind in ("click", "from", "at") else None
            if kind == "move" and anywhere and i + 1 < len(pts) and i + 1 < len(recs):
                nk, nxy, _ = pts[i + 1]
                nrec = recs[i + 1]
                if nk == "click" and same(nxy, xy) and same(nrec["px"], xy):
                    world = nrec.get("world")
            out.append(text[cursor : m.start()])
            out.append('"%s": %s' % (kind, target(rec, anywhere, world)))
            cursor = m.end()
            continue
        out.append(text[cursor : m.end()])
        cursor = m.end()
    out.append(text[cursor:])
    return "".join(out), kept, len(pts)


def main(argv):
    if len(argv) < 3:
        print(__doc__.strip().split("\n\n")[2], file=sys.stderr)
        return 2
    names = Path(argv[1])
    total = named = 0
    for path in map(Path, argv[2:]):
        text = path.read_text()
        data = json.loads(text)
        steps = data["steps"] if isinstance(data, dict) else data
        rec_path = names / f"{path.stem}.json"
        if not points(steps):
            continue
        if not rec_path.exists():
            print(f"{path}: no names recorded ({rec_path})")
            continue
        records = json.loads(rec_path.read_text())
        new, kept, n = rewrite(text, steps, records)
        json.loads(new)  # still a script
        total += n
        named += n - len(kept)
        if new != text:
            path.write_text(new)
        for k in kept:
            print(f"{path}: {k}")
    print(f"named {named} of {total} window-pixel points")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
