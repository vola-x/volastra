"""The planform, and the wings as an engine sees them.

Responsibilities:

- ``part_to_aircraft`` / ``aircraft_to_part``: points between the part's
  frame (millimetres, Z up, the air along one of its axes, as a Flow
  study says) and aircraft axes (metres; see ``model``). The aircraft
  axes are the wind tunnel's canonical frame (``flow.geometry.Frame``):
  x along the air, z up, so y is the pilot's right.
- ``reference``: the main wing's planform area (seen from above), span,
  mean aerodynamic chord and where its leading edge is, exactly for
  wings whose chord and leading edge run straight between stations.
- ``configure``: each wing's stations with the control surfaces turned:
  stations added where a surface starts and ends (two, a small gap
  apart, so the deflection starts sharply instead of fading in over the
  panel next to it), the airfoils between them blended, and the ones on
  a surface deflected about its hinge where the hinge crosses them. Left
  and right halves come out separately (an aileron deflects them
  differently) but at mirrored stations. Fins come out as they are, a
  pair mirrored; a fin that grows from a wing's tip (a winglet,
  ``Wing.joins``) starts at that tip, so the curl is a panel of it.
- ``join_fins``: joins each fin whose first station is near a wing's tip
  to it; ``semispan``: the length engines share their strips along.
- ``fins_from_sections``: fins and pairs of winglets from the kernel's
  cuts across their own span (``fin_up``): plate fins' four-point cuts
  read, a plate's flange and its slots and a winglet's curl left for the
  engines to bridge, one fin a run of cuts;
  ``fin_stations``: where a fin stands on a wing, which ``configure``
  gives a station there.
- ``rake_tip``: a raked tip's cuts (their fronts a face, the last
  slivers) read for where they are, with the last whole section.

Why the engine gets deflected airfoils rather than a hinge to rotate:
not every engine can take a hinge (flow5's scripts read only an
airfoil's points, its flaps are set in its own editor), and a
deflection in the geometry is the same thing for all of them. The cost
is one engine case per deflection, each a second or so.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Sequence, Tuple

from flow.geometry import Frame

from .model import Aircraft, Airfoil, ControlSurface, Reference, Station, Vec3, Wing
from .sections import (
    blend,
    deflect,
    MIN_GAP,
    MIN_GAP_CHORD,
    dihedral_of,
    hinge_at,
    section_angle,
    simplify,
    station_from_outline,
    thickness,
)

MM = 0.001

# The spanwise gap between the station just outside a control surface's
# end and the one just inside, as a fraction of the half span: small
# enough that the step looks sharp to the engine, large enough that its
# panels are not degenerate.
EDGE_GAP = 0.004
# Cuts closer than this share of that gap are one (``configure``): the
# same edge on the two sides a micrometre apart (a wing cut from its mesh
# is symmetric to the mesh's f32) made a strip of no
# width, and the lattice's matrix near singular: the showcase's pitch
# power came out -0.133 per degree for +0.026.
CUT_MERGE = 0.1


def _frame(direction: str) -> Frame:
    return Frame(direction)


def part_to_aircraft(point: Sequence[float], direction: str) -> Vec3:
    """A point of the part (mm, the part's frame) in aircraft axes (m).
    ``direction``: the part's axis the air moves along, nose to tail
    ("+y" when the nose points to -Y, as the showcase's)."""
    x, y, z = _frame(direction).vector_to_canonical(point)
    return (x * MM, y * MM, z * MM)


def aircraft_to_part(point: Sequence[float], direction: str) -> Vec3:
    """The inverse of ``part_to_aircraft``: aircraft axes (m) to the
    part's frame (mm), for markers drawn on the part."""
    x, y, z = _frame(direction).vector_to_part(point)
    return (x / MM, y / MM, z / MM)


# ----------------------------------------------------------------- reference


def _projected(station: Station) -> Tuple[float, float, float]:
    """(y, leading edge x, chord) seen from above."""
    lx = station.leading_edge[0]
    tx = station.trailing_edge[0]
    return station.leading_edge[1], min(lx, tx), abs(tx - lx)


def reference(aircraft: Aircraft) -> Reference:
    """The reference values from the main wings (all of kind "main"):
    area and span seen from above, and the mean aerodynamic chord,
    (2/S) integral of c^2 dy, with its leading edge at (2/S) integral of
    c x_le dy and y at (2/S) integral of c y dy. Exact (Simpson's rule on
    each quadratic) when chord and leading edge run straight between
    stations."""
    mains = [w for w in aircraft.wings if w.kind == "main"] or aircraft.wings[:1]
    area = 0.0
    c2 = 0.0
    cx = 0.0
    cy = 0.0
    cz = 0.0
    ymin, ymax = float("inf"), -float("inf")
    for w in mains:
        pts = [_projected(s) for s in w.stations]
        zs = [s.leading_edge[2] for s in w.stations]
        halves = 2.0 if w.symmetric else 1.0
        for (y0, x0, c0), (y1, x1, c1), z0, z1 in zip(pts, pts[1:], zs, zs[1:]):
            dy = abs(y1 - y0)
            ym, xm, cm, zm = 0.5 * (y0 + y1), 0.5 * (x0 + x1), 0.5 * (c0 + c1), 0.5 * (z0 + z1)

            def simpson(f0, fm, f1):
                return dy / 6.0 * (f0 + 4.0 * fm + f1)

            area += halves * simpson(c0, cm, c1)
            c2 += halves * simpson(c0 * c0, cm * cm, c1 * c1)
            cx += halves * simpson(c0 * x0, cm * xm, c1 * x1)
            # y of the MAC: on one half (the other mirrors it)
            cy += simpson(c0 * abs(y0), cm * abs(ym), c1 * abs(y1))
            cz += halves * simpson(c0 * z0, cm * zm, c1 * z1)
            for y in (y0, y1):
                ymin, ymax = min(ymin, y), max(ymax, y)
                if w.symmetric:
                    ymin, ymax = min(ymin, -y), max(ymax, -y)
    if area <= 0.0:
        raise ValueError("the main wing has no area")
    sym = all(w.symmetric for w in mains)
    mac = c2 / area
    y_mac = cy / (area / 2.0 if sym else area)
    return Reference(area, ymax - ymin, mac, (cx / area, y_mac, cz / area))


# --------------------------------------------------------------- configured


@dataclass
class ConfiguredWing:
    """A wing ready for an engine: its stations from the root out on the
    right half and on the left (mirrored: ``Station.mirrored``), each
    with its airfoil as deflected there. ``left`` is None when the wing
    is not symmetric (a fin on the plane of symmetry: ``right`` is all
    of it). ``surfaces_right[i]`` names the control surface station i of
    the right half is on ("" none), ``surfaces_left`` the left's.
    ``joins``: the wing whose tip this one grows from; its first station
    is then that wing's last, so the curl between is in it."""

    name: str
    kind: str
    symmetric: bool
    right: List[Station]
    left: Optional[List[Station]] = None
    surfaces_right: List[str] = field(default_factory=list)
    surfaces_left: List[str] = field(default_factory=list)
    joins: str = ""

    @property
    def mirrored(self) -> bool:
        """Both halves the same (no aileron-like deflection)."""
        if self.left is None:
            return True
        return all(a.airfoil.points == b.airfoil.points for a, b in zip(self.right, self.left))


def deflections(aircraft: Aircraft, inputs: Dict[str, float]) -> Dict[str, float]:
    """Each control surface's deflection (degrees, trailing edge down)
    for the pilot's inputs (``{"pitch": 5}``), through its mix. A name
    in ``inputs`` that is a control surface's sets it directly."""
    out: Dict[str, float] = {}
    for c in aircraft.controls:
        d = sum(gain * inputs.get(k, 0.0) for k, gain in c.mix.items())
        d += inputs.get(c.name, 0.0)
        out[c.name] = d
    return out


def _at(stations: Sequence[Station], y: float) -> Station:
    """The wing's station at |y| = y, straight between the given ones."""
    ys = [abs(s.leading_edge[1]) for s in stations]
    if y <= ys[0]:
        return stations[0]
    if y >= ys[-1]:
        return stations[-1]
    for i in range(len(ys) - 1):
        if ys[i] <= y <= ys[i + 1]:
            a, b = stations[i], stations[i + 1]
            t = (y - ys[i]) / (ys[i + 1] - ys[i]) if ys[i + 1] > ys[i] else 0.0
            le = tuple(pa + t * (pb - pa) for pa, pb in zip(a.leading_edge, b.leading_edge))
            name = a.airfoil.name if a.airfoil.points == b.airfoil.points else ""
            foil = a.airfoil if a.airfoil.points == b.airfoil.points else blend(a.airfoil, b.airfoil, t, name)
            le = (le[0], math.copysign(y, a.leading_edge[1] if a.leading_edge[1] else 1.0), le[2])
            twist = a.twist + t * (b.twist - a.twist)
            return Station(le, a.chord + t * (b.chord - a.chord), twist, foil, a.dihedral + t * (b.dihedral - a.dihedral))
    return stations[-1]


def span_length(stations: Sequence[Station]) -> float:
    """How far the stations' leading edges run across the flight
    direction (m): a half wing's span along its dihedral, a fin's
    height."""
    return sum(
        math.hypot(b.leading_edge[1] - a.leading_edge[1], b.leading_edge[2] - a.leading_edge[2])
        for a, b in zip(stations, stations[1:])
    )


def semispan(aircraft: Aircraft) -> float:
    """The main wing's half span along its dihedral (m; the whole span
    of one that is not mirrored): the length engines share their strips
    along, so a fin gets them as densely as the wing."""
    mains = [w for w in aircraft.wings if w.kind == "main"] or aircraft.wings[:1]
    w = mains[0]
    return span_length(w.stations) or 1.0


# Where a fin's cuts (each at one height) are not its sections: a cut
# through a plate fin's flange where it clamps the wing, or through a
# winglet's curl, is fat: both its thickness in chords and its thickness
# itself more than CURL_THICKNESS times the median of the fin's cuts' (a
# plate's thickness in chords grows as its chord shrinks, a tapered
# winglet's thickness itself shrinks), or thicker than NUB_THICKNESS in
# chords at all (a plate's rounded corner cut across). And where the fin
# leans more than CURL_LEAN degrees from upright between two cuts, the
# level cuts slice along its surface rather than across it: the curl,
# which the engines bridge from the wing's tip (``Wing.joins``). The fin
# is the runs of cuts between those.
CURL_THICKNESS = 1.25
NUB_THICKNESS = 0.3
CURL_LEAN = 45.0
# Runs shorter than this share of a body's longest are left out (the
# plate behind a wing's trailing edge between its flange and the wing).
SHORT_RUN = 0.5


# A cut whose front is a face at least this tall (in chords: a raked
# tip's end face cut across) truncates its section:
# any face ``sections.read_outline`` finds (a thin section cut far back
# leaves a face of under 1% of what is left of its chord).
RAKED_FACE = 0.005


def rake_tip(
    stations: Sequence[Station], faces: Sequence[float], slivers: Sequence[Sequence[Vec3]] = ()
) -> Tuple[List[Station], int]:
    """A half wing's stations (from the root out; ``faces`` each one's
    front face in chords, ``sections.read_station``) with a raked tip
    read for what it is. A tip whose end face is
    raked (it runs back from the leading edge to the trailing edge's
    tip) is cut along the flight through that face: those cuts' fronts
    are the face, their sections truncated airfoils, and the last are
    slivers too small to read (``slivers``: their outlines, aircraft
    axes). Each cut past the last whole section keeps where its front
    and its trailing edge are (its true chord ends on the raked edge)
    and takes that whole section's shape and twist; a sliver's front and
    back are its outline's. Read as they were, a corner of the face made
    a twisted nose and the slivers were left out, so the span stopped
    short. Returns the stations and how many past the whole section were
    raked."""
    out = list(stations)
    last = max((k for k, f in enumerate(faces) if f < RAKED_FACE), default=None)
    if last is None or (last == len(out) - 1 and not slivers):
        return out, 0
    whole = out[last]
    tw = math.radians(whole.twist)

    def raked(front: float, chord: float, te_z: float, y: float) -> Station:
        # the trailing edge where the cut has it, the chord line at the
        # whole section's twist
        return Station((front, y, te_z + chord * math.sin(tw)), chord, whole.twist, whole.airfoil, whole.dihedral)

    tip = [raked(s.leading_edge[0], s.chord, s.trailing_edge[2], s.leading_edge[1]) for s in out[last + 1:]]
    y_last = (tip[-1] if tip else whole).leading_edge[1]
    for pts in sorted(slivers, key=lambda o: sum(p[1] for p in o) / len(o)):
        y = sum(p[1] for p in pts) / len(pts)
        front = min(p[0] for p in pts)
        back = max(pts, key=lambda p: p[0])
        if y > y_last and back[0] - front > 0.0:
            tip.append(raked(front, back[0] - front, back[2], y))
            y_last = y
    return out[: last + 1] + tip, len(tip)


def fin_up(direction: str) -> List[float]:
    """The aircraft's up (z) in the part's frame, a unit vector: the
    ``span`` to ask ``part.sections`` to cut a fin or a pair of winglets
    across, in a request of their own (one span a request)."""
    v = aircraft_to_part((0.0, 0.0, 1.0), direction)
    n = math.sqrt(sum(c * c for c in v))
    return [c / n for c in v]


def fins_from_sections(
    result: dict,
    direction: str,
    name: str = "Fin",
    root_offset: float = 0.0,
    bodies: Optional[Sequence[str]] = None,
) -> List[Wing]:
    """Fins, or pairs of winglets, from ``part.sections``' answer for
    their bodies cut across their own span (``fin_up``): each closed
    outline a station across that span (``sections.read_station``, its
    dihedral the span's; a plate's cut, its four corners, read too), the right half's (aircraft y > 0; a fin on the
    plane of symmetry's own when there is none), body by body from the
    bottom up. An outline inside another of the same cut is a hole (a
    slot in a flange) and is left out; of a body's other outlines at one
    height the largest is its section. Each body's cuts split where they
    are not its sections (``CURL_THICKNESS``, ``CURL_LEAN``: a plate's
    flange, a winglet's curl, which the engines bridge from the wing's
    tip, ``Wing.joins``: call ``join_fins`` on the aircraft), and each run
    nearly as long as its longest is a fin: a winglet above its curl, a
    plate fin above the wing and the one below. Stations on the straight
    fin between others, and a kink's pair of cuts, become one
    (``sections.simplify``). A pair (left and right) is one symmetric
    wing. ``root_offset``: the wing's root along the aircraft's y (m), as
    ``aircraft.planform`` found it. One run is called ``name``; two,
    ``name`` below and above; more, numbered from the bottom. Empty when
    there is nothing to fly."""
    span_part = result.get("span") or fin_up(direction)
    span = _unit3(part_to_aircraft(span_part, direction))
    wanted = set(bodies) if bodies is not None else None
    normal = Station((0.0, 0.0, 0.0), 1.0, 0.0, _NO_FOIL, dihedral_of(span)).normal
    by_body: Dict[str, List[Station]] = {}
    middle: Dict[str, List[Station]] = {}
    left = 0
    for cut in result.get("stations") or []:
        outlines = []
        for o in cut.get("outlines") or []:
            if not o.get("closed") or (wanted is not None and o.get("body") not in wanted):
                continue
            pts = [part_to_aircraft(p, direction) for p in o["points"]]
            pts = [(p[0], p[1] - root_offset, p[2]) for p in pts]
            box = (min(p[0] for p in pts), max(p[0] for p in pts),
                   min(_dot3(p, normal) for p in pts), max(_dot3(p, normal) for p in pts))
            outlines.append((o.get("body") or "", pts, box))
        best: Dict[Tuple[str, int], Tuple[float, list]] = {}
        for body, pts, box in outlines:
            if any(other is not box and b == body and _inside(box, other) for b, _, other in outlines):
                continue  # a hole: a slot through a flange
            y = sum(p[1] for p in pts) / len(pts)
            side = 1 if y > 1e-3 else (-1 if y < -1e-3 else 0)
            area = (box[1] - box[0]) * (box[3] - box[2])
            if (body, side) not in best or area > best[(body, side)][0]:
                best[(body, side)] = (area, pts)
        for (body, side), (_, pts) in best.items():
            if side < 0:
                left += 1
                continue
            try:
                st = station_from_outline(pts, name, span, plates=True)
            except ValueError:
                continue  # a sliver: too few points to read
            (by_body if side > 0 else middle).setdefault(body, []).append(st)
    groups = by_body or middle
    runs: List[List[Station]] = []
    for body in sorted(groups):
        found = sorted(groups[body], key=lambda st: _dot3(st.leading_edge, span))
        runs += _fin_runs(found, span)
    runs = [r for r in (simplify(r) for r in runs if len(r) >= 2) if len(r) >= 2]
    runs.sort(key=lambda r: _dot3(r[0].leading_edge, span))
    symmetric = bool(by_body) and left > 0
    if len(runs) == 1:
        names = [name]
    elif len(runs) == 2:
        names = ["%s below" % name, "%s above" % name]
    else:
        names = ["%s %d" % (name, k + 1) for k in range(len(runs))]
    out = []
    for n, r in zip(names, runs):
        stations = [Station(st.leading_edge, st.chord, st.twist, Airfoil("%s %d" % (n, k + 1), st.airfoil.points),
                            st.dihedral) for k, st in enumerate(r)]
        out.append(Wing(n, stations, symmetric, "fin"))
    return out


def fin_from_sections(
    result: dict,
    direction: str,
    name: str = "Fin",
    root_offset: float = 0.0,
    bodies: Optional[Sequence[str]] = None,
) -> Optional[Wing]:
    """The one fin, or pair of winglets, ``fins_from_sections`` reads from
    ``part.sections``' answer (the lowest when there are more); None when
    there is nothing to fly."""
    got = fins_from_sections(result, direction, name, root_offset, bodies)
    return got[0] if got else None


_NO_FOIL = Airfoil("", [])


def _dot3(a: Sequence[float], b: Sequence[float]) -> float:
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _inside(box: Tuple[float, float, float, float], other: Tuple[float, float, float, float]) -> bool:
    """Whether a cut outline's box (along x and across the cut's plane)
    lies within another's, smaller: a hole in it."""
    return other[0] <= box[0] and box[1] <= other[1] and other[2] <= box[2] and box[3] <= other[3] and (
        box[1] - box[0] < other[1] - other[0] or box[3] - box[2] < other[3] - other[2])


def _fin_runs(found: Sequence[Station], span: Sequence[float]) -> List[List[Station]]:
    """A body's cuts (from the bottom up, across ``span``) split where they
    are not its sections (``CURL_THICKNESS``, ``NUB_THICKNESS``,
    ``CURL_LEAN``): its runs nearly as long as its longest
    (``SHORT_RUN``)."""
    if not found:
        return []
    rel = [thickness(st.airfoil) for st in found]
    size = [t * st.chord for t, st in zip(rel, found)]
    usual_rel = sorted(rel)[len(rel) // 2]
    usual_size = sorted(size)[len(size) // 2]
    runs: List[List[Station]] = [[]]
    for st, r, a in zip(found, rel, size):
        fat = (r > CURL_THICKNESS * usual_rel and a > CURL_THICKNESS * usual_size) or r > NUB_THICKNESS
        if fat:
            if runs[-1]:
                runs.append([])
            continue
        if runs[-1]:
            # how far the fin leans from upright between this cut and the
            # one below (their sections' middles): more than CURL_LEAN, and
            # they slice along it
            a_, b_ = runs[-1][-1], st
            up = _dot3(b_.leading_edge, span) - _dot3(a_.leading_edge, span)
            mid_a = a_.point(0.5)
            mid_b = b_.point(0.5)
            d = [q - p for p, q in zip(mid_a, mid_b)]
            across = math.sqrt(max(0.0, sum(c * c for c in d) - _dot3(d, span) ** 2 - d[0] ** 2))
            if math.degrees(math.atan2(across, up)) > CURL_LEAN:
                runs.append([])
        runs[-1].append(st)
    runs = [r for r in runs if r]

    def height(r: List[Station]) -> float:
        return _dot3(r[-1].leading_edge, span) - _dot3(r[0].leading_edge, span)

    longest = max(height(r) for r in runs)
    return [r for r in runs if height(r) >= SHORT_RUN * longest and len(r) >= 2]


def _unit3(v: Sequence[float]) -> Tuple[float, float, float]:
    n = math.sqrt(sum(c * c for c in v)) or 1.0
    return (v[0] / n, v[1] / n, v[2] / n)


def join_fins(aircraft: Aircraft, reach: float = 1.0) -> List[str]:
    """Join each fin that grows from a wing's tip to that wing (its
    ``joins``), when it is not joined yet: its first station within
    ``reach`` tip chords of the tip's leading edge (a winglet's first
    cut, above its curl, is a fraction of a chord away). The names of
    the fins joined. For the Flight simulation, which knows a winglet as
    a body with the role Fin and cuts it across its own span."""
    joined = []
    wings = [w for w in aircraft.wings if w.kind != "fin" and not w.joins]
    for f in aircraft.wings:
        if f.kind != "fin" or f.joins:
            continue
        root = f.stations[0].leading_edge
        best = None
        for w in wings:
            if w.symmetric != f.symmetric:
                continue
            tip = w.stations[-1]
            d = math.dist(tip.leading_edge, root)
            if d <= reach * tip.chord and (best is None or d < best[0]):
                best = (d, w)
        if best is not None:
            f.joins = best[1].name
            joined.append(f.name)
            # a first station on the tip itself would make the curl a
            # panel of no width
            tip = best[1].stations[-1]
            while len(f.stations) > 1 and math.dist(f.stations[0].leading_edge, tip.leading_edge) < (
                    MIN_GAP_CHORD * tip.chord):
                f.stations = f.stations[1:]
    return joined


def configure(
    aircraft: Aircraft, inputs: Optional[Dict[str, float]] = None, gap: float = EDGE_GAP
) -> List[ConfiguredWing]:
    """Every wing with the control surfaces turned for ``inputs`` (see
    ``deflections``). With no inputs, stations are still added at the
    surfaces' ends, so that every case of an analysis has the same
    stations and its panels fall the same way. A fin standing on a wing
    (``fin_stations``) gets a station of the wing under it."""
    defl = deflections(aircraft, inputs or {})
    out = []
    for w in aircraft.wings:
        surfaces = [c for c in aircraft.controls if c.wing == w.name]
        if w.kind == "fin" or not w.symmetric:
            out.append(_configure_fin(w, surfaces, defl))
            continue
        semispan = abs(w.stations[-1].leading_edge[1] - w.stations[0].leading_edge[1])
        g = gap * semispan
        ys = [abs(s.leading_edge[1]) for s in w.stations]
        own = set(round(y, 9) for y in ys)
        for y in fin_stations(aircraft, w):
            own.add(round(y, 9))
        cuts = set(own)
        for c in surfaces:
            lo, hi = sorted(abs(v) for v in c.span)
            for edge, inside in ((lo, +1), (hi, -1)):
                for y in (edge - inside * g / 2.0, edge + inside * g / 2.0):
                    if ys[0] < y < ys[-1]:
                        cuts.add(round(y, 9))
        # cuts closer than CUT_MERGE of the gap are one: a station's own
        # place before a control surface's edge
        grid: List[float] = []
        for y in sorted(cuts):
            if grid and y - grid[-1] < CUT_MERGE * g:
                if y in own and grid[-1] not in own:
                    grid[-1] = y
                continue
            grid.append(y)
        halves = []
        names = []
        for side in (1.0, -1.0):
            stations = []
            on = []
            for y in grid:
                st = _at(w.stations, y)
                le = (st.leading_edge[0], side * y, st.leading_edge[2])
                st = Station(le, st.chord, st.twist, st.airfoil, side * st.dihedral)
                here = None
                for c in surfaces:
                    lo, hi = sorted(c.span)
                    if lo - 1e-9 <= side * y <= hi + 1e-9 and math.copysign(1.0, lo + hi) == side:
                        here = c
                angle = defl.get(here.name, 0.0) if here else 0.0
                if here is not None and abs(angle) > 1e-9:
                    mirrored = _mirror_hinge(here.hinge) if side < 0 else here.hinge
                    probe = st.mirrored() if side < 0 else st
                    hinge = hinge_at(mirrored, probe)
                    a = section_angle(angle, here.hinge)
                    st = Station(st.leading_edge, st.chord, st.twist, deflect(st.airfoil, hinge, a), st.dihedral)
                stations.append(st)
                on.append(here.name if here else "")
            halves.append(stations)
            names.append(on)
        out.append(ConfiguredWing(w.name, w.kind, True, halves[0], halves[1], names[0], names[1]))
    return [_joined(c, out) for c in out]


def fin_stations(aircraft: Aircraft, wing: Wing) -> List[float]:
    """Where fins stand on (or pass through, or hang under) ``wing``,
    across its span (|y|, m): each fin not grown from a tip whose
    stations are at a y within the wing's span, and whose height reaches
    to within its root chord of the wing there. The wing gets a station
    at each (``configure``), so that its strips' edges, where their
    trailing vortices are, meet the fin's root: a fin's root over the
    middle of a strip of the wing set flow5's fin strips' lift swinging
    from 0.05 to 0.85 as the fin's top changed by 2 mm, and XFoil failed
    on them (the built-in lattice was steady)."""
    ys = [abs(s.leading_edge[1]) for s in wing.stations]
    # fins at one place (a plate above the wing and one below it), or a
    # fin over one of the wing's own stations, make one station: two
    # 0.03 mm apart made a panel of no width
    near = MIN_GAP * (ys[-1] - ys[0])
    out: List[float] = []
    for f in aircraft.wings:
        if f.kind != "fin" or f.joins or f is wing:
            continue
        y = sum(abs(s.leading_edge[1]) for s in f.stations) / len(f.stations)
        if not (ys[0] + near < y < ys[-1] - near) or any(abs(y - v) < near for v in out + ys):
            continue
        z = _at(wing.stations, y).leading_edge[2]
        zs = [s.leading_edge[2] for s in f.stations]
        reach = max(s.chord for s in f.stations)
        if min(zs) - reach <= z <= max(zs) + reach:
            out.append(y)
    return out


def _joined(c: ConfiguredWing, wings: Sequence[ConfiguredWing]) -> ConfiguredWing:
    """A fin that grows from a wing's tip, starting at that tip: the
    wing's last station on each half (as deflected there) before its own
    first, so the curl is a panel of the fin."""
    parent = next((w for w in wings if c.joins and w.name == c.joins), None)
    if parent is None:
        return c
    right = [parent.right[-1]] + c.right
    left = None
    if c.left is not None and parent.left is not None:
        left = [parent.left[-1]] + c.left
    return ConfiguredWing(
        c.name, c.kind, c.symmetric, right, left, [""] * len(right), [""] * len(left or []), c.joins
    )


def _mirror_hinge(hinge: Tuple[Vec3, Vec3]) -> Tuple[Vec3, Vec3]:
    """A left surface's hinge mirrored to the right half (y -> -y), where
    the stations are probed."""
    (ax, ay, az), (bx, by, bz) = hinge
    return ((ax, -ay, az), (bx, -by, bz))


def _configure_fin(w: Wing, surfaces: List[ControlSurface], defl: Dict[str, float]) -> ConfiguredWing:
    """A fin, or a wing that is not mirrored: its stations as they are,
    and for a pair (winglets, twin fins) their mirror on the left. (A
    rudder would be deflected here; not yet.)"""
    right = list(w.stations)
    left = [s.mirrored() for s in right] if w.symmetric else None
    return ConfiguredWing(
        w.name, w.kind, w.symmetric, right, left, [""] * len(right), [""] * len(left or []), w.joins
    )
