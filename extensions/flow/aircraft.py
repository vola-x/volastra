"""The aircraft a Flight simulation flies, made from the part: the wing from sections of the bodies whose role is
Wing, with their control surfaces, the weight from the bodies'
materials (``part.mass``) or typed, and what the view draws of its
balance (``flight.balance``): the CG and its handle, the neutral point,
the mean chord with the CG range.

The sections come in ``part.sections``' shape from either of two cuts: the Flight Analysis's from the
engine's exact one (``fetch_sections``, ``fins``),
the live balance's from Flow's own cut of the part's mesh
(``mesh_sections``, ``meshcut``): the exact cut of a real
aircraft's wing held the engine 20 to 30 s, the mesh's takes a fraction
of a second of Flow's time and is within the view's tolerance of it.

The wing: the Wing and Control surface bodies cut across the span (the
aircraft's y, the pilot's right, in the part's frame) at the engine's
spacing; at each station the wing's outline and its control
surfaces' (behind a hinge gap) are one section (``sections.
merge_outlines``), turned into a station (``station_from_outline``). The
right half from the root (the wing's middle, its plane of symmetry) is
the wing; stations on the straight wing between others are dropped
(``sections.simplify``: the showcase's is its root and tip; a section
that changes along a straight planform stays). A raked tip's cuts are
read for where they are (``planform.rake_tip``).
Winglets and fins (a span that bends up) are cut along their own span in
a cut of their own (``fins``, ``fins_from``) and
joined to the wing's tip.

A Flight Analysis's aircraft (``build``): that wing
and the fins, each control surface turned about the hinge the user picked
(``control_surfaces`` with ``hinges``: two points of the part, mm, to
``ControlSurface.hinge`` in aircraft axes), the bodies in the air by
name and mesh, and the mass (``mass_for``: ``part.mass`` or the typed
weight and CG).

Positions builders read are millimetres behind the wing root's leading
edge along the flight direction (``Balance.to_json``); the view's marks
are points of the part (mm).

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional, Sequence, Tuple

import wire
from flight.balance import AIMS, Balance, band
from flight.model import Aircraft, ControlSurface, MassProperties, Station, Wing
from flight.planform import aircraft_to_part, part_to_aircraft, rake_tip
from flight.sections import MIN_GAP, MIN_GAP_CHORD, merge_outlines, read_station, simplify

# Cruising: the lift coefficient a model flies at, easy and efficient (the
# research's showcase: 0.45 at 12 m/s), for the speed a sweep runs at by
# default.
CRUISE_CL = 0.45
GRAVITY = 9.81
SEA_LEVEL = 1.225
# The view's marks: the CG range's band and the mean chord, in points.
RANGE_WIDTH = 6.0
# The CG range's box on the root: this share of the mean chord either side
# of it, wide enough to show beside the CG's and neutral point's marks.
BAND_HALF = 0.08
# The tip cut this near the wing's end (a share of the span; the kernel's
# is 0.05%) is taken out to the end.
TIP_REACH = 0.002
# A raked tip taken out to its end keeps at least this share of the
# largest chord there (its edges meet at the end: no chord at all).
TIP_CHORD = 0.005
# The first station read this far from the middle (m) is not the root:
# the cuts there are not a section (the wing inside a pod, cut down to a
# strip), so the root is found by carrying the edges on to the middle.
ROOT_REACH = 1e-4
CHORD_WIDTH = 2.0
# How long the app may take to cut the wing (s): a detailed wing's cut
# is slow at each station, and its default stations are up to
# 200.
SECTIONS_TIMEOUT = 600.0
# What the report says when the kernel passed corners inside the wing's
# outline over (``simplified``).
SIMPLIFIED = (("The wing has details inside its outline, such as holes, slots or ribs. "
               "The analysis ignores them and uses only the outline."))


def bridged_note(where: Sequence[Tuple[float, str]], kind: str = "opening") -> Optional[str]:
    """What the report says of the openings in the skin its sections
    were read bridged over (``sections.bridge_recesses``),
    or with ``kind`` "bump" of the details standing out of it they were
    read under (``sections.bridge_bumps``): ``where``, each station's
    distance out (m) and the side, on the right half; stations within
    50 mm of the next as one run."""
    if not where:
        return None
    ys = sorted(round(y * 1000.0) for y, _ in where)
    runs: List[List[int]] = [[ys[0], ys[0]]]
    for y in ys[1:]:
        if y - runs[-1][1] <= 50:
            runs[-1][1] = y
        else:
            runs.append([y, y])
    at = ["%d to %d mm" % (a, b) if b > a else "%d mm" % a for a, b in runs]
    places = at[0] if len(at) == 1 else "%s and %s" % (", ".join(at[:-1]), at[-1])
    sides = {s for _, s in where}
    skin = "top skin" if sides == {"upper"} else "bottom skin" if sides == {"lower"} else "skin"
    if kind == "bump":
        return (("The wing has details that stand out of its %s, such as a control horn "
                 "or a hinge, %s from the middle. The analysis ignores them.") % (skin, places))
    return (("The wing has openings in its %s, such as a servo bay or a hatch, %s from "
             "the middle. The analysis treats them as closed.") % (skin, places))


def span_direction(direction: str) -> List[float]:
    """The aircraft's y (the right wing) in the part's frame, a unit
    vector: what the wing is cut across."""
    v = aircraft_to_part((0.0, 1.0, 0.0), direction)
    n = math.sqrt(sum(c * c for c in v))
    return [c / n for c in v]


def fetch_sections(peer: Any, session: int, bodies: Sequence[str], direction: str) -> dict:
    """Asks the app to cut ``bodies`` across the span (``part.sections``,
    the engine's exact cut: the Flight Analysis's) and waits. Must not be
    called on the wire's reader thread."""
    result, _, _ = peer.call("part.sections", {
        "session": session, "bodies": list(bodies), "span": span_direction(direction), "stations": None},
        timeout=SECTIONS_TIMEOUT)
    return result or {}


def mesh_sections(mesh: Any, ids: Sequence[str], bodies: Sequence[str], span: Sequence[float]) -> dict:
    """``bodies`` cut across ``span`` from the part's mesh in Flow
    (``meshcut``: the live balance's), as ``part.sections``
    answers; ``ids``: the mesh's bodies in its order. Raises ValueError,
    in words, when the part's mesh has none of them."""
    import meshcut

    try:
        return meshcut.sections(mesh, ids, bodies, span)
    except meshcut.NotInPart:
        raise ValueError(wire.APP + (" could not read the Wing and Control surface "
                                     "bodies. Check that they build without errors."))


# the app's refusals that ``section_error`` tells apart
CLOSED = ("ui-extension-sections-the-part-is-closed", "ui-extension-sections-the-tab-is-closed",
          "ui-extension-sections-no-such-tab")
NOT_IN_PART = "engine-sections-none-of-those-bodies-is-in"


def section_error(e: Exception) -> str:
    """The app's refusal to cut the wing (``part.sections``, a
    ``wire.RpcError``) in plain words that say what to do."""
    reason = str(e).strip().rstrip(".")
    refused = getattr(e, "id", None) or ""
    if refused == wire.NO_ANSWER:
        return (("Cutting the wing into sections took too long. Run it again. If it "
                 "happens again, give the Wing role only to the bodies that form the "
                 "wing, not to the bodies inside it."))
    if refused in CLOSED:
        return ("The part was closed while the wing was being cut into sections. Open "
                "the part and run the analysis again.")
    if refused == NOT_IN_PART:
        return (("The bodies with the Wing or Control surface role are no longer in the "
                 "part. Give the wing's bodies their roles again."))
    return (("%s could not cut the wing into sections (%s). Check that the bodies with "
             "the Wing and Control surface roles build without errors, then run it again.") % (wire.APP, reason))


@dataclass
class Planform:
    """The wing as the kernel cut it: its stations from the root out on
    the right half (aircraft axes, m, the root at y = 0), where the root
    is in the part's frame (``root_offset``: m along the aircraft's y),
    and what to tell the user; ``openings``: each cut read across an
    opening in its skin or under a detail standing out of it
    (``sections.bridge_recesses``, ``bridge_bumps``), both halves: the
    station read, the side, where the bridge runs in chords, "opening" or
    "bump" (what Wing Geometry draws)."""

    stations: List[Station]
    root_offset: float = 0.0
    cut: int = 0  # stations the kernel cut through the wing
    notes: List[str] = field(default_factory=list)
    openings: List[Tuple[Station, str, float, float, str]] = field(default_factory=list)

    def wing(self) -> Wing:
        return Wing("Wing", self.stations, True, "main")


def planform(result: dict, direction: str, wings: Sequence[str], controls: Sequence[str] = (),
             every: bool = False) -> Planform:
    """The wing from ``part.sections``' answer: at each station the
    closed outlines of the ``wings`` bodies and of their ``controls``
    (body ids) as one section; ``every`` keeps every station cut (else
    those on the straight wing between others go). A wing whose middle
    is no section (its root inside a pod) is carried on to the middle
    from its first two stations. Raises ValueError, in words, when there
    is no wing to speak of."""
    span = result.get("span") or span_direction(direction)
    extent = result.get("extent") or [0.0, 0.0]
    mid = 0.5 * (float(extent[0]) + float(extent[1]))
    root_offset = part_to_aircraft([mid * c for c in span], direction)[1]
    wing_ids, control_ids = set(wings), set(controls)
    found: List[Station] = []
    faces: Dict[int, float] = {}  # a cut's front face (a raked tip's), by id(station)
    openings: List[Tuple[Station, str, float, float, str]] = []  # read across
    slivers: List[list] = []
    for cut in result.get("stations") or []:
        outlines = [o for o in cut.get("outlines") or [] if o.get("closed")]
        main = [o for o in outlines if o.get("body") in wing_ids]
        if not main:
            continue  # a control surface past the wing, or nothing here
        moving = [o for o in outlines if o.get("body") in control_ids]
        pts = [[part_to_aircraft(p, direction) for p in o["points"]] for o in main + moving]
        pts = [[(p[0], p[1] - root_offset, p[2]) for p in o] for o in pts]
        try:
            st, read = read_station(merge_outlines(pts), "Section %d" % (len(found) + 1))
        except ValueError:
            slivers.append(merge_outlines(pts))  # too few points to read: a raked tip's last (rake_tip)
            continue
        found.append(st)
        faces[id(st)] = read.face
        openings += [(st, side, x0, x1, "opening") for side, x0, x1 in read.recesses]
        openings += [(st, side, x0, x1, "bump") for side, x0, x1 in read.bumps]
    if not found:
        raise ValueError(("The Wing bodies could not be cut into sections across the "
                          "span. Check that the nose points the right way."))
    tiny = 1e-6
    right = sorted((s for s in found if s.leading_edge[1] >= -tiny), key=lambda s: s.leading_edge[1])
    left = sorted((s for s in found if s.leading_edge[1] <= tiny), key=lambda s: -s.leading_edge[1])
    if len(right) < 2:
        raise ValueError(("The right half of the wing could not be found. Check that the "
                          "nose points the right way."))
    notes = [SIMPLIFIED] if result.get("simplified") else []
    for kind in ("opening", "bump"):
        note = bridged_note([(st.leading_edge[1], side) for st, side, _, _, k in openings
                             if k == kind and st.leading_edge[1] >= 0.0], kind)
        if note:
            notes.append(note)
    if len(left) >= 2:
        lo_r, lo_l = right[-1].leading_edge[1], -left[-1].leading_edge[1]
        if abs(lo_r - lo_l) > 0.02 * max(lo_r, lo_l) or abs(_area(right) - _area(left)) > 0.02 * _area(right):
            notes.append(("The two halves of the wing are different. The analysis "
                          "mirrors the right half."))
    r0 = right[0]
    if r0.leading_edge[1] > ROOT_REACH:
        # the middle could not be read (the wing's root inside a pod, cut
        # down to a strip there): its edges run on straight from its
        # first two stations apart (``carried_from``) to the plane of
        # symmetry, the usual reference planform, and the datum builders
        # measure from is that leading edge's at the middle
        r0, r1 = carried_from(right)
        t = -r0.leading_edge[1] / (r1.leading_edge[1] - r0.leading_edge[1])
        le = tuple(a + t * (b - a) for a, b in zip(r0.leading_edge, r1.leading_edge))
        right.insert(0, Station((le[0], 0.0, le[2]), r0.chord + t * (r1.chord - r0.chord),
                                r0.twist + t * (r1.twist - r0.twist), r0.airfoil))
        notes.append(("The middle of the wing is inside another body. The leading edge "
                      "is extended straight to the middle, and the CG is measured from "
                      "there."))
    else:
        # the root exactly on the plane of symmetry
        right[0] = Station((r0.leading_edge[0], 0.0, r0.leading_edge[2]), r0.chord, r0.twist, r0.airfoil)
    # a raked tip: its cuts' fronts on the raked edge
    right, raked = rake_tip(right, [faces.get(id(s), 0.0) for s in right],
                            [o for o in slivers if sum(p[1] for p in o) > 0.0])
    kept = list(right) if every else simplify(right)
    # the kernel cuts the tip just inside its end (a cut on its end face
    # would be that face's outline): out to the end, straight on; a raked
    # tip's edges meet there, so its chord is the least kept
    half = 0.5 * (float(extent[1]) - float(extent[0])) * 0.001
    a, b = kept[-2], kept[-1]
    y0, y1 = a.leading_edge[1], b.leading_edge[1]
    if y1 < half and (half - y1 < TIP_REACH * 2.0 * half or raked) and y1 > y0:
        t = (half - y0) / (y1 - y0)
        le = tuple(pa + t * (pb - pa) for pa, pb in zip(a.leading_edge, b.leading_edge))
        chord = max(a.chord + t * (b.chord - a.chord), TIP_CHORD * max(s.chord for s in kept))
        kept[-1] = Station(le, chord, a.twist + t * (b.twist - a.twist), b.airfoil)
    return Planform(kept, root_offset, len(found), notes, openings)


def carried_from(right: Sequence[Station]) -> Tuple[Station, Station]:
    """The two stations a root inside a pod is carried on from, out of a
    half wing's stations from the root out: the first read
    and those near it as one station, the outermost of them, and the next
    one apart from it (``sections.spaced``'s gaps). A kink's pair of cuts
    at the pod's side can be very close together, its inner cut in the
    joint: carried on to the middle, many times their gap, it
    multiplied their difference as much. The first two when nothing is
    apart."""
    half = right[-1].leading_edge[1] - right[0].leading_edge[1]

    def apart(a: Station, b: Station) -> bool:
        d = b.leading_edge[1] - a.leading_edge[1]
        return d >= MIN_GAP * half and d >= MIN_GAP_CHORD * 0.5 * (a.chord + b.chord)

    i = 0
    while i + 1 < len(right) and not apart(right[0], right[i + 1]):
        i += 1
    r1 = next((s for s in right[i + 1:] if apart(right[i], s)), None)
    return (right[i], r1) if r1 is not None else (right[0], right[1])


def hinge_in_aircraft(hinge: dict, direction: str, root_offset: float) -> Tuple[tuple, tuple]:
    """A hinge as the user picked it (``{"from", "to"}``: two points of
    the part, mm) in aircraft axes (m, the root at y = 0)."""
    a = part_to_aircraft(hinge["from"], direction)
    b = part_to_aircraft(hinge["to"], direction)
    return (a[0], a[1] - root_offset, a[2]), (b[0], b[1] - root_offset, b[2])


# How far a picked hinge may run from its control surface at a station
# and still be its hinge: a share of the surface's
# chord there, at least HINGE_NEAR_M. On the bay's edge ahead of a hinge
# gap, or through the surface, it is; on the other wing it is not (the
# elevons turned about each other's hinges floated off the wing). It must
# be along at least HINGE_SPAN of the surface's span, not at every
# station: a cut through an end the surface bevels or rounds holds only
# its back, the hinge up to a chord ahead of it.
HINGE_NEAR = 0.25
HINGE_NEAR_M = 0.005
HINGE_SPAN = 0.5


def hinge_off(a: Sequence[float], b: Sequence[float],
              cuts: Sequence[Tuple[float, float, float, float, float]]) -> Tuple[float, float]:
    """How far the line through a hinge's two points (aircraft axes, m)
    runs from a control surface along HINGE_SPAN of its span, and how far
    it may there. ``cuts``: each station's ``(y, front x, back x, low z,
    high z)``, the box of the surface's cut in its plane (its pieces and
    holes in one); the line crosses the plane at that y and is measured
    to the box (0 inside it), HINGE_NEAR of the chord there allowed. The
    stations from the nearest for their chord to the furthest, each
    standing for the span halfway to its neighbours: the one that takes
    them past HINGE_SPAN of the span is what is given. The line, not its
    stretch: an axis is drawn short."""
    if not cuts:
        return 0.0, HINGE_NEAR_M
    cuts = sorted(cuts)
    dy = b[1] - a[1]
    rows = []
    for i, (y, x0, x1, z0, z1) in enumerate(cuts):
        u = (y - a[1]) / dy
        x, z = a[0] + u * (b[0] - a[0]), a[2] + u * (b[2] - a[2])
        off = math.hypot(max(x0 - x, 0.0, x - x1), max(z0 - z, 0.0, z - z1))
        allowed = max(HINGE_NEAR_M, HINGE_NEAR * (x1 - x0))
        share = 0.5 * (cuts[min(i + 1, len(cuts) - 1)][0] - cuts[max(i - 1, 0)][0])
        rows.append((off / allowed, share, off, allowed))
    span = sum(r[1] for r in rows)
    if span <= 0.0:
        rows = [(r[0], 1.0, r[2], r[3]) for r in rows]
        span = float(len(rows))
    rows.sort()
    taken = 0.0
    for _, share, off, allowed in rows:
        taken += share
        if taken >= HINGE_SPAN * span:
            return off, allowed
    return rows[-1][2], rows[-1][3]


def control_surfaces(result: dict, direction: str, controls: Sequence[str], planform_: Planform,
                     names: Optional[Dict[str, str]] = None,
                     hinges: Optional[Dict[str, dict]] = None) -> List[ControlSurface]:
    """Each control surface body as the engines take it: its hinge (the
    one the user picked in the view, ``hinges`` by body id; else its
    front edge, the middle of its cut's front at its two end stations, a
    stand-in the balance's elevon power takes), its span, and the pilot's
    inputs that move it: pitch, and roll the other way on the other side
    (an elevon's). Bodies on both sides of the middle are left out (a
    single flap across it: not yet). Raises ValueError, in words, for a
    picked hinge that runs along the flight instead of the span, or off
    its surface along most of its span (``hinge_off``: another surface's)."""
    span = result.get("span") or span_direction(direction)
    out = []
    for body in controls:
        found = []
        cuts = []
        for cut in result.get("stations") or []:
            # the station's outlines of the body as one: its pieces, and
            # its holes (a pin's) inside it
            pts = [part_to_aircraft(p, direction) for o in cut.get("outlines") or []
                   if o.get("body") == body and o.get("closed") for p in o["points"]]
            if not pts:
                continue
            pts = [(p[0], p[1] - planform_.root_offset, p[2]) for p in pts]
            x0 = min(p[0] for p in pts)
            front = [p for p in pts if p[0] < x0 + 1e-4]
            zs = [p[2] for p in front]
            y = sum(p[1] for p in pts) / len(pts)
            found.append((x0, y, 0.5 * (min(zs) + max(zs))))
            cuts.append((y, x0, max(p[0] for p in pts), min(p[2] for p in pts), max(p[2] for p in pts)))
        if len(found) < 2:
            continue
        found.sort(key=lambda h: abs(h[1]))
        inner, outer = found[0], found[-1]
        if inner[1] * outer[1] <= 0.0:
            continue
        side = 1.0 if outer[1] > 0 else -1.0
        name = (names or {}).get(body, body)
        line: Tuple[tuple, tuple] = (inner, outer)
        picked = (hinges or {}).get(body)
        if picked is not None:
            a, b = hinge_in_aircraft(picked, direction, planform_.root_offset)
            run = math.dist(a, b)
            if run < 1e-6 or abs(b[1] - a[1]) < 0.2 * run:
                raise ValueError(("The hinge of %s runs along the flight direction, not "
                                  "along the span. Select the edge or axis it rotates "
                                  "about.") % name)
            off, allowed = hinge_off(a, b, cuts)
            if off > allowed:
                raise ValueError(("The hinge of %s is %d mm away from it. Select the "
                                  "edge or axis %s rotates about.")
                                 % (name, round(off * 1000.0), name))
            line = (a, b) if abs(a[1]) <= abs(b[1]) else (b, a)
        out.append(ControlSurface(name, "Wing", line, (inner[1], outer[1]),
                                  {"pitch": 1.0, "roll": -side}))
    return out


def fin_name(names: Sequence[str]) -> str:
    """What the fins are called as one wing: a single body's name, else
    "Winglets" (every one a winglet) or "Fins"."""
    names = list(names)
    if len(names) == 1:
        return names[0]
    return "Winglets" if all("winglet" in n.lower() for n in names) else "Fins"


def fins(peer: Any, session: int, bodies: Sequence[str], direction: str, root_offset: float,
         names: Optional[Dict[str, str]] = None,
         tip: Optional[Station] = None) -> Tuple[List[Wing], List[str], Optional[dict]]:
    """The Fin bodies (winglets, fins) as wings of kind "fin", cut by the engine along their own span, the
    aircraft's up (``planform.fin_up``), in a ``part.sections`` request of
    their own, and read (``fins_from``). Returns the wings, the names of
    the bodies left out (nothing could be read of them), and the
    sections' answer (a recording keeps it). ``tip``, the wing's last
    station, is not needed any more: ``join_fins`` keeps a winglet's first
    station clear of it. Must not be called on the
    wire's reader thread."""
    from flight.planform import fin_up

    if not bodies:
        return [], [], None
    result, _, _ = peer.call("part.sections", {
        "session": session, "bodies": list(bodies), "span": fin_up(direction), "stations": None},
        timeout=SECTIONS_TIMEOUT)
    result = result or {}
    found, left_out = fins_from(result, direction, bodies, root_offset, names)
    return found, left_out, result


def fins_from(result: dict, direction: str, bodies: Sequence[str], root_offset: float,
              names: Optional[Dict[str, str]] = None) -> Tuple[List[Wing], List[str]]:
    """The Fin bodies as wings of kind "fin" from their cut along their
    own span (``part.sections``' answer, the engine's or the mesh's),
    read from the bottom up (``planform.fins_from_sections``: a plate
    fin's cuts read too, its flange and a winglet's curl left to the
    engines to bridge, a kink's pair of cuts one station; the root at
    y = 0 as the wing's: ``root_offset``). Join them to the wing's tip
    with ``planform.join_fins`` once they are in the aircraft. Returns the
    wings and the names of the bodies left out (nothing could be read of
    them)."""
    from flight.planform import fins_from_sections

    if not bodies:
        return [], []
    names = names or {}
    found = fins_from_sections(result, direction, fin_name([names.get(b, b) for b in bodies]),
                               root_offset=root_offset, bodies=list(bodies))
    if not found:
        return [], [names.get(b, b) for b in bodies]
    return found, []


def build(result: dict, direction: str, wings: Sequence[str], controls: Sequence[str],
          hinges: Dict[str, dict], names: Dict[str, str], mass: Optional[MassProperties],
          fin_wings: Sequence[Wing] = (), bodies: Sequence[Any] = (),
          name: str = "Aircraft") -> Tuple[Aircraft, Planform]:
    """The aircraft a Flight Analysis flies: the wing from ``part.sections``'
    answer, its control surfaces each about its picked hinge, the fins
    (``fins``), the bodies in the air (``flight.model.Body``: the engines
    name those they leave out) and the mass (aircraft axes, its CG with
    the root at y = 0). Raises ValueError, in words."""
    pf = planform(result, direction, wings, controls)
    surfaces = control_surfaces(result, direction, controls, pf, names, hinges)
    ac = Aircraft(name, [pf.wing()] + list(fin_wings), surfaces, list(bodies), mass)
    ac.check()
    return ac, pf


def mass_for(part_mass: Any, direction: str, weight: Optional[float], cg: Optional[Sequence[float]],
             root_offset: float) -> MassProperties:
    """The mass flown, in aircraft axes with the root at y = 0: the
    part's (``part.mass``) or the typed weight (kg) and CG (aircraft axes,
    m, as ``FlightSimulation.cg_point`` gives it). Raises ValueError when
    nothing weighs."""
    from flight.balance import mass_properties

    at = aircraft_to_part(cg, direction) if cg is not None else None
    m = mass_properties(part_mass, direction, mass=weight, cg=at)
    x, y, z = m.cg
    return MassProperties(m.mass, (x, y - root_offset, z), m.inertia)


def body_in_aircraft(name: str, positions: Sequence[float], triangles: Sequence[int], direction: str,
                     root_offset: float) -> Any:
    """A body in the air (a pod, a canopy) as the engines take it: its
    mesh in aircraft axes (m), the root at y = 0."""
    from flight.model import Body

    pts: List[float] = []
    for i in range(0, len(positions) - 2, 3):
        x, y, z = part_to_aircraft(positions[i:i + 3], direction)
        pts.extend((x, y - root_offset, z))
    return Body(name, pts, [int(t) for t in triangles])


def pitch_power(planform_: Planform, controls: Sequence[ControlSurface], cg: Sequence[float]) -> Any:
    """The elevons' pitch power per degree (``analysis.ControlPower``)
    from the built-in lattice, for trimming the wind tunnel's polar at a
    speed (the tunnel does not turn them); None without control surfaces."""
    import tempfile

    from flight.analysis import CONTROL_ALPHAS, control_power
    from flight.engine import PolarCase, PolarResult
    from flight.lattice import Lattice
    from flight.model import Air

    if not controls:
        return None
    ac = Aircraft("probe", [planform_.wing()], list(controls), mass=MassProperties(1.0, tuple(cg)))
    step = 5.0
    cases = [PolarCase("lift", list(CONTROL_ALPHAS), 15.0, {}, 0.0, False, "quick")]
    for sign, tag in ((1.0, "+"), (-1.0, "-")):
        cases.append(PolarCase("pitch" + tag, list(CONTROL_ALPHAS), 15.0, {"pitch": sign * step}, 0.0, False,
                               "quick"))
    with tempfile.TemporaryDirectory() as tmp:
        got = Lattice().run(ac, Air(), cases, tmp)
    trio = [got.get(k) for k in ("lift", "pitch+", "pitch-")]
    if not all(isinstance(x, PolarResult) and not x.error for x in trio):
        return None
    return control_power(trio[0], trio[1], trio[2], step)


def _area(half: Sequence[Station]) -> float:
    return sum(0.5 * (a.chord + b.chord) * abs(b.leading_edge[1] - a.leading_edge[1]) for a, b in zip(half, half[1:]))


def cruise_speed(mass: float, area: float, cl: float = CRUISE_CL, density: float = SEA_LEVEL) -> float:
    """Where the wing carries ``mass`` (kg) at a cruising lift
    coefficient: V = sqrt(2 m g / (rho S CL))."""
    return math.sqrt(2.0 * mass * GRAVITY / (density * area * cl))


# ------------------------------------------------------------------ the view


def _mm(v: float) -> str:
    return "%d mm" % round(v)


def summary(b: Balance, aim: str) -> dict:
    """What the panel and the tree say of a balance: the margin, its band
    and verdict, the neutral point, the CG and the range in mm behind the
    root's leading edge, the CG to aim for."""
    j = b.to_json()
    margin = j["static_margin"]
    target = next((a for a in j["aims"] if a["id"] == aim), j["aims"][1])
    return {
        "margin": margin,
        "band": band(margin),
        "verdict": j["verdict"],
        "neutral_point": j["neutral_point"]["behind_root_le"],
        "cg": j["cg"]["behind_root_le"],
        "range": j["range"],
        "target": target["behind_root_le"],
        "target_label": target["label"],
        "mean_chord": j["mean_chord"]["length"],
        "json": j,
    }


def _shift(p: Sequence[float], span: Sequence[float], offset_mm: float) -> List[float]:
    """A point of the aircraft (its root at y = 0) back where the part has
    its root (``offset_mm`` along the span)."""
    return [p[i] + span[i] * offset_mm for i in range(3)]


Polylines = Dict[str, List[List[List[float]]]]


def view_layers(b: Balance, aim: str, planform_: Planform, direction: str,
                handle: bool = True) -> Tuple[List[dict], Polylines]:
    """The balance's layers as the view lists them, and the polylines of
    each (part frame, mm): the CG range along the root (green) with the
    aim's CG across it, the mean chord on the right wing with the range
    and the neutral point on it, and the marks: the CG (its handle drags
    it along the root) and the neutral point, labelled in mm behind the
    root's leading edge."""
    span = span_direction(direction)
    off = planform_.root_offset * 1000.0
    j = b.to_json()
    ref = b.reference
    z = b.cg[2]

    def at(x: float, y: float = 0.0, zz: Optional[float] = None) -> List[float]:
        return _shift(aircraft_to_part((x, y, z if zz is None else zz), direction), span, off)

    front, back = (b.cg_for(AIMS[0][2]), b.cg_for(AIMS[-1][2]))
    target_x = b.cg_for(dict((k, m) for k, _, m in AIMS).get(aim, 0.10))
    half_tick = 0.06 * ref.chord
    mac_y, mac_z = ref.mac_leading_edge[1], ref.mac_leading_edge[2]
    le, te = ref.mac_leading_edge[0], ref.mac_leading_edge[0] + ref.chord
    tick = 0.025 * ref.span
    band = BAND_HALF * ref.chord
    lines = {
        # on the root, a box round the range either side of the marks
        "cg_band": [[at(front, -band), at(back, -band), at(back, band), at(front, band), at(front, -band)]],
        "cg_range": [[at(front, mac_y, mac_z), at(back, mac_y, mac_z)]],
        "cg_target": [[at(target_x, -half_tick), at(target_x, half_tick)]],
        "mean_chord": [
            [at(le, mac_y, mac_z), at(te, mac_y, mac_z)],
            [at(le, mac_y - tick, mac_z), at(le, mac_y + tick, mac_z)],
            [at(te, mac_y - tick, mac_z), at(te, mac_y + tick, mac_z)],
        ],
        "neutral_tick": [[at(b.neutral_point, mac_y - tick, mac_z), at(b.neutral_point, mac_y + tick, mac_z)]],
    }
    cg_point = at(b.cg[0])
    np_point = at(b.neutral_point)
    axis = [c for c in aircraft_to_part((1.0, 0.0, 0.0), direction)]
    n = math.sqrt(sum(c * c for c in axis))
    axis = [c / n for c in axis]
    marks = [
        {"id": "cg", "at": cg_point, "symbol": "cg", "tone": "info",
         "label": "CG %s" % _mm(j["cg"]["behind_root_le"]), "handle": "cg" if handle else None},
        {"id": "neutral", "at": np_point, "symbol": "diamond",
         "label": "Neutral point %s" % _mm(j["neutral_point"]["behind_root_le"])},
    ]
    # over the part: the root runs inside a pod, the mean chord inside the
    # wing (their height is the chord line's)
    layers = [
        {"id": "mean_chord", "label": "Mean chord", "visible": True, "tone": "info", "width": CHORD_WIDTH,
         "over": True},
        {"id": "cg_band", "label": "CG range on the root", "visible": True, "tone": "good",
         "width": CHORD_WIDTH + 0.5, "over": True},
        {"id": "cg_range", "label": "CG range", "visible": True, "tone": "good", "width": RANGE_WIDTH,
         "over": True},
        {"id": "cg_target", "label": "CG to aim for", "visible": True, "tone": "info", "width": CHORD_WIDTH,
         "over": True},
        {"id": "neutral_tick", "label": "Neutral point", "visible": True, "width": CHORD_WIDTH + 0.5,
         "over": True},
        {"id": "balance", "label": "Balance", "visible": True, "input": "cg_handle", "marks": marks,
         "handles": ([{"id": "cg", "at": cg_point, "along": axis,
                       "tip": "Drag the CG along the root to change the static margin"}] if handle else [])},
    ]
    return layers, lines
