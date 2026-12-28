"""The part's bodies cut across a span from its triangle mesh, in Flow's
own process: ``part.sections``' answer made from
``part.mesh``, for a Flight simulation's live balance
(``sims.FlightSimulation.find_balance``).

``part.sections`` is the engine's exact cut (OCCT's sections of the
bodies' B-rep): 20 to 30 s on a real aircraft's detailed wing, and the
engine does one thing at a time, so every pick in the part's tab waited
behind a balance nobody had asked for yet. ``part.mesh`` is the view's
mesh (0.05 mm), which the app hands over without asking the engine; cut
here, a section is within that of the exact one, and a real aircraft's
wing is cut in a fraction of a second of Flow's own time. The Flight
Analysis, which runs only when asked, keeps the engine's exact cut.

The answer is shaped as ``part.sections``', so ``aircraft.planform``, ``aircraft.fins_from`` and
``aircraft.control_surfaces`` read it unchanged: ``span`` (a unit
vector), the bodies' ``extent`` along it, the ``kinks``, ``simplified``,
and per station each body's outlines: closed polylines of points in the
part's frame (mm), the first point not repeated at the end.

How a station is cut (``_Cut``):

- A vertex is behind the station's plane when its distance along the
  span is less than the station's, else ahead: one on the plane (within
  SNAP of the extent of it) counts as ahead, so a plane through a
  vertex, or along a face lying in it (a bay's side, the seam between a
  wing's halves), cuts as just behind it would, and every triangle it
  meets it cuts across two edges, never a corner.
- Each such triangle gives a segment between its two crossings; a
  crossing is named by its edge (behind vertex, ahead vertex), so the
  triangles either side of an edge share it, and a body's segments chain
  into loops (``_chains``).
- The view's mesh is one piece only where faces share their edges'
  points. A face meshed on its own (Velarium's B-spline faces) leaves a seam a chain stops at, a face the mesher gave up on
  a hole: chains are joined end to end, the nearest ends first, across
  at most JOIN of the cut's size (``_join``); a gap left wider stays
  open, and an open outline is not read as a section.

Where (``sections``, stations not given): the engine's rule
(``default_stations``): the extent's middle, its ends just inside, every
twentieth of it, and either side of each kink, 0.05% of the extent
apart. The engine's kinks are the corners of the bodies' B-rep on their
outline seen from above (a planform's, a bay's side, a rib's); a mesh
has no corners of its own (every vertex is one), so here they are each
body's ends along the span: a control surface's ends, a wing's root and
tip. A crank inside one body is cut at the twentieths as the rest of the
wing. The showcase's neutral point comes 0.14 mm ahead of the exact
cut's (its winglets' curl read a station apart), and a real aircraft's panel says the same as it did.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import math
from bisect import bisect_right
from itertools import compress, repeat
from operator import add, eq, lt
from typing import Dict, List, Optional, Sequence, Tuple

# The engine's default stations, kept the same so the quick estimate cuts where the Flight
# Analysis does: one every twentieth of the extent,...
SECTION_STEP = 1.0 / 20.0
# ... a kink's two cuts this share of the extent apart, ...
SECTION_GAP = 0.0005
# ... kinks closer than this share of the extent one run ...
SECTION_MERGE = 0.002
# ... and never more than this many stations.
SECTION_MAX_STATIONS = 200
# A vertex this share of the extent from a station is on it (``_Cut.cut``).
SNAP = 1e-5
# Chains stopped at a seam or a hole in the mesh are joined end to end
# across at most this share of the body's cut there (its box's
# diagonal): a seam's gap is a hundredth of a millimetre, a face the
# mesher left out (a control surface's nose) a few hundredths of the cut.
JOIN = 0.25

Point = Tuple[float, float, float]


def _unit(v: Sequence[float]) -> List[float]:
    n = math.sqrt(sum(float(c) * float(c) for c in v))
    if not n > 0.0:
        raise ValueError("the span direction has no length")
    return [float(c) / n for c in v]


def default_stations(lo: float, hi: float, kinks: Sequence[Tuple[float, float]],
                     most: int = SECTION_MAX_STATIONS) -> Tuple[List[float], bool]:
    """Where to cut a span from ``lo`` to ``hi`` (mm) with corners at
    ``kinks`` (runs, each its first and last), as the engine does
    (``evaluate.default_stations``): its middle, its ends just inside,
    every twentieth of it, and either side of each run; never more than
    ``most``: past it, the two runs closest together are one, until
    within. Returns the stations and whether runs were made."""
    size = hi - lo
    if not size > 0.0:
        return [lo], False
    gap = SECTION_GAP * size
    n = int(round(1.0 / SECTION_STEP))
    base = [0.5 * (lo + hi), lo + gap, hi - gap] + [lo + size * i / n for i in range(1, n)]
    runs = sorted((float(a), float(b)) for a, b in kinks)
    while True:
        out = list(base)
        for a, b in runs:
            out += [a - gap, b + gap]
        out = sorted(s for s in out if lo + 0.5 * gap <= s <= hi - 0.5 * gap)
        merged: List[float] = []
        for s in out:
            if merged and s - merged[-1] < 0.25 * gap:
                continue
            merged.append(s)
        if len(merged) <= most or len(runs) < 2:
            return merged, len(runs) < len(kinks)
        i = min(range(len(runs) - 1), key=lambda j: runs[j + 1][0] - runs[j][1])
        runs[i:i + 2] = [(runs[i][0], runs[i + 1][1])]


def _along(positions, span: Sequence[float]) -> List[float]:
    """Each vertex's distance along ``span`` (a unit vector), mm; a span
    along an axis reads that coordinate (Flow's always are)."""
    for axis in range(3):
        if abs(abs(span[axis]) - 1.0) < 1e-12:
            got = positions[axis::3]
            return list(got) if span[axis] > 0 else [-v for v in got]
    sx, sy, sz = span
    return [sx * x + sy * y + sz * z for x, y, z in zip(positions[0::3], positions[1::3], positions[2::3])]


class NotInPart(ValueError):
    """The part's mesh has none of the bodies to cut."""


class _Cut:
    """Some bodies of a mesh read along a span: each vertex's distance
    along it, and each of the bodies' triangles (its corners, their
    distances, the lowest and highest, its body: an index into ``ids``).
    The lists are flat and walked by C (``map``, ``compress``): a real
    aircraft's wing is hundreds of thousands of triangles, and only those
    a station crosses are Python's to cut."""

    def __init__(self, mesh, ids: Sequence[str], bodies: Sequence[str], span: Sequence[float]):
        wanted = set(bodies)
        keep = {k for k, i in enumerate(ids) if i in wanted}
        if not keep:
            raise NotInPart("none of those bodies is in the part")
        self.ids = list(ids)
        self.pos = mesh.positions
        tri = mesh.triangles
        owners = mesh.body_of_triangle or [0] * (len(tri) // 3)
        t0, t1, t2 = tri[0::3], tri[1::3], tri[2::3]
        if len(keep) < len(ids):
            sel = [k for k, b in enumerate(owners) if b in keep]
            t0 = list(map(t0.__getitem__, sel))
            t1 = list(map(t1.__getitem__, sel))
            t2 = list(map(t2.__getitem__, sel))
            self.owner = list(map(owners.__getitem__, sel))
        else:
            self.owner = list(owners)
        if not self.owner:
            raise NotInPart("none of those bodies is in the part")
        self.t0, self.t1, self.t2 = list(t0), list(t1), list(t2)
        along = _along(self.pos, span).__getitem__
        self.a0 = list(map(along, self.t0))
        self.a1 = list(map(along, self.t1))
        self.a2 = list(map(along, self.t2))
        self.lo = list(map(min, self.a0, self.a1, self.a2))
        self.hi = list(map(max, self.a0, self.a1, self.a2))

    def extent(self) -> Tuple[float, float]:
        return min(self.lo), max(self.hi)

    def body_extents(self) -> Dict[int, Tuple[float, float]]:
        """Each body's extent along the span, by its index in ``ids``."""
        out: Dict[int, Tuple[float, float]] = {}
        for b in set(self.owner):
            out[b] = (min(compress(self.lo, map(eq, self.owner, repeat(b)))),
                      max(compress(self.hi, map(eq, self.owner, repeat(b)))))
        return out

    def cut(self, ks: Sequence[float], snap: float) -> Tuple[Dict[Tuple[int, int], List[Tuple[int, int]]],
                                                              Dict[int, Dict[int, Point]]]:
        """The segments at each of ``ks`` (sorted), by (station index,
        body): pairs of crossings, each named by its edge (behind vertex
        times the vertex count, plus the ahead vertex); and each
        station's crossings' points by name. A vertex within ``snap`` of
        a station is on it: a face meshed on its own meets its neighbour
        a rounding apart (the showcase's wing halves at its middle, 9e-7
        mm), and a plane between them cut neither."""
        first = list(map(bisect_right, repeat(ks), map(add, self.lo, repeat(snap))))
        last = list(map(bisect_right, repeat(ks), map(add, self.hi, repeat(snap))))
        segs: Dict[Tuple[int, int], List[Tuple[int, int]]] = {}
        points: Dict[int, Dict[int, Point]] = {s: {} for s in range(len(ks))}
        pos = self.pos
        nv = len(pos) // 3
        t0, t1, t2, a0, a1, a2, owner = self.t0, self.t1, self.t2, self.a0, self.a1, self.a2, self.owner
        # the triangles with a station in (lowest, highest] (moved by the
        # snap): a corner behind it, one ahead of it or on it
        for i in compress(range(len(first)), map(lt, first, last)):
            va, vb, vc = t0[i], t1[i], t2[i]
            sa, sb, sc = a0[i], a1[i], a2[i]
            b = owner[i]
            for s in range(first[i], last[i]):
                k = ks[s]
                edge = k - snap
                # the corner alone on its side: the crossings are on its
                # two edges
                ba, bb = sa < edge, sb < edge
                if ba == bb:
                    lone, sl, p, sp, q, sq, behind = vc, sc, va, sa, vb, sb, sc < edge
                elif ba == (sc < edge):
                    lone, sl, p, sp, q, sq, behind = vb, sb, va, sa, vc, sc, bb
                else:
                    lone, sl, p, sp, q, sq, behind = va, sa, vb, sb, vc, sc, ba
                got = points[s]
                pair = []
                for o, so in ((p, sp), (q, sq)):
                    if behind:
                        u, su, w, sw = lone, sl, o, so
                    else:
                        u, su, w, sw = o, so, lone, sl
                    key = u * nv + w
                    if key not in got:
                        # on the plane: the vertex itself
                        t = 1.0 if sw <= k + snap else (k - su) / (sw - su)
                        x0, y0, z0 = pos[3 * u], pos[3 * u + 1], pos[3 * u + 2]
                        got[key] = (x0 + t * (pos[3 * w] - x0), y0 + t * (pos[3 * w + 1] - y0),
                                    z0 + t * (pos[3 * w + 2] - z0))
                    pair.append(key)
                one = segs.get((s, b))
                if one is None:
                    segs[(s, b)] = [(pair[0], pair[1])]
                else:
                    one.append((pair[0], pair[1]))
        return segs, points


def _chains(segs: Sequence[Tuple[int, int]]) -> List[Tuple[List[int], bool]]:
    """Segments (pairs of crossings) chained where they share a
    crossing: each chain its crossings in order, and whether it closes."""
    at: Dict[int, List[int]] = {}
    for i, (a, b) in enumerate(segs):
        at.setdefault(a, []).append(i)
        at.setdefault(b, []).append(i)
    used = [False] * len(segs)

    def step(end: int) -> Optional[int]:
        for j in at[end]:
            if not used[j]:
                used[j] = True
                a, b = segs[j]
                return b if a == end else a
        return None

    out = []
    for i, (a, b) in enumerate(segs):
        if used[i]:
            continue
        used[i] = True
        chain = [a, b]
        closed = False
        while True:
            nxt = step(chain[-1])
            if nxt is None:
                break
            if nxt == chain[0]:
                closed = True
                break
            chain.append(nxt)
        if not closed:
            back = []
            end = chain[0]
            while True:
                nxt = step(end)
                if nxt is None:
                    break
                back.append(nxt)
                end = nxt
            chain = back[::-1] + chain
        out.append((chain, closed))
    return out


def _join(chains: Sequence[List[Point]], reach: float) -> List[Tuple[List[Point], bool]]:
    """Open chains (their points) joined end to end, the nearest pair of
    ends first, across at most ``reach`` (a chain's own two ends too,
    closing it): each comes back with whether it closes."""
    ends = [(i, e) for i in range(len(chains)) for e in (0, 1)]

    def point(n: int) -> Point:
        i, e = ends[n]
        return chains[i][-1] if e else chains[i][0]

    pairs = []
    for m in range(len(ends)):
        for n in range(m + 1, len(ends)):
            if ends[m][0] == ends[n][0] and len(chains[ends[m][0]]) < 3:
                continue
            d = math.dist(point(m), point(n))
            if d <= reach:
                pairs.append((d, m, n))
    pairs.sort()
    link: Dict[int, int] = {}
    for _, m, n in pairs:
        if m not in link and n not in link:
            link[m], link[n] = n, m
    # an end is 2 i (chain i's first point) or 2 i + 1 (its last); each
    # chain is walked in from one end and out at the other
    out = []
    seen = [False] * len(chains)
    for i in range(len(chains)):
        if seen[i]:
            continue
        start = 2 * i
        while start in link:  # back to an end not joined, or round
            start = link[start] ^ 1
            if start == 2 * i:
                break
        pts: List[Point] = []
        into = start
        closed = False
        while True:
            c = into // 2
            seen[c] = True
            pts.extend(chains[c] if into % 2 == 0 else chains[c][::-1])
            out_end = into ^ 1
            nxt = link.get(out_end)
            if nxt is None:
                break
            if nxt == start:
                closed = True
                break
            into = nxt
        out.append((pts, closed))
    return out


def _tidy(points: List[Point], tiny: float) -> List[Point]:
    """Points within ``tiny`` of the one before dropped (a plane through
    a vertex crosses each of its edges there)."""
    out = points[:1]
    for p in points[1:]:
        q = out[-1]
        if abs(p[0] - q[0]) > tiny or abs(p[1] - q[1]) > tiny or abs(p[2] - q[2]) > tiny:
            out.append(p)
    return out


def sections(mesh, ids: Sequence[str], bodies: Sequence[str], span: Sequence[float],
             stations: Optional[Sequence[float]] = None) -> dict:
    """``part.sections``' answer for ``bodies`` (ids) cut from ``mesh``
    (``flow.PartMesh``; ``ids`` its bodies' ids in its order) across
    ``span`` (a direction in the part's frame) at ``stations`` (mm along
    it; None: the engine's spacing with each body's ends as kinks).
    Raises ValueError when none of the bodies is in the mesh."""
    span = _unit(span)
    cut = _Cut(mesh, ids, bodies, span)
    lo, hi = cut.extent()
    runs: List[Tuple[float, float]] = []
    simplified = False
    if stations is None:
        near = SECTION_MERGE * (hi - lo)
        for k in sorted(k for e in cut.body_extents().values() for k in e if lo + near < k < hi - near):
            if runs and k - runs[-1][0] < near:
                runs[-1] = (runs[-1][0], k)
            else:
                runs.append((k, k))
        ks, simplified = default_stations(lo, hi, runs)
    else:
        ks = sorted(float(s) for s in stations)
    segs, points = cut.cut(ks, SNAP * max(hi - lo, 1.0))
    tiny = 1e-7 * max(hi - lo, 1.0)
    found: Dict[int, List[dict]] = {}
    for (s, b) in sorted(segs):
        pts = points[s]
        closed, open_ = [], []
        for chain, shut in _chains(segs[(s, b)]):
            (closed if shut else open_).append([pts[c] for c in chain])
        if open_:
            every = [p for c in open_ + closed for p in c]
            size = math.dist([min(p[i] for p in every) for i in range(3)], [max(p[i] for p in every) for i in range(3)])
            joined = _join(open_, JOIN * size)
        else:
            joined = []
        for p, shut in [(c, True) for c in closed] + joined:
            p = _tidy(p, tiny)
            if shut and len(p) > 1 and math.dist(p[0], p[-1]) <= tiny:
                p = p[:-1]
            if len(p) < 3:
                continue
            found.setdefault(s, []).append({"body": cut.ids[b], "closed": shut, "points": [list(q) for q in p]})
    return {"span": span, "extent": [lo, hi], "kinks": [a for a, _ in runs], "simplified": simplified,
            "stations": [{"at": k, "outlines": found.get(s, [])} for s, k in enumerate(ks)]}
