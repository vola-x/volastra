"""What the Flow extension's parts share: where its data goes, the words
for its choices, numbers as the user reads them, and the part's shape.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import datetime
import math
import os
import sys
import uuid
from array import array
from typing import Dict, List, Optional, Tuple

HERE = os.path.dirname(os.path.abspath(__file__))

REPLAY = os.environ.get("EXTENSION_REPLAY") == "1"
DATA = os.environ.get("EXTENSION_DATA") or os.path.join(HERE, ".data")
RECORDINGS = os.path.join(HERE, "recordings")
# a live run is also recorded here (making a recording for the tests)
RECORD_TO = os.environ.get("CAD_FLOW_RECORD")

# Where the air comes from, as the standard views name the part's sides:
# the Front view looks along +Y, so air from the front flows along +Y.
SIDES = [
    ("front", "Front", "+y"),
    ("back", "Back", "-y"),
    ("left", "Left", "+x"),
    ("right", "Right", "-x"),
]
LEVELS = [
    ("coarse", "Coarse", ("Quick: takes a few minutes. The coefficients are accurate to "
                          "about 10%.")),
    ("medium", "Medium", "Smaller cells near the part. Takes several times longer."),
    ("fine", "Fine", "The smallest cells, for final results. Can take an hour or more."),
]
# What a run at each level takes, roughly, on four cores
LEVEL_TIME = {"coarse": "about a minute or two", "medium": "about ten minutes",
              "fine": "an hour or more"}
FLUIDS = [("air", "Air"), ("water", "Water")]
CP_RANGE = (-1.0, 1.0)  # the convention for car bodies
LINE_CP_RANGE = (-0.5, 0.5)  # along streamlines, off the part
# Where streamlines start, and what colours them.
SEEDING = [
    ("part", "Near part", ("Starts the lines just off the part's surface, inside the "
                           "box, so every line passes the part")),
    ("line", "On a line", ("Starts the lines evenly along a line across the flow, like a "
                           "smoke rake")),
]
COLOURS = [
    ("pressure", "Pressure", ("Colours each line by its pressure coefficient: red where "
                              "the pressure is high, blue where it is low, grey in "
                              "undisturbed air")),
    ("speed", "Speed", "Colours each line by the speed of the air, as on the slice"),
]
LINE_COUNTS = (10, 300, 100)  # least, most, default
# Seeds near the part: this far off its surface, in spacings of the flow
# kept round it (``field.Lattice``): far enough to be in the air the run
# resolved, near enough that the line is turned by the part.
SEED_OFFSET = (0.8, 2.5)
BOX_FACES = [  # handle, axis, end, what the status bar calls it
    ("x-", 0, 0, "left"), ("x+", 0, 1, "right"),
    ("y-", 1, 0, "front"), ("y+", 1, 1, "back"),
    ("z-", 2, 0, "bottom"), ("z+", 2, 1, "top"),
]
AXES = {"+x": (1.0, 0.0, 0.0), "-x": (-1.0, 0.0, 0.0), "+y": (0.0, 1.0, 0.0),
        "-y": (0.0, -1.0, 0.0)}


def direction_of(side: str) -> str:
    """The axis the air flows along when it comes from `side`."""
    return dict((k, d) for k, _, d in SIDES).get(side, "+y")


def new_id(prefix: str) -> str:
    return "%s%s" % (prefix, uuid.uuid4().hex[:10])


# -- time -------------------------------------------------------------------

# Replays (tests, the harness) stamp reports from a fixed morning, a minute
# apart, so what the tree says does not change from one run to the next.
_REPLAY_DAY = datetime.datetime(2026, 10, 16, 9, 55)
_replay_stamps = [0]


def now() -> datetime.datetime:
    """The time a report is stamped with."""
    if REPLAY:
        _replay_stamps[0] += 1
        return _REPLAY_DAY + datetime.timedelta(minutes=_replay_stamps[0] - 1)
    return datetime.datetime.now().replace(second=0, microsecond=0)


def today() -> datetime.date:
    return _REPLAY_DAY.date() if REPLAY else datetime.date.today()


def stamp(t: datetime.datetime) -> str:
    return t.strftime("%Y-%m-%d %H:%M")


def parse_stamp(text: Optional[str]) -> Optional[datetime.datetime]:
    if not text:
        return None
    try:
        return datetime.datetime.strptime(text, "%Y-%m-%d %H:%M")
    except ValueError:
        return None


def when_short(text: Optional[str]) -> str:
    """A report's time as its row says it: the time today, "Yesterday", or
    the day ("14 Oct", with the year when it is not this one)."""
    t = parse_stamp(text)
    if t is None:
        return "Earlier"
    day = today()
    if t.date() == day:
        return t.strftime("%H:%M")
    if t.date() == day - datetime.timedelta(days=1):
        return "Yesterday"
    if t.year == day.year:
        return "%d %s" % (t.day, t.strftime("%b"))
    return "%d %s %d" % (t.day, t.strftime("%b"), t.year)


def when_long(text: Optional[str]) -> str:
    """A report's time as its pane's heading says it: "16 Oct 09:55"."""
    t = parse_stamp(text)
    if t is None:
        return "an earlier run"
    if t.year == today().year:
        return "%d %s %s" % (t.day, t.strftime("%b"), t.strftime("%H:%M"))
    return "%d %s %d %s" % (t.day, t.strftime("%b"), t.year, t.strftime("%H:%M"))


def minutes(seconds: float) -> str:
    seconds = max(0, int(round(seconds)))
    return "%d:%02d" % (seconds // 60, seconds % 60)


# -- numbers ----------------------------------------------------------------


def le_bytes(a: array) -> bytes:
    """An array's bytes, little-endian whatever the machine."""
    if sys.byteorder == "big":
        a = array(a.typecode, a)
        a.byteswap()
    return a.tobytes()


def fmt(v: float, digits: int = 3) -> str:
    """A number with `digits` significant figures, no exponent for
    ordinary sizes."""
    if v == 0 or not math.isfinite(v):
        return "0" if v == 0 else "—"
    mag = int(math.floor(math.log10(abs(v))))
    decimals = max(0, digits - 1 - mag)
    return "%.*f" % (decimals, v)


def big(v: float, digits: int = 3) -> str:
    """A large number as people write it: `digits` significant figures
    and thousands apart, never an exponent (a Reynolds number of
    842,000, not 8.42e+05). Small ones as ``fmt``."""
    if not math.isfinite(v) or abs(v) < 1000:
        return fmt(v, digits)
    mag = int(math.floor(math.log10(abs(v))))
    step = 10 ** max(0, mag - digits + 1)
    return format(int(round(v / step) * step), ",")


def decimals_for(v: Optional[float], digits: int = 4) -> int:
    if not v or not math.isfinite(v):
        return 3
    mag = int(math.floor(math.log10(abs(v))))
    return max(0, min(8, digits - 1 - mag))


def thin(xs: list, n: int = 120) -> list:
    """At most `n` points, the last kept: a long run's history stays a
    small state."""
    if len(xs) <= n:
        return list(xs)
    step = len(xs) / float(n)
    return [xs[int(i * step)] for i in range(n)] + [xs[-1]]


# -- the part ---------------------------------------------------------------


def smooth(values: array, triangles, rounds: int = 2) -> array:
    """Each point's value averaged with its neighbours' along the part's
    triangles, `rounds` times. The samples are the flow mesh's faces,
    coarser than the part's triangles: a nearest sample per point paints
    patches; a couple of rounds turn them into the field they sample."""
    n = len(values)
    v = array("f", values)
    for _ in range(rounds):
        total = array("d", v)
        count = array("d", [1.0]) * n
        for i in range(0, len(triangles) - 2, 3):
            a, b, c = triangles[i], triangles[i + 1], triangles[i + 2]
            va, vb, vc = v[a], v[b], v[c]
            total[a] += vb + vc
            total[b] += va + vc
            total[c] += va + vb
            count[a] += 2.0
            count[b] += 2.0
            count[c] += 2.0
        v = array("f", [total[i] / count[i] for i in range(n)])
    return v


def box_of(mesh) -> Optional[List[List[float]]]:
    """A mesh's box, ``[lo, hi]`` (part frame, mm); None when empty. Kept
    on the mesh: Forces asks at every view."""
    done = getattr(mesh, "_box", None)
    if done is not None:
        return done
    pos = mesh.positions
    if len(pos) < 3:
        return None
    done = [[float(min(pos[i::3])) for i in range(3)], [float(max(pos[i::3])) for i in range(3)]]
    try:
        mesh._box = done
    except AttributeError:  # a mesh that takes no attributes: measured again next time
        pass
    return done


def creased(mesh, angle: float = 40.0) -> Tuple[array, array]:
    """A mesh's points and triangles to draw in one colour (a run's part
    as it was): a point where faces meet at more than
    ``angle`` degrees (a box's edge, a wing's trailing edge) is split, one
    per side, so the view's smooth shading keeps the edge sharp rather
    than rounding it over. Kept on the mesh: made once."""
    done = getattr(mesh, "_creased", None)
    if done is not None:
        return done
    pos, tri = mesh.positions, mesh.triangles
    limit = math.cos(math.radians(angle))
    out_pos = array("f", pos)
    out_tri = array("I", tri)
    # each point's sides: the normal of the first triangle of each, and
    # the point that side uses
    sides: Dict[int, list] = {}
    for t in range(0, len(tri) - 2, 3):
        a, b, c = 3 * tri[t], 3 * tri[t + 1], 3 * tri[t + 2]
        ux, uy, uz = pos[b] - pos[a], pos[b + 1] - pos[a + 1], pos[b + 2] - pos[a + 2]
        vx, vy, vz = pos[c] - pos[a], pos[c + 1] - pos[a + 1], pos[c + 2] - pos[a + 2]
        nx, ny, nz = uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx
        size = math.sqrt(nx * nx + ny * ny + nz * nz) or 1.0
        n = (nx / size, ny / size, nz / size)
        for k in range(3):
            v = tri[t + k]
            known = sides.get(v)
            if known is None:
                sides[v] = [(n, v)]
                continue
            for m, at in known:
                if m[0] * n[0] + m[1] * n[1] + m[2] * n[2] >= limit:
                    out_tri[t + k] = at
                    break
            else:
                at = len(out_pos) // 3
                out_pos.extend(pos[3 * v:3 * v + 3])
                known.append((n, at))
                out_tri[t + k] = at
    done = (out_pos, out_tri)
    try:
        mesh._creased = done
    except AttributeError:  # a mesh that takes no attributes: made again next time
        pass
    return done


def shape_of(mesh) -> dict:
    """The part's shape, to tell a run's part from today's: its bodies,
    its box and its surface area. Not the triangles themselves: the same
    part tessellates a little differently from one session to the next (a
    file opened again gave 0.1% more triangles), and that is not a change
    to the part (``same_shape`` allows for it)."""
    pos, tri = mesh.positions, mesh.triangles
    if len(pos) < 3:
        return {"bodies": sorted(mesh.bodies), "lo": [0, 0, 0], "hi": [0, 0, 0], "area": 0.0}
    lo = [float(min(pos[i::3])) for i in range(3)]
    hi = [float(max(pos[i::3])) for i in range(3)]
    area = 0.0
    for t in range(0, len(tri) - 2, 3):
        a, b, c = 3 * tri[t], 3 * tri[t + 1], 3 * tri[t + 2]
        ux, uy, uz = pos[b] - pos[a], pos[b + 1] - pos[a + 1], pos[b + 2] - pos[a + 2]
        vx, vy, vz = pos[c] - pos[a], pos[c + 1] - pos[a + 1], pos[c + 2] - pos[a + 2]
        cx, cy, cz = uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx
        area += 0.5 * math.sqrt(cx * cx + cy * cy + cz * cz)
    return {"bodies": sorted(mesh.bodies), "lo": lo, "hi": hi, "area": area}


def same_shape(a: dict, b: dict) -> bool:
    """Within a tessellation's differences: the box to 0.2 mm, the area to
    0.5%, as many bodies. Not their names: a run keeps its bodies by id
    (its setup's ``bodies``), and a body renamed after it is the same body
    in the same air; by name every run of it said the part had changed
    and hid its streamlines and pressure."""
    if len(a.get("bodies") or []) != len(b.get("bodies") or []):
        return False
    for k in ("lo", "hi"):
        if any(abs(x - y) > 0.2 for x, y in zip(a.get(k, []), b.get(k, []))):
            return False
    aa, ba = a.get("area", 0.0), b.get("area", 0.0)
    return abs(aa - ba) <= 0.005 * max(aa, ba, 1e-9)


def solids(part: dict) -> List[dict]:
    return [b for b in part.get("bodies", []) if b.get("kind") == "solid"]


def body_name(part: dict, body: str) -> str:
    for b in part.get("bodies", []):
        if b.get("id") == body:
            return b.get("name") or body
    return body
